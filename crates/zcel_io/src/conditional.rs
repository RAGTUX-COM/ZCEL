//! Conditional formats in xlsx: `<conditionalFormatting>` in each
//! worksheet, with the formats they apply kept as `<dxf>` entries of
//! `styles.xml`.
//!
//! Rules are read and written in the form Excel uses (ECMA-376). Formulas
//! in a rule are relative to the top-left corner of its ranges, as in
//! zcel. Excel 2010 additions kept in `<extLst>` (data bar options such as
//! negative bars, the axis and automatic ends, icon sets Excel 2007 lacks
//! and rules reading other sheets) are read and written beside their Excel
//! 2007 form.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;
use rust_xlsxwriter::{ConditionalFormat, ConditionalFormatFormula, Format, Worksheet, XlsxError};
use zcel_core::{
    BarAxis, BarDirection, Book, CellRange, Color, Comparison, ConditionalRule, DataBar, IconSet,
    IconStyle, IconThreshold, KeptFormat, Rule, ScalePoint, SheetId, TextMatch, Threshold,
    ThresholdKind, TimePeriod, formula,
};

use crate::archive::Archive;
use crate::layout::attributes;
use crate::package::{Child, Doc, Tag, children, inner_text, local, split_element};
use crate::report::{LoadReport, NotUnderstood};
use crate::styles::{Palette, RuleFormat, RuleFormats, rule_formats};

type Attrs = HashMap<String, String>;

/// The conditional formats of every worksheet, by sheet name, highest
/// priority first. Rules of kinds we do not know are reported and left
/// out. Returns `None` if the package cannot be read.
pub(crate) fn read_conditional_formats(
    archive: &Archive,
    report: &mut LoadReport,
) -> Option<HashMap<String, Vec<ConditionalRule>>> {
    let workbook = archive.read_entry("xl/workbook.xml")?;
    let rels = archive.read_entry("xl/_rels/workbook.xml.rels")?;
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = Palette::new(&styles, theme.as_deref());
    let dxfs = rule_formats(&styles, &palette);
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
        let Some(xml) = archive.read_entry(&entry) else {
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

/// A `<cfRule>` (or `<x14:cfRule>`) as the file has it.
#[derive(Debug, Default)]
struct FileRule {
    /// The element's attributes, by local name.
    attrs: Attrs,
    formulas: Vec<String>,
    /// `<cfvo>` attributes, in order; an x14 `<xm:f>` value is `val`.
    thresholds: Vec<Attrs>,
    colors: Vec<Option<Color>>,
    /// Attributes of the `<dataBar>`, `<iconSet>` or `<colorScale>` inside.
    options: Attrs,
    /// The custom icons of an x14 icon set, `(iconSet, iconId)` per
    /// threshold.
    icons: Vec<(String, u8)>,
    /// Colours an x14 data bar names, by element name (`borderColor`,
    /// `negativeFillColor`, `negativeBorderColor`, `axisColor`).
    named_colors: HashMap<String, Option<Color>>,
    /// The id the rule's x14 extension carries.
    x14_id: Option<String>,
    /// A format given inline, as x14 rules carry it.
    inline_format: Option<RuleFormat>,
    /// An `<x14:cfRule>` rather than a `<cfRule>`.
    x14: bool,
    /// The element's content and the whole element, as written, for kinds
    /// zcel does not know.
    body: String,
    raw: String,
}

/// The rules of one worksheet part and how many were malformed: the
/// Excel 2007 ones, then the Excel 2010 extension, which adds options to
/// data bars (matched by id) and holds whole rules of its own.
fn sheet_rules(xml: &str, dxfs: &[RuleFormat], palette: &Palette) -> (Vec<ConditionalRule>, usize) {
    let Some(doc) = Doc::parse(xml) else {
        return (Vec::new(), 0);
    };
    let mut found: Vec<(u32, ConditionalRule)> = Vec::new();
    let mut skipped = 0;
    // Where each rule with an x14 extension ended up, by its id.
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for cf in doc.children_named("conditionalFormatting") {
        let tag = Tag::parse(&cf.xml);
        let ranges = tag
            .as_ref()
            .and_then(|t| t.get("sqref"))
            .map(|s| parse_sqref(&s))
            .unwrap_or_default();
        // A pivot table's rule, which the table names by its priority;
        // Excel writes one whose parts of the table show nothing (a
        // field moved to the filters) over no cells.
        let pivot = tag
            .and_then(|t| t.get("pivot"))
            .is_some_and(|p| matches!(p.as_str(), "1" | "true"));
        if ranges.is_empty() && !pivot {
            continue;
        }
        for rule in children(&cf.xml)
            .iter()
            .filter(|c| local(&c.name) == "cfRule")
        {
            let file = file_rule(&rule.xml, palette);
            let id = file.x14_id.clone();
            match convert(file, ranges.clone(), dxfs) {
                Some(mut rule) => {
                    if pivot {
                        rule.1.pivot = Some(rule.0);
                    }
                    if let Some(id) = id {
                        by_id.insert(id, found.len());
                    }
                    found.push(rule);
                }
                None => skipped += 1,
            }
        }
    }
    for cf in x14_formattings(&doc) {
        let kids = children(&cf.xml);
        let ranges = kids
            .iter()
            .find(|k| local(&k.name) == "sqref")
            .map(|s| parse_sqref(&inner_text(&s.xml)))
            .unwrap_or_default();
        for rule in kids.iter().filter(|k| local(&k.name) == "cfRule") {
            let file = file_rule(&rule.xml, palette);
            let is_bar = file.attrs.get("type").is_some_and(|t| t == "dataBar");
            let extends = file.attrs.get("id").and_then(|id| by_id.get(id)).copied();
            if let (true, Some(i)) = (is_bar, extends) {
                if let Rule::DataBar(bar) = &mut found[i].1.rule {
                    extend_bar(bar, &file);
                }
                continue;
            }
            if ranges.is_empty() {
                continue;
            }
            match convert(file, ranges.clone(), dxfs) {
                Some(rule) => found.push(rule),
                None => skipped += 1,
            }
        }
    }
    // Lower numbers come first; rules with the same priority keep their
    // order in the file.
    found.sort_by_key(|(priority, _)| *priority);
    (found.into_iter().map(|(_, rule)| rule).collect(), skipped)
}

/// The `<x14:conditionalFormatting>` elements of a worksheet's extensions.
fn x14_formattings(doc: &Doc) -> Vec<Child> {
    doc.children_named("extLst")
        .flat_map(|e| children(&e.xml))
        .flat_map(|ext| children(&ext.xml))
        .filter(|c| local(&c.name) == "conditionalFormattings")
        .flat_map(|c| children(&c.xml))
        .filter(|c| local(&c.name) == "conditionalFormatting")
        .collect()
}

/// A tag's attributes by local name.
fn local_attrs(tag: &Tag) -> Attrs {
    tag.attrs
        .iter()
        .map(|(k, _)| (local(k).to_owned(), tag.get(k).unwrap_or_default()))
        .collect()
}

/// Everything a rule element says, in either form.
fn file_rule(xml: &str, palette: &Palette) -> FileRule {
    let Some((tag, inner)) = split_element(xml) else {
        return FileRule::default();
    };
    let mut file = FileRule {
        attrs: local_attrs(&tag),
        x14: tag.name.contains(':'),
        body: inner.to_owned(),
        raw: xml.to_owned(),
        ..FileRule::default()
    };
    for child in children(xml) {
        match local(&child.name) {
            "formula" | "f" => file.formulas.push(inner_text(&child.xml)),
            container @ ("dataBar" | "iconSet" | "colorScale") => {
                if container != "colorScale"
                    && let Some(t) = Tag::parse(&child.xml)
                {
                    file.options = local_attrs(&t);
                }
                for k in children(&child.xml) {
                    let Some(t) = Tag::parse(&k.xml) else {
                        continue;
                    };
                    let a = local_attrs(&t);
                    match local(&k.name) {
                        "cfvo" => {
                            let mut a = a;
                            if let Some(f) = children(&k.xml).iter().find(|c| local(&c.name) == "f")
                            {
                                a.insert("val".to_owned(), inner_text(&f.xml));
                            }
                            file.thresholds.push(a);
                        }
                        "color" => file.colors.push(palette.color(&a)),
                        "cfIcon" => {
                            if let (Some(set), Some(id)) = (
                                a.get("iconSet"),
                                a.get("iconId").and_then(|i| i.parse().ok()),
                            ) {
                                file.icons.push((set.clone(), id));
                            }
                        }
                        name @ ("borderColor"
                        | "negativeFillColor"
                        | "negativeBorderColor"
                        | "axisColor") => {
                            file.named_colors.insert(name.to_owned(), palette.color(&a));
                        }
                        _ => {}
                    }
                }
            }
            "extLst" => {
                for ext in children(&child.xml) {
                    for e in children(&ext.xml) {
                        if local(&e.name) == "id" {
                            file.x14_id = Some(inner_text(&e.xml));
                        }
                    }
                }
            }
            "dxf" => {
                let wrapped = format!("<dxfs>{}</dxfs>", child.xml);
                file.inline_format = rule_formats(&wrapped, palette).into_iter().next();
            }
            _ => {}
        }
    }
    file
}

/// Puts the Excel 2010 options of an x14 data bar on the bar its id
/// matched.
fn extend_bar(bar: &mut DataBar, file: &FileRule) {
    let o = &file.options;
    if let Some(n) = number(o, "minLength") {
        bar.min_length = n;
    }
    if let Some(n) = number(o, "maxLength") {
        bar.max_length = n;
    }
    // The extension's ends say what the 2007 part cannot: automatic ones.
    if let [min, max] = file.thresholds.as_slice() {
        bar.min = threshold(min);
        bar.max = threshold(max);
    }
    bar.gradient = flag(o, "gradient", true);
    bar.direction = o
        .get("direction")
        .and_then(|d| BarDirection::from_name(d))
        .unwrap_or_default();
    bar.axis = match o.get("axisPosition").map(String::as_str) {
        Some("middle") => BarAxis::Midpoint,
        Some("none") => BarAxis::None,
        _ => BarAxis::Automatic,
    };
    let named = |name: &str| file.named_colors.get(name).copied().flatten();
    let border = flag(o, "border", false);
    if border {
        bar.border_color = named("borderColor").or(Some(bar.color));
    }
    if !flag(o, "negativeBarColorSameAsPositive", false) {
        bar.negative_color = named("negativeFillColor");
    }
    if border && !flag(o, "negativeBarBorderColorSameAsPositive", true) {
        bar.negative_border_color = named("negativeBorderColor");
    }
    bar.axis_color = named("axisColor");
}

/// The attributes of a rule other than its type, format and priority, each
/// with a leading space, in a fixed order.
fn other_attrs(a: &Attrs) -> String {
    let mut keys: Vec<&String> = a
        .keys()
        .filter(|k| !matches!(k.as_str(), "type" | "dxfId" | "priority"))
        .collect();
    keys.sort();
    keys.iter()
        .map(|k| format!(" {k}=\"{}\"", escape(&a[*k])))
        .collect()
}

/// `A1:B5 D2 F:G`, as `sqref` attributes list ranges. Excel writes whole
/// columns out (`F1:G1048576`); other programs do not.
fn parse_sqref(text: &str) -> Vec<CellRange> {
    text.split_whitespace()
        .filter_map(|part| crate::validation::parse_range(&part.replace('$', "")))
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
    let kind = a
        .get("type")
        .and_then(|name| ThresholdKind::from_name(name))
        .unwrap_or(ThresholdKind::Min);
    let value = a.get("val").map(|v| our_formula(v)).unwrap_or_default();
    if kind.has_value() {
        Threshold::new(kind, value)
    } else {
        Threshold::new(kind, "")
    }
}

/// The rule a `<cfRule>` describes and its priority, or `None` for kinds
/// we do not know or rules missing what they need.
fn convert(
    file: FileRule,
    ranges: Vec<CellRange>,
    dxfs: &[RuleFormat],
) -> Option<(u32, ConditionalRule)> {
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
            let mut bar = DataBar::new(color);
            bar.min = threshold(min);
            bar.max = threshold(max);
            bar.show_value = flag(&file.options, "showValue", true);
            if let Some(n) = number(&file.options, "minLength") {
                bar.min_length = n;
            }
            if let Some(n) = number(&file.options, "maxLength") {
                bar.max_length = n;
            }
            if file.x14 {
                extend_bar(&mut bar, &file);
            }
            Rule::DataBar(bar)
        }
        "iconSet" => {
            let style = file
                .options
                .get("iconSet")
                .map_or(Some(IconStyle::TrafficLights3), |s| IconStyle::from_name(s))?;
            if file.thresholds.len() != style.count() {
                return None;
            }
            let custom = (flag(&file.options, "custom", false)
                && file.icons.len() == style.count())
            .then(|| {
                file.icons
                    .iter()
                    .map(|(set, id)| match set.as_str() {
                        "NoIcons" => None,
                        name => IconStyle::from_name(name).map(|s| (s, *id)),
                    })
                    .collect()
            });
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
                custom,
            })
        }
        // Kinds zcel does not know are kept as written.
        _ if file.x14 => Rule::ForeignX14(file.raw.clone()),
        _ => Rule::Foreign {
            kind: kind.to_owned(),
            attrs: other_attrs(a),
            body: file.body.clone(),
        },
    };
    let format = if !rule.has_format() {
        RuleFormat::default()
    } else if let Some(inline) = file.inline_format {
        inline
    } else {
        number::<usize>(a, "dxfId")
            .and_then(|i| dxfs.get(i))
            .cloned()
            .unwrap_or_default()
    };
    let priority = number(a, "priority").unwrap_or(u32::MAX);
    let mut out = ConditionalRule::new(ranges, rule, format.patch);
    out.number_format = format.number_format;
    // An x14 rule's own element (`x14:dxf`) is not a stylesheet's.
    out.kept = format.text.starts_with("<dxf").then(|| KeptFormat {
        format: out.format,
        number_format: out.number_format.clone(),
        text: format.text.into(),
    });
    out.stop_if_true = flag(a, "stopIfTrue", false);
    Some((priority, out))
}

// ---- Writing --------------------------------------------------------------

/// A rule written as Excel writes it. The writer numbers priorities in
/// the order rules are added and keeps the formats; a formula rule
/// carries the format so the writer lists it among the `<dxf>` entries.
#[derive(Clone)]
struct FileFormat {
    kind: String,
    /// Attributes after `type`, `dxfId` and `priority`, each with a
    /// leading space.
    attrs: String,
    body: String,
    sqref: String,
    carrier: ConditionalFormatFormula,
    /// The rule's Excel 2010 form (an `x14:cfRule` element) with `{GUID}`
    /// and `{PRIORITY}` to fill in, for rules that have one.
    x14: Option<String>,
    /// The rule exists only in its Excel 2010 form.
    x14_only: bool,
}

const X14_EXT_URI: &str = "{B025F937-C7B1-47D3-B67F-A62EFF666E3E}";
const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

impl ConditionalFormat for FileFormat {
    fn validate(&self) -> Result<(), XlsxError> {
        Ok(())
    }

    fn rule(&self, dxf_index: Option<u32>, priority: u32, _range: &str, guid: &str) -> String {
        let dxf = dxf_index.map_or_else(String::new, |i| format!(" dxfId=\"{i}\""));
        let head = format!(
            "<cfRule type=\"{}\"{dxf} priority=\"{priority}\"{}",
            self.kind, self.attrs
        );
        let mut body = self.body.clone();
        if self.x14.is_some() {
            // The id that ties the rule to its Excel 2010 extension.
            body.push_str(&format!(
                "<extLst><ext xmlns:x14=\"{X14_NS}\" uri=\"{X14_EXT_URI}\"><x14:id>{guid}</x14:id></ext></extLst>"
            ));
        }
        if body.is_empty() {
            format!("{head}/>")
        } else {
            format!("{head}>{body}</cfRule>")
        }
    }

    fn x14_rule(&self, priority: u32, guid: &str) -> String {
        self.x14.as_deref().map_or_else(String::new, |x| {
            x.replace("{GUID}", guid)
                .replace("{PRIORITY}", &priority.to_string())
        })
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
        self.x14.is_some()
    }

    fn has_x14_only(&self) -> bool {
        self.x14_only
    }

    fn box_clone(&self) -> Box<dyn ConditionalFormat + Sync + Send> {
        Box::new(self.clone())
    }
}

/// Writes the sheet's conditional formats, highest priority first, their
/// colours as `colors` gives them to the writer.
pub(crate) fn write_conditional_formats(
    book: &Book,
    sheet: SheetId,
    worksheet: &mut Worksheet,
    colors: &mut crate::color_marks::ColorMarks,
    formats: &mut RuleFormats,
) -> Result<(), XlsxError> {
    for rule in book.conditional_rules(sheet) {
        let format = rule.rule.has_format().then(|| formats.mark(rule)).flatten();
        let rule = &colors.rule(rule);
        // A pivot table's rule over no cells goes at A1 for now; the
        // package takes its range away (`package::pivot_formats`).
        let first = match rule.ranges.first() {
            Some(first) => *first,
            None if rule.pivot.is_some() => {
                zcel_core::CellRange::single(zcel_core::CellRef::new(0, 0))
            }
            None => continue,
        };
        let file = file_format(rule, format);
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
    let mut out = format!("<cfvo type=\"{}\"", t.kind.name_2007());
    if t.kind.has_value() {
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

/// A threshold as the Excel 2010 extension writes it: the value in an
/// `<xm:f>` child.
fn x14_cfvo(t: &Threshold) -> String {
    let kind = t.kind.name();
    if !t.kind.has_value() {
        format!("<x14:cfvo type=\"{kind}\"/>")
    } else {
        format!(
            "<x14:cfvo type=\"{kind}\"><xm:f>{}</xm:f></x14:cfvo>",
            escape(&formula::canonical(&t.value))
        )
    }
}

fn x14_color(tag: &str, c: Color) -> String {
    format!("<x14:{tag} rgb=\"FF{:06X}\"/>", c.to_rgb())
}

/// A data bar's lengths as attributes, each left out where it is the
/// default (10 and 90), as Excel writes them.
fn lengths(bar: &DataBar) -> String {
    let mut out = String::new();
    if bar.min_length != 10 {
        out.push_str(&format!(" minLength=\"{}\"", bar.min_length));
    }
    if bar.max_length != 90 {
        out.push_str(&format!(" maxLength=\"{}\"", bar.max_length));
    }
    out
}

/// The Excel 2010 form of a data bar with options Excel 2007 lacks.
fn x14_data_bar(bar: &DataBar) -> String {
    let mut attrs = lengths(bar);
    if bar.border_color.is_some() {
        attrs.push_str(" border=\"1\"");
    }
    if !bar.gradient {
        attrs.push_str(" gradient=\"0\"");
    }
    if bar.direction != BarDirection::Context {
        attrs.push_str(&format!(" direction=\"{}\"", bar.direction.name()));
    }
    if bar.negative_color.is_none() {
        attrs.push_str(" negativeBarColorSameAsPositive=\"1\"");
    }
    if bar.border_color.is_some() && bar.negative_border_color.is_some() {
        attrs.push_str(" negativeBarBorderColorSameAsPositive=\"0\"");
    }
    match bar.axis {
        BarAxis::Automatic => {}
        BarAxis::Midpoint => attrs.push_str(" axisPosition=\"middle\""),
        BarAxis::None => attrs.push_str(" axisPosition=\"none\""),
    }
    let mut body = x14_cfvo(&bar.min);
    body.push_str(&x14_cfvo(&bar.max));
    if let Some(c) = bar.border_color {
        body.push_str(&x14_color("borderColor", c));
    }
    if let Some(c) = bar.negative_color {
        body.push_str(&x14_color("negativeFillColor", c));
    }
    if let Some(c) = bar.negative_border_color {
        body.push_str(&x14_color("negativeBorderColor", c));
    }
    if bar.axis != BarAxis::None {
        body.push_str(&x14_color(
            "axisColor",
            bar.axis_color.unwrap_or(Color::rgb(0)),
        ));
    }
    format!(
        "<x14:cfRule type=\"dataBar\" id=\"{{GUID}}\"><x14:dataBar{attrs}>{body}</x14:dataBar></x14:cfRule>"
    )
}

/// The Excel 2010 form of an icon set with a style or icons Excel 2007
/// lacks.
fn x14_icon_set(set: &IconSet) -> String {
    let mut attrs = String::new();
    if set.style != IconStyle::TrafficLights3 {
        attrs.push_str(&format!(" iconSet=\"{}\"", set.style.name()));
    }
    if !set.show_value {
        attrs.push_str(" showValue=\"0\"");
    }
    if set.reverse {
        attrs.push_str(" reverse=\"1\"");
    }
    if set.custom.is_some() {
        attrs.push_str(" custom=\"1\"");
    }
    let mut body = String::new();
    for t in &set.thresholds {
        let mut cfvo = x14_cfvo(&t.threshold);
        if !t.inclusive {
            cfvo = cfvo.replacen("<x14:cfvo ", "<x14:cfvo gte=\"0\" ", 1);
        }
        body.push_str(&cfvo);
    }
    if let Some(custom) = &set.custom {
        for icon in custom {
            body.push_str(&match icon {
                Some((style, i)) => {
                    format!("<x14:cfIcon iconSet=\"{}\" iconId=\"{i}\"/>", style.name())
                }
                None => "<x14:cfIcon iconSet=\"NoIcons\" iconId=\"0\"/>".to_owned(),
            });
        }
    }
    format!(
        "<x14:cfRule type=\"iconSet\" priority=\"{{PRIORITY}}\" id=\"{{GUID}}\"><x14:iconSet{attrs}>{body}</x14:iconSet></x14:cfRule>"
    )
}

/// A kept `<x14:cfRule>` with its priority and id given afresh.
fn x14_foreign(xml: &str) -> String {
    match split_element(xml) {
        Some((mut tag, inner)) => {
            tag.set("priority", "{PRIORITY}");
            tag.set("id", "{GUID}");
            tag.to_xml(inner)
        }
        None => xml.to_owned(),
    }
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

fn file_format(rule: &ConditionalRule, format: Option<Format>) -> FileFormat {
    let anchor = rule.anchor();
    let cell = anchor.to_string();
    let mut attrs = String::new();
    if rule.stop_if_true {
        attrs.push_str(" stopIfTrue=\"1\"");
    }
    let mut body = String::new();
    let mut x14: Option<String> = None;
    let mut x14_only = false;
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
            // Excel leaves Excel 2010's whole-cell lengths out of the 2007
            // part, so Excel 2007 draws its own.
            body.push_str("<dataBar");
            if (bar.min_length, bar.max_length) != (0, 100) {
                body.push_str(&lengths(bar));
            }
            if !bar.show_value {
                body.push_str(" showValue=\"0\"");
            }
            body.push('>');
            body.push_str(&cfvo(&bar.min, None));
            body.push_str(&cfvo(&bar.max, None));
            body.push_str(&color_xml(bar.color));
            body.push_str("</dataBar>");
            if bar.has_x14_options() {
                x14 = Some(x14_data_bar(bar));
            }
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
            if set.is_x14() {
                x14 = Some(x14_icon_set(set));
                x14_only = true;
            }
            "iconSet"
        }
        Rule::Foreign {
            kind,
            attrs: more,
            body: inner,
        } => {
            attrs.push_str(more);
            body.push_str(inner);
            kind.as_str()
        }
        Rule::ForeignX14(xml) => {
            x14 = Some(x14_foreign(xml));
            x14_only = true;
            "expression"
        }
    };
    let mut carrier = ConditionalFormatFormula::new().set_rule("TRUE");
    if let Some(format) = format {
        carrier = carrier.set_format(format);
    }
    FileFormat {
        kind: kind.to_owned(),
        attrs,
        body,
        sqref: rule.ranges_text(),
        carrier,
        x14,
        x14_only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{Border, BorderStyle, CellRef, StylePatch};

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
        <extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}"><x14:conditionalFormattings><x14:conditionalFormatting><x14:cfRule type="dataBar" id="{1}"><x14:dataBar minLength="0" maxLength="100"><x14:cfvo type="autoMin"/><x14:cfvo type="formula"><xm:f>$G$1</xm:f></x14:cfvo></x14:dataBar></x14:cfRule><xm:sqref>E2:E10</xm:sqref></x14:conditionalFormatting></x14:conditionalFormattings></ext></extLst></worksheet>"#;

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
        let formats = [red, bold].map(|patch| RuleFormat {
            patch,
            ..RuleFormat::default()
        });
        let palette = Palette::new("", None);
        let (rules, skipped) = sheet_rules(SHEET, &formats, &palette);
        assert_eq!(skipped, 0, "the mystery rule is kept, not skipped");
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
                "Rule zcel cannot show (mystery)",
                "3-color scale",
                "Data bar",
                "Icon set (3Arrows)",
            ],
            "by priority; the Excel 2010 copy of the bar extends it"
        );
        assert_eq!(
            rules[7].rule,
            Rule::Foreign {
                kind: "mystery".into(),
                attrs: String::new(),
                body: String::new(),
            }
        );
        assert_eq!(rules[0].ranges, [range("B2:B10"), range("D2:D10")]);
        assert_eq!(rules[0].format, red);
        assert!(!rules[0].stop_if_true);
        assert_eq!(rules[2].format, bold);
        assert!(rules[2].stop_if_true);

        let Rule::ColorScale(points) = &rules[8].rule else {
            panic!("{:?}", rules[8].rule);
        };
        assert_eq!(points[1].threshold, Threshold::percentile(50.));
        assert_eq!(points[2].color.to_rgb(), 0x70AD47, "theme accent 6");
        assert_eq!(points[2].color.theme().map(|(i, _)| i), Some(9));
        assert!(rules[8].format.is_empty());

        let Rule::DataBar(bar) = &rules[9].rule else {
            panic!();
        };
        assert_eq!(bar.max, Threshold::new(ThresholdKind::Formula, "$G$1"));
        // The Excel 2010 copy says the start is automatic.
        assert_eq!(bar.min.kind, ThresholdKind::AutoMin);
        assert!(!bar.show_value);
        // The Excel 2010 copy gave it full-width lengths.
        assert_eq!((bar.min_length, bar.max_length), (0, 100));
        assert!(bar.has_x14_options() && bar.negative_color.is_none());

        let Rule::IconSet(set) = &rules[10].rule else {
            panic!();
        };
        assert!(set.reverse && set.show_value);
        assert_eq!(set.thresholds[1].threshold.value, "5");
        assert!(set.thresholds[1].inclusive && !set.thresholds[2].inclusive);
    }

    fn read_entry_of(path: &std::path::Path, name: &str) -> String {
        let archive = Archive::open(path).unwrap();
        archive.read_entry(name).unwrap().to_string()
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
        let mut bar_2010 = DataBar::new(Color::rgb(0x638EC6));
        bar_2010.min = Threshold::new(ThresholdKind::AutoMin, "");
        bar_2010.max = Threshold::new(ThresholdKind::AutoMax, "");
        bar_2010.min_length = 0;
        bar_2010.max_length = 100;
        bar_2010.negative_color = Some(Color::rgb(0xFF0000));
        bar_2010.border_color = Some(Color::rgb(0x638EC6));
        bar_2010.negative_border_color = Some(Color::rgb(0xFF0000));
        bar_2010.axis_color = Some(Color::rgb(0x000000));
        bar_2010.axis = zcel_core::BarAxis::Midpoint;
        bar_2010.gradient = false;
        let mut custom = IconSet::new(IconStyle::Triangles3);
        custom.custom = Some(vec![
            Some((IconStyle::Arrows3, 0)),
            None,
            Some((IconStyle::Stars3, 2)),
        ]);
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
            r("J1:J9", Rule::DataBar(bar_2010), StylePatch::default()),
            r("K1:K9", Rule::IconSet(custom), StylePatch::default()),
            r(
                "L1:L9",
                Rule::Foreign {
                    kind: "mystery".into(),
                    attrs: " operator=\"odd\"".into(),
                    body: "<formula>1</formula>".into(),
                },
                red,
            ),
            r(
                "M1:M9",
                Rule::ForeignX14(
                    r#"<x14:cfRule type="futureKind" priority="1" id="{OLD}"><x14:dxf/></x14:cfRule>"#.into(),
                ),
                StylePatch::default(),
            ),
        ]
    }

    /// Other programs write whole columns and rows short.
    #[test]
    fn rules_of_whole_columns_and_rows_are_read() {
        let xml = r#"<worksheet><sheetData/><conditionalFormatting sqref="B:C 3:3"><cfRule type="uniqueValues" priority="1"/></conditionalFormatting></worksheet>"#;
        let (rules, skipped) = sheet_rules(xml, &[], &Palette::new("", None));
        assert_eq!(skipped, 0);
        assert_eq!(
            rules[0].ranges,
            [range("B1:C1048576"), range("A3:XFD3")],
            "written out, as Excel has them"
        );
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
        let expected = every_rule();
        let got = loaded.conditional_rules(loaded.first_sheet());
        let n = expected.len() - 1;
        assert_eq!(&got[..n], &expected[..n]);
        // A kept Excel 2010 rule comes back with the priority and id it was
        // written with.
        assert_eq!(got[n].ranges, expected[n].ranges);
        assert!(
            matches!(&got[n].rule, Rule::ForeignX14(xml) if xml.contains("futureKind") && !xml.contains("{OLD}")),
            "{:?}",
            got[n].rule
        );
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
            r#"<x14:dataBar minLength="0" maxLength="100" border="1" gradient="0" negativeBarBorderColorSameAsPositive="0" axisPosition="middle"><x14:cfvo type="autoMin"/><x14:cfvo type="autoMax"/><x14:borderColor rgb="FF638EC6"/><x14:negativeFillColor rgb="FFFF0000"/><x14:negativeBorderColor rgb="FFFF0000"/><x14:axisColor rgb="FF000000"/></x14:dataBar>"#,
            r#"<x14:iconSet iconSet="3Triangles" custom="1"><x14:cfvo type="percent"><xm:f>0</xm:f></x14:cfvo>"#,
            r#"<x14:cfIcon iconSet="3Arrows" iconId="0"/><x14:cfIcon iconSet="NoIcons" iconId="0"/><x14:cfIcon iconSet="3Stars" iconId="2"/>"#,
            r#"<cfRule type="mystery" dxfId="1" priority="17" operator="odd"><formula>1</formula></cfRule>"#,
            r#"<x14:cfRule type="futureKind" priority="18" id="#,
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
