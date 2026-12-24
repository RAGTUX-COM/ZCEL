//! What Excel 2010 added to a sheet, which .xlsb has in records of its own
//! and .xlsx in an extension list: data bars' and icon sets' newer looks,
//! rules and validations that refer to other sheets, and sparklines.

use std::fmt::Write;

use super::formula::number;
use super::model::{Rule, Validation, attr, flag, icon_set_name, text_value};
use super::reader::Bytes;
use super::xlsb::{Converter, Range, dxf_xml, ranges_of, read_color, read_ranges, top_left};

const MAIN: &str = r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main""#;

/// What these records start with: the cells they are for and formulas.
#[derive(Default)]
struct Head {
    ranges: Vec<Range>,
    formulas: Vec<String>,
}

#[derive(Default)]
pub(super) struct Extended {
    rules: String,
    /// The cells of the rules being read, while there is an element for
    /// them that is not ended.
    begun: bool,
    validations: Vec<String>,
    sparklines: String,
    ranges: Vec<Range>,
    rule: Rule,
    id: String,
    look: String,
    /// The open data bar or icon set, up to its places, and what follows
    /// them.
    tag: String,
    places: String,
    colors: Vec<&'static str>,
    after: String,
    group: String,
}

impl Extended {
    fn head(&self, converter: &mut Converter, r: &mut Bytes) -> Option<Head> {
        let flags = r.u32()?;
        let mut head = Head::default();
        if flags & 1 != 0 {
            return None;
        }
        if flags & 2 != 0 {
            for _ in 0..r.u32()? {
                r.u32()?;
                head.ranges.extend(read_ranges(r)?);
            }
        }
        if flags & 4 != 0 {
            let at = if head.ranges.is_empty() {
                top_left(&self.ranges)
            } else {
                top_left(&head.ranges)
            };
            for _ in 0..r.u32()? {
                r.u32()?;
                let (size, more) = (r.u32()? as usize, r.u32()? as usize);
                let tokens = r.take(size)?;
                let extra = r.take(more)?;
                head.formulas.push(converter.text_of(tokens, extra, at)?);
            }
        }
        Some(head)
    }

    /// Ends the element of the rules being read, if there is one.
    fn end_rules(&mut self) {
        let ranges = std::mem::take(&mut self.ranges);
        if std::mem::take(&mut self.begun) {
            let _ = write!(
                self.rules,
                "<xm:sqref>{}</xm:sqref></x14:conditionalFormatting>",
                ranges_of(&ranges)
            );
        }
    }

    /// Reads a record; `None` when it is cut short or says what zcel does
    /// not know.
    pub(super) fn record(
        &mut self,
        converter: &mut Converter,
        kind: u16,
        mut r: Bytes,
    ) -> Option<()> {
        match kind {
            1046 => {
                self.end_rules();
                let head = self.head(converter, &mut r)?;
                self.ranges = head.ranges;
                self.rules += "<x14:conditionalFormatting>";
                self.begun = true;
            }
            1047 => self.end_rules(),
            1048 => {
                self.rule = Rule::default();
                self.look.clear();
                self.id.clear();
                let head = self.head(converter, &mut r)?;
                let (kind, template) = (r.u32()?, r.u32()?);
                r.u32()?;
                let (priority, param) = (r.u32()?, r.u32()?);
                r.take(8)?;
                let flags = r.u16()?;
                r.take(12)?;
                let text = r.wide_or_none()?;
                self.id = guid(&mut r)?;
                self.rule = Rule {
                    kind,
                    template,
                    // A bar's look beside its own rule has no place in
                    // the order.
                    priority: if priority == u32::MAX { 0 } else { priority },
                    param,
                    text,
                    formulas: head.formulas,
                    ..Rule::default()
                };
                self.rule.set_flags(flags);
            }
            507 => {
                r.u32()?;
                self.look = dxf_xml(r)?;
            }
            1049 => {
                let mut rule = std::mem::take(&mut self.rule);
                if !self.tag.is_empty() {
                    let name = self.tag[1..].split(' ').next().unwrap_or_default();
                    rule.inner = format!("{}>{}{}</{name}>", self.tag, self.places, self.after);
                }
                self.tag.clear();
                self.places.clear();
                self.after.clear();
                if self.begun {
                    self.rules += &rule.extended_xml(&self.id, &self.look)?;
                }
            }
            1051 => {
                r.u32()?;
                let (min, max, shown) = (r.u8()?, r.u8()?, r.u8()?);
                let (direction, axis, flags) = (r.u8()?, r.u8()?, r.u16()?);
                let bit = |n: u16| flags >> n & 1 != 0;
                let mut out = String::from("<x14:dataBar");
                out += &attr("minLength", min);
                out += &attr("maxLength", max);
                if shown == 0 {
                    out += &attr("showValue", 0);
                }
                out += &flag("border", bit(0));
                if !bit(1) {
                    out += &attr("gradient", 0);
                }
                match direction {
                    1 => out += &attr("direction", "leftToRight"),
                    2 => out += &attr("direction", "rightToLeft"),
                    _ => {}
                }
                out += &flag("negativeBarColorSameAsPositive", !bit(2));
                if bit(3) {
                    out += &attr("negativeBarBorderColorSameAsPositive", 0);
                }
                match axis {
                    1 => out += &attr("axisPosition", "middle"),
                    2 => out += &attr("axisPosition", "none"),
                    _ => {}
                }
                self.tag = out;
                self.colors = [
                    (bit(0), "x14:borderColor"),
                    (bit(2), "x14:negativeFillColor"),
                    (bit(0) && bit(3), "x14:negativeBorderColor"),
                    (axis != 2, "x14:axisColor"),
                ]
                .into_iter()
                .rev()
                .filter_map(|(there, name)| there.then_some(name))
                .collect();
            }
            1055 => {
                r.u32()?;
                let name = self.colors.pop()?;
                self.after += &read_color(&mut r)?.xml(name);
            }
            1052 => {
                r.u32()?;
                let set = icon_set_name(r.u32()?)?;
                let flags = r.u16()?;
                let mut out = String::from("<x14:iconSet");
                out += &attr("iconSet", set);
                if flags & 2 != 0 {
                    out += &attr("showValue", 0);
                }
                out += &flag("reverse", flags & 4 != 0);
                out += &flag("custom", flags & 1 != 0);
                self.tag = out;
            }
            1112 => {
                r.u32()?;
                let set = icon_set_name(r.u32()?).unwrap_or("NoIcons");
                let icon = r.u32()?;
                let icon = if icon == u32::MAX { 0 } else { icon };
                let _ = write!(
                    self.after,
                    r#"<x14:cfIcon iconSet="{set}" iconId="{icon}"/>"#
                );
            }
            1050 => {
                let head = self.head(converter, &mut r)?;
                let kind = r.u32()?;
                let value = r.f64()?;
                r.u32()?;
                let reached = r.u32()? != 0;
                let name = match kind {
                    1 => "num",
                    2 => "min",
                    3 => "max",
                    4 => "percent",
                    5 => "percentile",
                    8 => "autoMin",
                    9 => "autoMax",
                    _ => "formula",
                };
                self.places += &format!(r#"<x14:cfvo type="{name}""#);
                if !reached && self.tag.starts_with("<x14:iconSet") {
                    self.places += &attr("gte", 0);
                }
                if matches!(kind, 2 | 3 | 8 | 9) {
                    self.places += "/>";
                } else {
                    let text = head
                        .formulas
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| number(value));
                    let _ = write!(
                        self.places,
                        "><xm:f>{}</xm:f></x14:cfvo>",
                        text_value(&text)
                    );
                }
            }
            1053 => {
                let head = self.head(converter, &mut r)?;
                let flags = r.u32()?;
                let mut texts = [(); 4].map(|()| r.wide_or_none().flatten());
                let mut formulas = head.formulas.into_iter();
                let mut formula =
                    |bit: u32| (flags >> bit & 1 != 0).then(|| formulas.next()).flatten();
                let formulas = [formula(24), formula(25)];
                self.validations.push(
                    Validation {
                        flags,
                        ranges: ranges_of(&head.ranges),
                        error_title: texts[0].take(),
                        error: texts[1].take(),
                        prompt_title: texts[2].take(),
                        prompt: texts[3].take(),
                        formulas,
                    }
                    .extended_xml(),
                );
            }
            1041 => {
                self.group.clear();
                let head = self.head(converter, &mut r)?;
                let flags = r.u16()?;
                let bit = |n: u16| flags >> n & 1 != 0;
                let mut colors = String::new();
                for name in [
                    "x14:colorSeries",
                    "x14:colorNegative",
                    "x14:colorAxis",
                    "x14:colorMarkers",
                    "x14:colorFirst",
                    "x14:colorLast",
                    "x14:colorHigh",
                    "x14:colorLow",
                ] {
                    colors += &read_color(&mut r)?.xml(name);
                }
                let (max, min, weight) = (r.f64()?, r.f64()?, r.f64()?);
                let kind = r.u32()?;
                let mut out = String::from("<x14:sparklineGroup");
                let axis = |own: bool, group: bool| match (own, group) {
                    (true, _) => None,
                    (_, true) => Some("group"),
                    _ => Some("custom"),
                };
                let (max_axis, min_axis) = (axis(bit(11), bit(13)), axis(bit(12), bit(14)));
                if max_axis == Some("custom") {
                    out += &attr("manualMax", number(max));
                }
                if min_axis == Some("custom") {
                    out += &attr("manualMin", number(min));
                }
                if weight != 0.75 {
                    out += &attr("lineWeight", weight);
                }
                match kind {
                    1 => out += &attr("type", "column"),
                    2 => out += &attr("type", "stacked"),
                    _ => {}
                }
                out += &flag("dateAxis", bit(0));
                match flags >> 1 & 3 {
                    1 => out += &attr("displayEmptyCellsAs", "gap"),
                    2 => out += &attr("displayEmptyCellsAs", "span"),
                    _ => {}
                }
                for (n, name) in [
                    (3, "markers"),
                    (4, "high"),
                    (5, "low"),
                    (6, "first"),
                    (7, "last"),
                    (8, "negative"),
                    (9, "displayXAxis"),
                    (10, "displayHidden"),
                ] {
                    out += &flag(name, bit(n));
                }
                if let Some(axis) = min_axis {
                    out += &attr("minAxisType", axis);
                }
                if let Some(axis) = max_axis {
                    out += &attr("maxAxisType", axis);
                }
                out += &flag("rightToLeft", bit(15));
                out.push('>');
                out += &colors;
                if let Some(dates) = head.formulas.first().filter(|_| bit(0)) {
                    let _ = write!(out, "<xm:f>{}</xm:f>", text_value(dates));
                }
                self.group = out + "<x14:sparklines>";
            }
            // Those of a group left out are left out with it.
            1043 if !self.group.is_empty() => {
                let head = self.head(converter, &mut r)?;
                self.group += "<x14:sparkline>";
                if let Some(source) = head.formulas.first() {
                    let _ = write!(self.group, "<xm:f>{}</xm:f>", text_value(source));
                }
                let _ = write!(
                    self.group,
                    "<xm:sqref>{}</xm:sqref></x14:sparkline>",
                    ranges_of(&head.ranges)
                );
            }
            1042 => {
                let group = std::mem::take(&mut self.group);
                if !group.is_empty() {
                    self.sparklines += &group;
                    self.sparklines += "</x14:sparklines></x14:sparklineGroup>";
                }
            }
            _ => {}
        }
        Some(())
    }

    /// The `<ext>` elements.
    pub(super) fn xml(mut self) -> String {
        self.end_rules();
        let mut out = String::new();
        if !self.rules.is_empty() {
            let _ = write!(
                out,
                r#"<ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}" {MAIN}><x14:conditionalFormattings>{}</x14:conditionalFormattings></ext>"#,
                self.rules
            );
        }
        if !self.validations.is_empty() {
            let _ = write!(
                out,
                r#"<ext uri="{{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}}" {MAIN}><x14:dataValidations count="{}">{}</x14:dataValidations></ext>"#,
                self.validations.len(),
                self.validations.concat()
            );
        }
        if !self.sparklines.is_empty() {
            let _ = write!(
                out,
                r#"<ext uri="{{05C60535-1F16-4fd2-B633-F4F36F0B64E0}}" {MAIN}><x14:sparklineGroups>{}</x14:sparklineGroups></ext>"#,
                self.sparklines
            );
        }
        out
    }
}

/// A GUID as text, `{E89ECDE2-A7C5-4A62-A2A3-21DBDF2926E6}`.
pub(super) fn guid(r: &mut Bytes) -> Option<String> {
    let (a, b, c) = (r.u32()?, r.u16()?, r.u16()?);
    let d = r.take(8)?;
    let mut out = format!("{{{a:08X}-{b:04X}-{c:04X}-{:02X}{:02X}-", d[0], d[1]);
    for byte in &d[2..] {
        let _ = write!(out, "{byte:02X}");
    }
    Some(out + "}")
}
