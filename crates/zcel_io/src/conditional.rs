//! Conditional formats in xlsx: `<conditionalFormatting>` in each
//! worksheet, with the formats they apply kept as `<dxf>` entries of
//! `styles.xml`.
//!
//! Rules are read and written in the form Excel uses (ECMA-376). Formulas
//! in a rule are relative to the top-left corner of its ranges, as in
//! zcel. Excel 2010 additions kept in `<extLst>` (data bar options such as
//! negative bars, and icon sets Excel 2007 lacks) are not read; their
//! Excel 2007 form is.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use rust_xlsxwriter::{ConditionalFormat, ConditionalFormatFormula, Format, Worksheet, XlsxError};
use zcel_core::{
    Book, CellRange, Color, Comparison, ConditionalRule, DataBar, IconSet, IconStyle,
    IconThreshold, Rule, ScalePoint, SheetId, StylePatch, TextMatch, Threshold, ThresholdKind,
    TimePeriod, formula,
};
use zip::ZipArchive;

use crate::layout::{attributes, read_entry};
use crate::report::{LoadReport, NotUnderstood};
use crate::styles::{Palette, dxf_format, dxf_styles};

type Attrs = HashMap<String, String>;

/// The conditional formats of every worksheet, by sheet name, highest
/// priority first. Rules of kinds we do not know are reported and left
/// out. Returns `None` if the package cannot be read.
pub fn read_conditional_formats(
    path: &Path,
    report: &mut LoadReport,
) -> Option<HashMap<String, Vec<ConditionalRule>>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
    let rels = read_entry(&mut zip, "xl/_rels/workbook.xml.rels")?;
    let styles = read_entry(&mut zip, "xl/styles.xml").unwrap_or_default();
    let theme = read_entry(&mut zip, "xl/theme/theme1.xml");
    let palette = Palette::new(&styles, theme.as_deref());
    let dxfs = dxf_styles(&styles, &palette);
    let targets: HashMap<String, String> = elements(&rels, "Relationship")
        .into_iter()
        .filter_map(|mut a| Some((a.remove("Id")?, a.remove("Target")?)))
        .collect();

    let mut out = HashMap::new();
    for mut sheet in elements(&workbook, "sheet") {
        let Some(name) = sheet.remove("name") else {
            continue;
        };
        let Some(target) = sheet
            .iter()
            .find(|(k, _)| k.ends_with(":id"))
            .and_then(|(_, id)| targets.get(id))
        else {
            continue;
        };
        let entry = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("xl/{target}"),
        };
        let Some(xml) = read_entry(&mut zip, &entry) else {
            continue;
        };
        let (rules, skipped) = sheet_rules(&xml, &dxfs, &palette);
        report.not_understood(NotUnderstood::ConditionalRules, Some(&name), skipped);
        if !rules.is_empty() {
            out.insert(name, rules);
        }
    }
    Some(out)
}

/// Attributes of every element named `tag` in `xml`.
fn elements(xml: &str, tag: &str) -> Vec<Attrs> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == tag => {
                out.push(attributes(&e));
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// A `<cfRule>` as the file has it.
#[derive(Debug, Default)]
struct FileRule {
    attrs: Attrs,
    formulas: Vec<String>,
    /// `<cfvo>` attributes, in order.
    thresholds: Vec<Attrs>,
    colors: Vec<Option<Color>>,
    /// Attributes of the `<dataBar>` or `<iconSet>` inside.
    options: Attrs,
}

/// The conditional formats of a worksheet, highest priority first, and
/// how many rules were left out as not understood.
fn sheet_rules(xml: &str, dxfs: &[StylePatch], palette: &Palette) -> (Vec<ConditionalRule>, usize) {
    let mut reader = Reader::from_str(xml);
    let mut found: Vec<(u32, ConditionalRule)> = Vec::new();
    let mut skipped = 0;
    let mut ranges: Option<Vec<CellRange>> = None;
    let mut rule: Option<FileRule> = None;
    let mut text: Option<String> = None;
    // How deep inside `<extLst>` we are: Excel 2010 rules there repeat or
    // extend the ones outside.
    let mut ext = 0;
    loop {
        let (e, empty) = match reader.read_event() {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::Text(t)) => {
                if let Some(text) = &mut text {
                    text.push_str(&t.xml10_content());
                }
                continue;
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(text) = &mut text {
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        text.push(c);
                    } else if let Some(s) = resolve_predefined_entity(&r.xml10_content()) {
                        text.push_str(s);
                    }
                }
                continue;
            }
            Ok(Event::End(e)) => {
                match e.local_name().as_ref() {
                    "extLst" => ext -= 1,
                    _ if ext > 0 => {}
                    "formula" => {
                        if let (Some(rule), Some(t)) = (&mut rule, text.take()) {
                            rule.formulas.push(t);
                        }
                    }
                    "cfRule" => {
                        if let (Some(r), Some(ranges)) = (rule.take(), &ranges) {
                            match convert(r, ranges.clone(), dxfs) {
                                Some(rule) => found.push(rule),
                                None => skipped += 1,
                            }
                        }
                    }
                    "conditionalFormatting" => ranges = None,
                    _ => {}
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => continue,
        };
        let name = e.local_name();
        let name = name.as_ref();
        if name == "extLst" {
            ext += i32::from(!empty);
            continue;
        }
        if ext > 0 {
            continue;
        }
        let a = attributes(&e);
        match name {
            "conditionalFormatting" => {
                ranges = a.get("sqref").map(|s| parse_sqref(s));
                if empty {
                    ranges = None;
                }
            }
            "cfRule" => {
                let r = FileRule {
                    attrs: a,
                    ..FileRule::default()
                };
                if empty {
                    if let Some(ranges) = &ranges {
                        match convert(r, ranges.clone(), dxfs) {
                            Some(rule) => found.push(rule),
                            None => skipped += 1,
                        }
                    }
                } else {
                    rule = Some(r);
                }
            }
            "formula" => {
                if empty {
                    if let Some(rule) = &mut rule {
                        rule.formulas.push(String::new());
                    }
                } else {
                    text = Some(String::new());
                }
            }
            "cfvo" => {
                if let Some(rule) = &mut rule {
                    rule.thresholds.push(a);
                }
            }
            "color" => {
                if let Some(rule) = &mut rule {
                    rule.colors.push(palette.color(&a));
                }
            }
            "dataBar" | "iconSet" => {
                if let Some(rule) = &mut rule {
                    rule.options = a;
                }
            }
            _ => {}
        }
    }
    // Lower numbers come first; rules with the same priority keep their
    // order in the file.
    found.sort_by_key(|(priority, _)| *priority);
    (found.into_iter().map(|(_, rule)| rule).collect(), skipped)
}

/// `A1:B5 D2`, as `sqref` attributes list ranges.
fn parse_sqref(text: &str) -> Vec<CellRange> {
    text.split_whitespace()
        .filter_map(|part| {
            let part = part.replace('$', "");
            let (a, b) = part.split_once(':').unwrap_or((&part, &part));
            Some(CellRange::new(a.parse().ok()?, b.parse().ok()?))
        })
        .collect()
}

fn flag(a: &Attrs, key: &str, default: bool) -> bool {
    match a.get(key).map(String::as_str) {
        Some("1" | "true") => true,
        Some("0" | "false") => false,
        _ => default,
    }
}

fn number<T: std::str::FromStr>(a: &Attrs, key: &str) -> Option<T> {
    a.get(key).and_then(|v| v.parse().ok())
}

/// A formula as we keep it: no `=`, no `_xlfn.` or `_xlfn._xlws.` prefixes.
fn our_formula(text: &str) -> String {
    let text = text.trim();
    crate::arrays::strip_prefixes(text.strip_prefix('=').unwrap_or(text))
}

fn threshold(a: &Attrs) -> Threshold {
    let kind = match a.get("type").map(String::as_str) {
        // Excel 2010's automatic ends, in case they turn up here.
        Some("autoMin") => ThresholdKind::Min,
        Some("autoMax") => ThresholdKind::Max,
        Some(name) => ThresholdKind::from_name(name).unwrap_or(ThresholdKind::Min),
        None => ThresholdKind::Min,
    };
    let value = a.get("val").map(|v| our_formula(v)).unwrap_or_default();
    match kind {
        ThresholdKind::Min | ThresholdKind::Max => Threshold::new(kind, ""),
        _ => Threshold::new(kind, value),
    }
}

/// The rule a `<cfRule>` describes and its priority, or `None` for kinds
/// we do not know or rules missing what they need.
fn convert(
    file: FileRule,
    ranges: Vec<CellRange>,
    dxfs: &[StylePatch],
) -> Option<(u32, ConditionalRule)> {
    if ranges.is_empty() {
        return None;
    }
    let a = &file.attrs;
    let formulas: Vec<String> = file.formulas.iter().map(|f| our_formula(f)).collect();
    let kind = a.get("type").map(String::as_str)?;
    let rule = match kind {
        "cellIs" => {
            let op = a
                .get("operator")
                .and_then(|o| Comparison::from_name(o))
                .unwrap_or(Comparison::Equal);
            let value = formulas.first()?.clone();
            let second = formulas.get(1).cloned();
            if op.is_range() && second.is_none() {
                return None;
            }
            Rule::CellIs {
                op,
                value,
                second: second.filter(|_| op.is_range()),
            }
        }
        "containsText" | "notContainsText" | "beginsWith" | "endsWith" => {
            let op = TextMatch::from_name(kind)?;
            match a.get("text") {
                Some(text) => Rule::Text {
                    op,
                    text: text.clone(),
                },
                None => Rule::Expression(formulas.first()?.clone()),
            }
        }
        "expression" => Rule::Expression(formulas.first()?.clone()),
        "top10" => Rule::Top {
            bottom: flag(a, "bottom", false),
            percent: flag(a, "percent", false),
            rank: number(a, "rank").unwrap_or(10),
        },
        "aboveAverage" => Rule::Average {
            below: !flag(a, "aboveAverage", true),
            or_equal: flag(a, "equalAverage", false),
            std_dev: number(a, "stdDev").unwrap_or(0),
        },
        "duplicateValues" => Rule::Duplicates { unique: false },
        "uniqueValues" => Rule::Duplicates { unique: true },
        "containsBlanks" => Rule::Blanks { not: false },
        "notContainsBlanks" => Rule::Blanks { not: true },
        "containsErrors" => Rule::Errors { not: false },
        "notContainsErrors" => Rule::Errors { not: true },
        "timePeriod" => Rule::TimePeriod(TimePeriod::from_name(a.get("timePeriod")?)?),
        "colorScale" => {
            let n = file.thresholds.len();
            if !(2..=3).contains(&n) || file.colors.len() < n {
                return None;
            }
            let points = file
                .thresholds
                .iter()
                .zip(&file.colors)
                .map(|(t, c)| {
                    Some(ScalePoint {
                        threshold: threshold(t),
                        color: (*c)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Rule::ColorScale(points)
        }
        "dataBar" => {
            let [min, max] = file.thresholds.as_slice() else {
                return None;
            };
            let color = file.colors.first().copied().flatten()?;
            Rule::DataBar(DataBar {
                min: threshold(min),
                max: threshold(max),
                color,
                show_value: flag(&file.options, "showValue", true),
            })
        }
        "iconSet" => {
            let style = file
                .options
                .get("iconSet")
                .map_or(Some(IconStyle::TrafficLights3), |s| IconStyle::from_name(s))?;
            if file.thresholds.len() != style.count() {
                return None;
            }
            Rule::IconSet(IconSet {
                style,
                thresholds: file
                    .thresholds
                    .iter()
                    .map(|t| IconThreshold {
                        threshold: threshold(t),
                        inclusive: flag(t, "gte", true),
                    })
                    .collect(),
                reverse: flag(&file.options, "reverse", false),
                show_value: flag(&file.options, "showValue", true),
            })
        }
        _ => return None,
    };
    let format = if rule.has_format() {
        number::<usize>(a, "dxfId")
            .and_then(|i| dxfs.get(i))
            .copied()
            .unwrap_or_default()
    } else {
        StylePatch::default()
    };
    let priority = number(a, "priority").unwrap_or(u32::MAX);
    let mut out = ConditionalRule::new(ranges, rule, format);
    out.stop_if_true = flag(a, "stopIfTrue", false);
    Some((priority, out))
}

// ---- Writing --------------------------------------------------------------

/// A rule written as Excel writes it. The writer numbers priorities in
/// the order rules are added and keeps the formats; a formula rule
/// carries the format so the writer lists it among the `<dxf>` entries.
#[derive(Clone)]
struct FileFormat {
    kind: &'static str,
    /// Attributes after `type`, `dxfId` and `priority`, each with a
    /// leading space.
    attrs: String,
    body: String,
    sqref: String,
    carrier: ConditionalFormatFormula,
}

impl ConditionalFormat for FileFormat {
    fn validate(&self) -> Result<(), XlsxError> {
        Ok(())
    }

    fn rule(&self, dxf_index: Option<u32>, priority: u32, _range: &str, _guid: &str) -> String {
        let dxf = dxf_index.map_or_else(String::new, |i| format!(" dxfId=\"{i}\""));
        let head = format!(
            "<cfRule type=\"{}\"{dxf} priority=\"{priority}\"{}",
            self.kind, self.attrs
        );
        if self.body.is_empty() {
            format!("{head}/>")
        } else {
            format!("{head}>{}</cfRule>", self.body)
        }
    }

    fn x14_rule(&self, _priority: u32, _guid: &str) -> String {
        String::new()
    }

    fn format_as_mut(&mut self) -> Option<&mut Format> {
        ConditionalFormat::format_as_mut(&mut self.carrier)
    }

    fn format_index(&self) -> Option<u32> {
        ConditionalFormat::format_index(&self.carrier)
    }

    fn multi_range(&self) -> String {
        self.sqref.clone()
    }

    fn has_x14_extensions(&self) -> bool {
        false
    }

    fn has_x14_only(&self) -> bool {
        false
    }

    fn box_clone(&self) -> Box<dyn ConditionalFormat + Sync + Send> {
        Box::new(self.clone())
    }
}

/// Writes the sheet's conditional formats, highest priority first.
pub fn write_conditional_formats(
    book: &Book,
    sheet: SheetId,
    worksheet: &mut Worksheet,
) -> Result<(), XlsxError> {
    for rule in book.conditional_rules(sheet) {
        let Some(first) = rule.ranges.first() else {
            continue;
        };
        let file = file_format(rule);
        // MAX_COLS is 16 384, so every column fits in a u16.
        worksheet.add_conditional_format(
            first.start.row,
            first.start.col as u16,
            first.end.row,
            first.end.col as u16,
            &file,
        )?;
    }
    Ok(())
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// A formula as a `<formula>` element holds it: upper-cased, newer
/// functions prefixed with `_xlfn.` as Excel expects, and escaped.
fn formula_xml(text: &str) -> String {
    let src = formula::canonical(text);
    // The writer knows which functions need the prefix; borrow its work.
    let probe = ConditionalFormatFormula::new().set_rule(src.as_str());
    let xml = ConditionalFormat::rule(&probe, None, 1, "A1", "");
    let escaped = xml
        .split_once("<formula>")
        .and_then(|(_, rest)| rest.split_once("</formula>"))
        .map(|(f, _)| f.to_owned());
    let f = escaped.unwrap_or_else(|| escape(&src));
    format!("<formula>{f}</formula>")
}

fn cfvo(t: &Threshold, gte: Option<bool>) -> String {
    let mut out = format!("<cfvo type=\"{}\"", t.kind.name());
    if !matches!(t.kind, ThresholdKind::Min | ThresholdKind::Max) {
        out.push_str(&format!(
            " val=\"{}\"",
            escape(&formula::canonical(&t.value))
        ));
    }
    if gte == Some(false) {
        out.push_str(" gte=\"0\"");
    }
    out.push_str("/>");
    out
}

fn color_xml(c: Color) -> String {
    format!("<color rgb=\"FF{:06X}\"/>", c.to_rgb())
}

/// Excel's formula for a time period, for the cell `cell`.
fn period_formula(period: TimePeriod, cell: &str) -> String {
    let c = cell;
    match period {
        TimePeriod::Yesterday => format!("FLOOR({c},1)=TODAY()-1"),
        TimePeriod::Today => format!("FLOOR({c},1)=TODAY()"),
        TimePeriod::Tomorrow => format!("FLOOR({c},1)=TODAY()+1"),
        TimePeriod::Last7Days => format!("AND(TODAY()-FLOOR({c},1)<=6,FLOOR({c},1)<=TODAY())"),
        TimePeriod::LastWeek => format!(
            "AND(TODAY()-ROUNDDOWN({c},0)>=(WEEKDAY(TODAY())),TODAY()-ROUNDDOWN({c},0)<(WEEKDAY(TODAY())+7))"
        ),
        TimePeriod::ThisWeek => format!(
            "AND(TODAY()-ROUNDDOWN({c},0)<=WEEKDAY(TODAY())-1,ROUNDDOWN({c},0)-TODAY()<=7-WEEKDAY(TODAY()))"
        ),
        TimePeriod::NextWeek => format!(
            "AND(ROUNDDOWN({c},0)-TODAY()>(7-WEEKDAY(TODAY())),ROUNDDOWN({c},0)-TODAY()<(15-WEEKDAY(TODAY())))"
        ),
        TimePeriod::LastMonth => format!(
            "AND(MONTH({c})=MONTH(TODAY())-1,OR(YEAR({c})=YEAR(TODAY()),AND(MONTH({c})=1,YEAR({c})=YEAR(TODAY())-1)))"
        ),
        TimePeriod::ThisMonth => format!("AND(MONTH({c})=MONTH(TODAY()),YEAR({c})=YEAR(TODAY()))"),
        TimePeriod::NextMonth => format!(
            "AND(MONTH({c})=MONTH(TODAY())+1,OR(YEAR({c})=YEAR(TODAY()),AND(MONTH({c})=12,YEAR({c})=YEAR(TODAY())+1)))"
        ),
    }
}

fn file_format(rule: &ConditionalRule) -> FileFormat {
    let anchor = rule.anchor();
    let cell = anchor.to_string();
    let mut attrs = String::new();
    if rule.stop_if_true {
        attrs.push_str(" stopIfTrue=\"1\"");
    }
    let mut body = String::new();
    let kind = match &rule.rule {
        Rule::CellIs { op, value, second } => {
            attrs.push_str(&format!(" operator=\"{}\"", op.name()));
            body.push_str(&formula_xml(value));
            if let Some(second) = second.as_ref().filter(|_| op.is_range()) {
                body.push_str(&formula_xml(second));
            }
            "cellIs"
        }
        Rule::Text { op, text } => {
            let operator = match op {
                TextMatch::NotContains => "notContains",
                other => other.name(),
            };
            attrs.push_str(&format!(
                " operator=\"{operator}\" text=\"{}\"",
                escape(text)
            ));
            if let Some(f) = rule.rule.implied_formula(anchor) {
                body.push_str(&formula_xml(&f));
            }
            op.name()
        }
        Rule::Expression(f) => {
            body.push_str(&formula_xml(f));
            "expression"
        }
        Rule::Top {
            bottom,
            percent,
            rank,
        } => {
            if *percent {
                attrs.push_str(" percent=\"1\"");
            }
            if *bottom {
                attrs.push_str(" bottom=\"1\"");
            }
            attrs.push_str(&format!(" rank=\"{rank}\""));
            "top10"
        }
        Rule::Average {
            below,
            or_equal,
            std_dev,
        } => {
            if *below {
                attrs.push_str(" aboveAverage=\"0\"");
            }
            if *or_equal {
                attrs.push_str(" equalAverage=\"1\"");
            }
            if *std_dev > 0 {
                attrs.push_str(&format!(" stdDev=\"{std_dev}\""));
            }
            "aboveAverage"
        }
        Rule::Duplicates { unique: false } => "duplicateValues",
        Rule::Duplicates { unique: true } => "uniqueValues",
        Rule::Blanks { not } | Rule::Errors { not } => {
            if let Some(f) = rule.rule.implied_formula(anchor) {
                body.push_str(&formula_xml(&f));
            }
            match (&rule.rule, not) {
                (Rule::Blanks { .. }, false) => "containsBlanks",
                (Rule::Blanks { .. }, true) => "notContainsBlanks",
                (_, false) => "containsErrors",
                (_, true) => "notContainsErrors",
            }
        }
        Rule::TimePeriod(period) => {
            attrs.push_str(&format!(" timePeriod=\"{}\"", period.name()));
            body.push_str(&formula_xml(&period_formula(*period, &cell)));
            "timePeriod"
        }
        Rule::ColorScale(points) => {
            body.push_str("<colorScale>");
            for p in points {
                body.push_str(&cfvo(&p.threshold, None));
            }
            for p in points {
                body.push_str(&color_xml(p.color));
            }
            body.push_str("</colorScale>");
            "colorScale"
        }
        Rule::DataBar(bar) => {
            body.push_str(if bar.show_value {
                "<dataBar>"
            } else {
                "<dataBar showValue=\"0\">"
            });
            body.push_str(&cfvo(&bar.min, None));
            body.push_str(&cfvo(&bar.max, None));
            body.push_str(&color_xml(bar.color));
            body.push_str("</dataBar>");
            "dataBar"
        }
        Rule::IconSet(set) => {
            body.push_str("<iconSet");
            if set.style != IconStyle::TrafficLights3 {
                body.push_str(&format!(" iconSet=\"{}\"", set.style.name()));
            }
            if !set.show_value {
                body.push_str(" showValue=\"0\"");
            }
            if set.reverse {
                body.push_str(" reverse=\"1\"");
            }
            body.push('>');
            for t in &set.thresholds {
                body.push_str(&cfvo(&t.threshold, Some(t.inclusive)));
            }
            body.push_str("</iconSet>");
            "iconSet"
        }
    };
    let mut carrier = ConditionalFormatFormula::new().set_rule("TRUE");
    if rule.rule.has_format() && !rule.format.is_empty() {
        carrier = carrier.set_format(dxf_format(&rule.format));
    }
    FileFormat {
        kind,
        attrs,
        body,
        sqref: rule.ranges_text(),
        carrier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Border, BorderStyle, CellRef};

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    /// Conditional formatting as Excel writes it, including an Excel 2010
    /// data bar whose extension repeats the rule in `<extLst>`.
    const SHEET: &str = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><sheetData/>
        <conditionalFormatting sqref="B2:B10 D2:D10"><cfRule type="expression" dxfId="1" priority="3" stopIfTrue="1"><formula>AND($B2&gt;100,$C2&lt;&gt;"x &amp; y")</formula></cfRule><cfRule type="cellIs" dxfId="0" priority="1" operator="between"><formula>10</formula><formula>$F$1</formula></cfRule></conditionalFormatting>
        <conditionalFormatting sqref="C2:C10"><cfRule type="containsText" dxfId="0" priority="2" operator="containsText" text="red"><formula>NOT(ISERROR(SEARCH("red",C2)))</formula></cfRule><cfRule type="top10" dxfId="0" priority="4" percent="1" bottom="1" rank="15"/><cfRule type="aboveAverage" dxfId="0" priority="5" aboveAverage="0" equalAverage="1"/><cfRule type="timePeriod" dxfId="0" priority="6" timePeriod="last7Days"><formula>AND(TODAY()-FLOOR(C2,1)&lt;=6,FLOOR(C2,1)&lt;=TODAY())</formula></cfRule><cfRule type="uniqueValues" dxfId="0" priority="7"/><cfRule type="mystery" priority="8"/></conditionalFormatting>
        <conditionalFormatting sqref="E2:E10"><cfRule type="colorScale" priority="9"><colorScale><cfvo type="min"/><cfvo type="percentile" val="50"/><cfvo type="max"/><color rgb="FFF8696B"/><color rgb="FFFFEB84"/><color theme="9"/></colorScale></cfRule><cfRule type="dataBar" priority="10"><dataBar showValue="0"><cfvo type="min"/><cfvo type="formula" val="$G$1"/><color rgb="FF638EC6"/></dataBar><extLst><ext uri="{B025F937-C7B1-47D3-B67F-A62EFF666E3E}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{1}</x14:id></ext></extLst></cfRule><cfRule type="iconSet" priority="11"><iconSet iconSet="3Arrows" reverse="1"><cfvo type="percent" val="0"/><cfvo type="num" val="5"/><cfvo type="percent" val="67" gte="0"/></iconSet></cfRule></conditionalFormatting>
        <pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/>
        <extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings><x14:conditionalFormatting><x14:cfRule type="dataBar" id="{1}"><x14:dataBar minLength="0" maxLength="100"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/></x14:dataBar></x14:cfRule><xm:sqref>E2:E10</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#;

    #[test]
    fn reads_rules_as_excel_writes_them() {
        let red = StylePatch {
            fill: Some(Some(Color::rgb(0xFFC7CE))),
            ..StylePatch::default()
        };
        let bold = StylePatch {
            bold: Some(true),
            ..StylePatch::default()
        };
        let palette = Palette::new("", None);
        let (rules, skipped) = sheet_rules(SHEET, &[red, bold], &palette);
        assert_eq!(skipped, 1, "the mystery rule");
        let kinds: Vec<String> = rules.iter().map(|r| r.rule.to_string()).collect();
        assert_eq!(
            kinds,
            [
                "Cell value between 10 and $F$1",
                "Text contains \u{201c}red\u{201d}",
                "Formula: =AND($B2>100,$C2<>\"x & y\")",
                "Bottom 15%",
                "Values equal to or below average",
                "Dates: last7Days",
                "Unique values",
                "3-color scale",
                "Data bar",
                "Icon set (3Arrows)",
            ],
            "by priority; unknown kinds and Excel 2010 copies are skipped"
        );
        assert_eq!(rules[0].ranges, [range("B2:B10"), range("D2:D10")]);
        assert_eq!(rules[0].format, red);
        assert!(!rules[0].stop_if_true);
        assert_eq!(rules[2].format, bold);
        assert!(rules[2].stop_if_true);

        let Rule::ColorScale(points) = &rules[7].rule else {
            panic!("{:?}", rules[7].rule);
        };
        assert_eq!(points[1].threshold, Threshold::percentile(50.));
        assert_eq!(points[2].color, Color::rgb(0x70AD47), "theme accent 6");
        assert!(rules[7].format.is_empty());

        let Rule::DataBar(bar) = &rules[8].rule else {
            panic!();
        };
        assert_eq!(bar.max, Threshold::new(ThresholdKind::Formula, "$G$1"));
        assert!(!bar.show_value);

        let Rule::IconSet(set) = &rules[9].rule else {
            panic!();
        };
        assert!(set.reverse && set.show_value);
        assert_eq!(set.thresholds[1].threshold.value, "5");
        assert!(set.thresholds[1].inclusive && !set.thresholds[2].inclusive);
    }

    fn read_entry_of(path: &Path, name: &str) -> String {
        let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
        read_entry(&mut zip, name).unwrap()
    }

    /// One of each kind of rule, on Sheet1.
    fn every_rule() -> Vec<ConditionalRule> {
        let red = StylePatch {
            font_color: Some(Some(Color::rgb(0x9C0006))),
            fill: Some(Some(Color::rgb(0xFFC7CE))),
            ..StylePatch::default()
        };
        let boxed = StylePatch {
            bold: Some(true),
            italic: Some(true),
            underline: Some(zcel_core::Underline::Single),
            strikethrough: Some(true),
            bottom: Some(Some(Border {
                style: BorderStyle::Medium,
                color: Some(Color::rgb(0x0070C0)),
            })),
            ..StylePatch::default()
        };
        let r = |ranges: &str, rule: Rule, format: StylePatch| {
            ConditionalRule::new(ranges.split(' ').map(range).collect(), rule, format)
        };
        let mut stop = r(
            "A1:A9 C1:C9",
            Rule::Expression("AND($B1>100, LEN(A1)<5, XLOOKUP(1,B1:B2,C1:C2)=\"a&b\")".into()),
            boxed,
        );
        stop.stop_if_true = true;
        let mut icons = IconSet::new(IconStyle::Rating4);
        icons.reverse = true;
        icons.show_value = false;
        icons.thresholds[2].inclusive = false;
        icons.thresholds[3].threshold = Threshold::new(ThresholdKind::Number, "100");
        let mut bar = DataBar::new(Color::rgb(0x63BE7B));
        bar.min = Threshold::new(ThresholdKind::Number, "0");
        bar.max = Threshold::percentile(90.);
        vec![
            stop,
            r(
                "B1:B9",
                Rule::CellIs {
                    op: Comparison::NotBetween,
                    value: "-5".into(),
                    second: Some("$D$1*2".into()),
                },
                red,
            ),
            r(
                "B1:B9",
                Rule::CellIs {
                    op: Comparison::GreaterOrEqual,
                    value: "\"m\"".into(),
                    second: None,
                },
                red,
            ),
            r(
                "C2:C5",
                Rule::Text {
                    op: TextMatch::NotContains,
                    text: "say \"hi\" & <bye>".into(),
                },
                red,
            ),
            r(
                "C2:C5",
                Rule::Text {
                    op: TextMatch::EndsWith,
                    text: "z".into(),
                },
                red,
            ),
            r(
                "D1:D9",
                Rule::Top {
                    bottom: true,
                    percent: false,
                    rank: 3,
                },
                red,
            ),
            r(
                "D1:D9",
                Rule::Average {
                    below: false,
                    or_equal: false,
                    std_dev: 2,
                },
                red,
            ),
            r("E1:E9", Rule::Duplicates { unique: false }, red),
            r("E1:E9", Rule::Blanks { not: true }, red),
            r("E1:E9", Rule::Errors { not: false }, red),
            r("F1:F9", Rule::TimePeriod(TimePeriod::NextMonth), red),
            r(
                "G1:G9",
                Rule::ColorScale(vec![
                    ScalePoint {
                        threshold: Threshold::new(ThresholdKind::Formula, "$H$1"),
                        color: Color::rgb(0xFFFFFF),
                    },
                    ScalePoint {
                        threshold: Threshold::max(),
                        color: Color::rgb(0x5A8AC6),
                    },
                ]),
                StylePatch::default(),
            ),
            r("H1:H9", Rule::DataBar(bar), StylePatch::default()),
            r("I1:I9", Rule::IconSet(icons), StylePatch::default()),
        ]
    }

    #[test]
    fn every_rule_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rules.xlsx");
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(sheet, CellRef::new(0, 1), "150").unwrap();
        book.set_conditional_rules(sheet, every_rule());
        let on_other = ConditionalRule::new(
            vec![range("A1")],
            Rule::Duplicates { unique: true },
            StylePatch {
                fill: Some(Some(Color::rgb(0xFFFF00))),
                ..StylePatch::default()
            },
        );
        book.set_conditional_rules(other, vec![on_other.clone()]);
        crate::save(&book, sheet, &path).unwrap();

        let loaded = crate::load(&path).unwrap().book;
        assert_eq!(loaded.conditional_rules(loaded.first_sheet()), every_rule());
        let other = loaded.sheet_by_name("Other").unwrap();
        assert_eq!(loaded.conditional_rules(other), [on_other]);

        // Written the way Excel writes them.
        let xml = read_entry_of(&path, "xl/worksheets/sheet1.xml");
        for part in [
            r#"<conditionalFormatting sqref="A1:A9 C1:C9"><cfRule type="expression" dxfId="0" priority="1" stopIfTrue="1"><formula>AND($B1&gt;100, LEN(A1)&lt;5, _xlfn.XLOOKUP(1,B1:B2,C1:C2)="a&amp;b")</formula></cfRule></conditionalFormatting>"#,
            r#"<cfRule type="cellIs" dxfId="1" priority="2" operator="notBetween"><formula>-5</formula><formula>$D$1*2</formula></cfRule>"#,
            r#"<cfRule type="notContainsText" dxfId="1" priority="4" operator="notContains" text="say &quot;hi&quot; &amp; &lt;bye&gt;"><formula>ISERROR(SEARCH("say ""hi"" &amp; &lt;bye&gt;",C2))</formula></cfRule>"#,
            r#"<cfRule type="top10" dxfId="1" priority="6" bottom="1" rank="3"/>"#,
            r#"<cfRule type="timePeriod" dxfId="1" priority="11" timePeriod="nextMonth"><formula>AND(MONTH(F1)=MONTH(TODAY())+1"#,
            r#"<cfRule type="colorScale" priority="12"><colorScale><cfvo type="formula" val="$H$1"/><cfvo type="max"/><color rgb="FFFFFFFF"/><color rgb="FF5A8AC6"/></colorScale></cfRule>"#,
            r#"<iconSet iconSet="4Rating" showValue="0" reverse="1"><cfvo type="percent" val="0"/><cfvo type="percent" val="25"/><cfvo type="percent" val="50" gte="0"/><cfvo type="num" val="100"/></iconSet>"#,
        ] {
            assert!(xml.contains(part), "{part}\nin\n{xml}");
        }
        let styles = read_entry_of(&path, "xl/styles.xml");
        assert!(
            styles.contains(r#"<dxfs count="3">"#)
                && styles.contains(
                    r#"<fill><patternFill><bgColor rgb="FFFFC7CE"/></patternFill></fill>"#
                ),
            "{styles}"
        );
    }
}
