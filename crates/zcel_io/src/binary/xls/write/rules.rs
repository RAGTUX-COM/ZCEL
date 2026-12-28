//! What a sheet has for ranges of its cells: conditional formats, rules
//! for input and hyperlinks.

use super::super::super::model::{comparison_name, icon_set_name};
use super::super::super::source::{is_set, links, whole};
use super::super::super::xlsb::write::styles::color;
use super::super::super::xlsb::write::tokens::Place;
use super::super::super::xlsb::{Range, top_left};
use super::super::super::xml::Node;
use super::Writer;
use super::looks::{Look, of_list};
use super::records::{MOST, Put, Records, limited};
use super::sheet::ranges;
use crate::cells::unescape_excel;

const SOME_RULES: &str = "some conditional formats";
const SOME_INPUT: &str = "some of the rules for input";
/// The most ranges Excel takes for rules of either kind.
const MOST_LOOKED: usize = 513;
const MOST_CHECKED: usize = 432;
/// The rules a record of older conditional formats may have.
const TOGETHER: usize = 3;
/// The icons Excel 2007 had, which this format's newer records say.
const ICONS: u32 = 17;

/// What the records say of a rule's kind.
struct Kind {
    template: u16,
    params: [u8; 16],
    /// Which cells it is true for, said for an Excel that does not know
    /// the kind.
    formula: Option<String>,
}

/// Whether a formula refers to cells by a sheet, which none may here.
fn names_a_sheet(formula: &str) -> bool {
    formula
        .split('"')
        .step_by(2)
        .any(|text| text.replace("#REF!", "").contains('!'))
}

fn area([r1, r2, c1, c2]: Range) -> String {
    format!(
        "${}${}:${}${}",
        zcel_core::column_name(c1),
        r1 + 1,
        zcel_core::column_name(c2),
        r2 + 1
    )
}

/// The kind of a rule, and the formula Excel says it with for those before
/// 2007.
fn kind(rule: &Node, cells: &[Range]) -> Option<Kind> {
    let (row, col) = top_left(cells);
    let first = format!("{}{}", zcel_core::column_name(col), row + 1);
    let areas: Vec<String> = cells.iter().map(|r| area(*r)).collect();
    let all = areas.join(",");
    let mut params = [0; 16];
    let mut param = |at: usize, value: u16| {
        params[at..at + 2].copy_from_slice(&value.to_le_bytes());
    };
    let mut formula = None;
    let template = match rule.get("type")? {
        "expression" => 1,
        "top10" => {
            let rank = whole::<u16>(rule, "rank").unwrap_or(10);
            let bottom = is_set(rule, "bottom", false);
            let percent = is_set(rule, "percent", false);
            param(0, u16::from(!bottom) | u16::from(percent) << 1);
            param(1, rank);
            let (name, end, sign) = if bottom {
                ("SMALL", "MIN", ">=")
            } else {
                ("LARGE", "MAX", "<=")
            };
            formula = Some(if percent {
                format!(
                    "IF(INT(COUNT({all})*{rank}%)>0,{name}({all},INT(COUNT({all})*{rank}%)),{end}({all})){sign}{first}"
                )
            } else {
                format!("{name}({all},MIN({rank},COUNT({all}))){sign}{first}")
            });
            5
        }
        "uniqueValues" | "duplicateValues" => {
            let unique = rule.get("type") == Some("uniqueValues");
            let counts: Vec<String> = areas
                .iter()
                .map(|a| format!("COUNTIF({a},{first})"))
                .collect();
            let sign = if unique { "=" } else { ">" };
            formula = Some(format!(
                "AND({}{sign}1,NOT(ISBLANK({first})))",
                counts.join("+")
            ));
            if unique { 7 } else { 27 }
        }
        "containsBlanks" => 9,
        "notContainsBlanks" => 10,
        "containsErrors" => 11,
        "notContainsErrors" => 12,
        "timePeriod" => {
            let (template, period) = match rule.get("timePeriod")? {
                "today" => (15, 0),
                "tomorrow" => (16, 6),
                "yesterday" => (17, 1),
                "last7Days" => (18, 2),
                "lastMonth" => (19, 5),
                "nextMonth" => (20, 8),
                "thisWeek" => (21, 3),
                "nextWeek" => (22, 7),
                "lastWeek" => (23, 4),
                "thisMonth" => (24, 9),
                _ => return None,
            };
            param(0, period);
            template
        }
        "aboveAverage" => {
            let above = is_set(rule, "aboveAverage", true);
            let equal = is_set(rule, "equalAverage", false);
            let deviations = whole::<u16>(rule, "stdDev").unwrap_or(0);
            param(0, deviations);
            formula = Some(if deviations > 0 {
                let (sign, minus) = if above { (">=", "") } else { ("<=", "-") };
                format!("({first}-AVERAGE({all})){sign}STDEVP({all})*({minus}{deviations})")
            } else {
                let sign = match (above, equal) {
                    (true, false) => ">",
                    (true, true) => ">=",
                    (false, false) => "<",
                    (false, true) => "<=",
                };
                let lists: Vec<String> = areas
                    .iter()
                    .map(|a| format!(r#"IF(ISERROR({a}),"",IF(ISBLANK({a}),"",{a}))"#))
                    .collect();
                format!("{first}{sign}AVERAGE({})", lists.join(","))
            });
            let template = if equal { 29 } else { 25 };
            template + u16::from(!above)
        }
        name => {
            let place = ["containsText", "notContainsText", "beginsWith", "endsWith"]
                .iter()
                .position(|n| *n == name)?;
            param(0, place as u16);
            8
        }
    };
    Some(Kind {
        template,
        params,
        formula,
    })
}

/// A rule as either kind of record has it.
struct Rule {
    /// 1 compares, 2 is a formula; the others are newer.
    kind: u8,
    sign: u8,
    template: u16,
    params: [u8; 16],
    priority: u16,
    stop: bool,
    formulas: Vec<Vec<u8>>,
    look: Option<Look>,
    /// What scales, bars and icons have after the rest.
    more: Vec<u8>,
}

impl Rule {
    fn put_formulas(&self, out: &mut Vec<u8>) {
        self.formulas.iter().for_each(|f| out.extend(f));
    }

    fn head(&self) -> Vec<u8> {
        let mut out = vec![self.kind, self.sign];
        for i in 0..2 {
            out.u16(self.formulas.get(i).map_or(0, |f| f.len() as u16));
        }
        out
    }

    /// Whether only the newer records hold it.
    fn is_newer(&self) -> bool {
        self.kind > 2 || self.look.as_ref().is_some_and(|l| l.has_number)
    }

    fn older(&self, out: &mut Records) {
        let mut data = self.head();
        match &self.look {
            Some(look) => data.extend(&look.data),
            // Nothing is said of the look.
            None => data.extend([0xFF, 0xFF, 0x3F, 0x80, 2, 0x80]),
        }
        self.put_formulas(&mut data);
        out.put(0x01B1, &data);
    }

    fn flags(&self) -> u8 {
        1 | u8::from(self.stop) << 1
    }

    /// What is newer about an older rule: the one at `place` of those with
    /// the number `id`, for cells within `bounds`.
    fn extension(&self, id: u16, place: usize, bounds: Range, out: &mut Records) {
        let mut data = Vec::new();
        data.u16(0x087B);
        data.u16(1);
        data.range(bounds);
        data.u32(0);
        data.u16(id);
        data.u16(place as u16);
        data.extend([self.sign, self.template as u8]);
        data.u16(self.priority);
        data.push(self.flags());
        match self.look.as_ref().filter(|l| l.is_newer()) {
            Some(look) => {
                let look = look.whole();
                data.push(1);
                data.u32(look.len() as u32);
                data.extend(look);
            }
            None => data.push(0),
        }
        data.push(16);
        data.extend(self.params);
        out.put(0x087B, &data);
    }

    fn newer(&self, out: &mut Records) {
        let mut data = self.head();
        match &self.look {
            Some(look) => {
                let look = look.whole();
                data.u32(look.len() as u32);
                data.extend(look);
            }
            None => data.extend([0; 6]),
        }
        self.put_formulas(&mut data);
        // It is no rule only while something else is true.
        data.u16(0);
        data.push(self.flags());
        data.u16(self.priority);
        data.u16(self.template);
        data.push(16);
        data.extend(self.params);
        data.extend(&self.more);
        out.newer(0x087A, &data);
    }
}

/// The smallest range that has all of `cells` in it.
fn bounds(cells: &[Range]) -> Range {
    cells.iter().skip(1).fold(cells[0], |a, b| {
        [
            a[0].min(b[0]),
            a[1].max(b[1]),
            a[2].min(b[2]),
            a[3].max(b[3]),
        ]
    })
}

impl Writer<'_> {
    pub(super) fn rules(&mut self, root: &Node, place: usize, out: &mut Records) {
        let newer = newer_bars(root);
        let mut used = 0;
        let mut extensions = Records::default();
        // Numbers of the records, which those that say more name.
        let mut id = 0_u16;
        for node in root.all("conditionalFormatting") {
            let all = ranges(node.get("sqref").unwrap_or_default());
            if all.is_empty() {
                self.lost.add(SOME_RULES);
                continue;
            }
            let at = top_left(&all);
            let mut rules = Vec::new();
            for rule in node.all("cfRule") {
                let bar = id_of(rule).and_then(|id| newer.iter().find(|(of, _)| *of == id));
                used += usize::from(bar.is_some());
                match self.rule(rule, bar.map(|(_, bar)| *bar), &all, place, at) {
                    Some(rule) => rules.push(rule),
                    None => self.lost.add(SOME_RULES),
                }
            }
            rules.sort_by_key(|rule| rule.priority);
            let (new, old): (Vec<Rule>, Vec<Rule>) = rules.into_iter().partition(Rule::is_newer);
            for cells in all.chunks(MOST_LOOKED) {
                let around = bounds(cells);
                let mut head = |count: usize| {
                    id = id.saturating_add(1);
                    let mut data = Vec::new();
                    data.u16(count as u16);
                    // All cells are looked at again when one changes.
                    data.u16(id << 1 | 1);
                    data.range(around);
                    data.u16(cells.len() as u16);
                    cells.iter().for_each(|r| data.range(*r));
                    (id, data)
                };
                for some in old.chunks(TOGETHER) {
                    let (id, data) = head(some.len());
                    out.put(0x01B0, &data);
                    for (i, rule) in some.iter().enumerate() {
                        rule.older(out);
                        rule.extension(id, i, around, &mut extensions);
                    }
                }
                if !new.is_empty() {
                    let mut data = Vec::new();
                    data.u16(0x0879);
                    data.u16(1);
                    data.range(around);
                    data.extend(head(new.len()).1);
                    out.put(0x0879, &data);
                    new.iter().for_each(|rule| rule.newer(out));
                }
            }
        }
        out.0.append(&mut extensions.0);
        // Rules about other sheets, and those with newer icons.
        if newer.len() > used || has_newer_rules(root) {
            self.lost.add(SOME_RULES);
        }
    }

    /// The tokens of a rule's formula; `None` where the format has none.
    fn rule_formula(&mut self, text: &str, place: Place) -> Option<Vec<u8>> {
        let text = unescape_excel(text);
        let text = text.trim().trim_start_matches('=');
        if names_a_sheet(text) {
            return None;
        }
        let found = self.formulas.compile(text, place)?;
        // Arrays have no place in these records.
        (!found.gone && !found.beyond && found.arrays.is_empty()).then_some(found.tokens)
    }

    fn rule(
        &mut self,
        node: &Node,
        bar: Option<&Node>,
        cells: &[Range],
        sheet: usize,
        at: (u32, u32),
    ) -> Option<Rule> {
        let look = of_list(node, &self.looks).map(|look| Look::new(look, &self.styles.colors));
        let mut out = Rule {
            kind: 2,
            sign: 0,
            template: 0,
            params: [0; 16],
            priority: whole::<u32>(node, "priority")
                .unwrap_or(1)
                .min(u16::MAX.into()) as u16,
            stop: is_set(node, "stopIfTrue", false),
            formulas: Vec::new(),
            look,
            more: Vec::new(),
        };
        let place = Place::Look { sheet, at };
        let mut said: Vec<String> = node
            .all("formula")
            .map(Node::text)
            .filter(|f| !f.trim().is_empty())
            .collect();
        match node.get("type")? {
            "cellIs" => {
                let name = node.get("operator").unwrap_or("equal");
                let sign = (0..8).find(|i| comparison_name(*i) == Some(name))?;
                (out.kind, out.sign) = (1, sign as u8 + 1);
                said.truncate(if sign < 2 { 2 } else { 1 });
            }
            "colorScale" => {
                (out.kind, out.template) = (3, 2);
                out.more = self.scale(node.child("colorScale")?, place)?;
            }
            "dataBar" => {
                (out.kind, out.template) = (4, 3);
                out.more = self.bar(node.child("dataBar")?, bar, place)?;
            }
            "iconSet" => {
                (out.kind, out.template) = (6, 4);
                out.more = self.icons(node.child("iconSet")?, place)?;
            }
            _ => {
                let kind = kind(node, cells)?;
                out.template = kind.template;
                out.params = kind.params;
                // The largest of several ranges take a union to say, which
                // no conditional format may have.
                if out.template == 5 && (cells.len() > 1 || out.is_newer()) {
                    out.kind = 5;
                    out.params = [0; 16];
                    out.more = sized(4, [&[0], &kind.params[..3]].concat());
                    return Some(out);
                }
                match kind.formula {
                    Some(formula) => said = vec![formula],
                    None => said.truncate(1),
                }
            }
        }
        if out.kind > 2 {
            return Some(out);
        }
        for formula in &said {
            out.formulas.push(self.rule_formula(formula, place)?);
        }
        (!out.formulas.is_empty()).then_some(out)
    }

    /// A place on a scale, a bar or among icons, and how long Excel takes
    /// it to be: it counts a number for the ends, too, which have none.
    fn mark(&mut self, node: &Node, place: Place, out: &mut Vec<u8>) -> Option<usize> {
        let value = node.get("val").unwrap_or_default();
        let kind = match node.get("type")? {
            "num" => 1,
            "min" => 2,
            "max" => 3,
            "percent" => 4,
            "percentile" => 5,
            _ => 7,
        };
        out.push(kind);
        if matches!(kind, 2 | 3) {
            out.u16(0);
            return Some(11);
        }
        if kind != 7
            && let Some(number) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
        {
            out.u16(0);
            out.f64(number);
            return Some(11);
        }
        // These name their own sheet, as nowhere else.
        let (Place::Look { sheet, at } | Place::Rule { sheet, at }) = place else {
            return None;
        };
        let tokens = self.rule_formula(value, Place::List { sheet, at })?;
        out.u16(tokens.len() as u16);
        out.extend(&tokens);
        Some(3 + tokens.len())
    }

    fn scale(&mut self, node: &Node, place: Place) -> Option<Vec<u8>> {
        let marks: Vec<&Node> = node.all("cfvo").collect();
        let colors: Vec<&Node> = node.all("color").collect();
        if !(2..=3).contains(&marks.len()) || colors.len() != marks.len() {
            return None;
        }
        let step = 1. / (marks.len() - 1) as f64;
        let count = marks.len() as u8;
        // Values past the ends have the ends' colours.
        let mut data = vec![0, count, count, 3];
        let mut size = data.len();
        for (i, mark) in marks.iter().enumerate() {
            size += self.mark(mark, place, &mut data)? + 8;
            data.f64(i as f64 * step);
        }
        for (i, node) in colors.iter().enumerate() {
            data.f64(i as f64 * step);
            data.newer_color(color(Some(node)));
            size += 24;
        }
        Some(sized(size, data))
    }

    fn bar(&mut self, node: &Node, newer: Option<&Node>, place: Place) -> Option<Vec<u8>> {
        let marks: Vec<&Node> = node.all("cfvo").collect();
        let [low, high] = marks[..] else { return None };
        let length = |name: &str, usual: u8| {
            whole::<u8>(newer.unwrap_or(node), name)
                .unwrap_or(usual)
                .min(100)
        };
        if newer.is_some_and(|bar| {
            is_set(bar, "border", false)
                || !is_set(bar, "gradient", true)
                || !is_set(bar, "negativeBarColorSameAsPositive", false)
                || bar.get("axisPosition") != Some("none")
                || bar.get("direction").is_some_and(|d| d != "context")
        }) {
            self.lost
                .add("the borders, axes and negative values of data bars");
        }
        let hidden = !is_set(node, "showValue", true);
        let mut data = vec![0, u8::from(hidden) << 1];
        data.extend([length("minLength", 10), length("maxLength", 90)]);
        data.newer_color(color(node.child("color")));
        let mut size = data.len();
        for mark in [low, high] {
            size += self.mark(mark, place, &mut data)?;
        }
        Some(sized(size, data))
    }

    fn icons(&mut self, node: &Node, place: Place) -> Option<Vec<u8>> {
        let name = node.get("iconSet").unwrap_or("3TrafficLights1");
        let set = (0..ICONS).find(|i| icon_set_name(*i) == Some(name))?;
        let marks: Vec<&Node> = node.all("cfvo").collect();
        if !(3..=5).contains(&marks.len()) {
            return None;
        }
        let hidden = !is_set(node, "showValue", true);
        let turned = is_set(node, "reverse", false);
        let mut data = vec![0, marks.len() as u8, set as u8];
        data.push(u8::from(hidden) | u8::from(turned) << 2);
        let mut size = data.len();
        for mark in marks {
            size += self.mark(mark, place, &mut data)? + 5;
            data.push(is_set(mark, "gte", true).into());
            data.u32(0);
        }
        Some(sized(size, data))
    }

    pub(super) fn validations(&mut self, root: &Node, place: usize, out: &mut Records) {
        // Those that refer to other sheets, which Excel leaves out too.
        if extension(root, "x14:dataValidations").is_some() {
            self.lost.add("rules for input that refer to other sheets");
        }
        let Some(list) = root.child("dataValidations") else {
            return;
        };
        let mut written = Records::default();
        let mut count = 0_u32;
        for node in list.all("dataValidation") {
            let cells = ranges(node.get("sqref").unwrap_or_default());
            let Some(data) = self.validation(node, &cells, place) else {
                self.lost.add(SOME_INPUT);
                continue;
            };
            for cells in cells.chunks(MOST_CHECKED) {
                let mut data = data.clone();
                data.u16(cells.len() as u16);
                cells.iter().for_each(|r| data.range(*r));
                written.put(0x01BE, &data);
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        let mut data = Vec::new();
        data.u16(is_set(list, "disablePrompts", false).into());
        data.extend([0; 8]);
        // No arrow of a list is shown.
        data.u32(u32::MAX);
        data.u32(count);
        out.put(0x01B2, &data);
        out.0.append(&mut written.0);
    }

    /// A rule for input but its cells.
    fn validation(&mut self, node: &Node, cells: &[Range], sheet: usize) -> Option<Vec<u8>> {
        if cells.is_empty() {
            return None;
        }
        let at = top_left(cells);
        let kinds = [
            "none",
            "whole",
            "decimal",
            "list",
            "date",
            "time",
            "textLength",
            "custom",
        ];
        let kind = node.get("type").unwrap_or("none");
        let list = kind == "list";
        let mut flags = kinds.iter().position(|k| *k == kind)? as u32;
        flags |= match node.get("errorStyle") {
            Some("warning") => 1,
            Some("information") => 2,
            _ => 0,
        } << 4;
        let name = node.get("operator").unwrap_or("between");
        flags |= (0..8).find(|i| comparison_name(*i) == Some(name))? << 20;
        for (bit, name) in [
            (8, "allowBlank"),
            (9, "showDropDown"),
            (18, "showInputMessage"),
            (19, "showErrorMessage"),
        ] {
            flags |= u32::from(is_set(node, name, false)) << bit;
        }
        let mut formulas = [Vec::new(), Vec::new()];
        for (out, name) in formulas.iter_mut().zip(["formula1", "formula2"]) {
            let text = node.child(name).map(Node::text).unwrap_or_default();
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let place = if list {
                Place::List { sheet, at }
            } else {
                Place::Rule { sheet, at }
            };
            *out = if list && text.starts_with('"') {
                // The items of a list written out have nothing between
                // them.
                flags |= 1 << 7;
                self.rule_formula(&text.replace(',', "\0"), place)?
            } else {
                self.rule_formula(text, place)?
            };
        }
        let mut data = Vec::new();
        data.u32(flags);
        for (name, most) in [
            ("promptTitle", 32),
            ("errorTitle", 32),
            ("prompt", 255),
            ("error", 255),
        ] {
            let units = limited(&unescape_excel(node.get(name).unwrap_or_default()), most);
            // No text is one character of nothing.
            let units = if units.is_empty() { vec![0] } else { units };
            data.u16(units.len() as u16);
            data.units(&units);
        }
        for formula in &formulas {
            data.u16(formula.len() as u16);
            data.u16(0);
            data.extend(formula);
        }
        // A record goes on in no other here.
        (data.len() + 2 + 8 * MOST_CHECKED <= MOST).then_some(data)
    }

    pub(super) fn links(&mut self, root: &Node, part: &str, out: &mut Records) {
        let Some(list) = root.child("hyperlinks") else {
            return;
        };
        let of_sheet = links(self.archive, part);
        for node in list.all("hyperlink") {
            let said = |name: &str| node.get(name).map(|t| unescape_excel(t).into_owned());
            let target = node.get("r:id").and_then(|id| of_sheet.get(id));
            let target = target.map(|link| readable(&link.target));
            let location = said("location").filter(|l| !l.is_empty());
            let cells = ranges(node.get("ref").unwrap_or_default());
            let Some(cells) = cells
                .first()
                .filter(|_| target.is_some() || location.is_some())
            else {
                self.lost.add("some hyperlinks");
                continue;
            };
            let display = said("display").filter(|d| !d.is_empty());
            let mut data = Vec::new();
            data.range(*cells);
            data.extend(link(
                target.as_deref(),
                location.as_deref(),
                display.as_deref(),
            ));
            if data.len() > MOST {
                self.lost.add("hyperlinks with very long addresses");
                continue;
            }
            out.put(0x01B8, &data);
            if let Some(tip) = said("tooltip").filter(|t| !t.is_empty()) {
                let mut data = Vec::new();
                data.u16(0x0800);
                data.range(*cells);
                let units = limited(&tip, 255);
                data.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
                data.u16(0);
                out.put(0x0800, &data);
            }
        }
    }
}

/// What a hyperlink's record and a shape's property say of it: the address,
/// the place in it, and the text that stands for it.
pub(super) fn link(target: Option<&str>, location: Option<&str>, display: Option<&str>) -> Vec<u8> {
    const LINK: [u8; 16] = [
        0xD0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0, 0xAA, 0, 0x4B, 0xA9, 0x0B,
    ];
    const URL: [u8; 16] = [
        0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0, 0xAA, 0, 0x4B, 0xA9, 0x0B,
    ];
    // How the address was taken apart, which ends it.
    const END: [u8; 24] = [
        0x79, 0x58, 0x81, 0xF4, 0x3B, 0x1D, 0x7F, 0x48, 0xAF, 0x2C, 0x82, 0x5D, 0xC4, 0x85, 0x27,
        0x63, 0, 0, 0, 0, 0xA5, 0xAB, 0, 3,
    ];
    let mut data = Vec::new();
    data.extend(LINK);
    data.u32(2);
    let absolute = target.is_some_and(has_scheme);
    data.u32(
        u32::from(target.is_some())
            | (u32::from(absolute) << 1)
            | (u32::from(display.is_some()) * 0x14)
            | (u32::from(location.is_some()) << 3),
    );
    let text = |text: &str, data: &mut Vec<u8>| {
        data.u32(text.encode_utf16().count() as u32 + 1);
        data.utf16(text);
        data.u16(0);
    };
    if let Some(display) = display {
        text(display, &mut data);
    }
    if let Some(target) = target {
        data.extend(URL);
        let size = (target.encode_utf16().count() + 1) * 2 + END.len();
        data.u32(size as u32);
        data.utf16(target);
        data.u16(0);
        data.extend(END);
    }
    if let Some(location) = location {
        text(location, &mut data);
    }
    data
}

/// After how long it is, as Excel counts.
fn sized(size: usize, data: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::new();
    out.u16(size as u16);
    out.extend(data);
    out
}

/// The address of a file with its letters as they are: Excel takes their
/// bytes for other letters here, but not `%20` and the like.
fn readable(address: &str) -> String {
    let whole = || address.to_owned();
    if has_scheme(address) && !address.starts_with("file:") {
        return whole();
    }
    let mut out = Vec::new();
    let mut rest = address.as_bytes();
    while let Some((first, more)) = rest.split_first() {
        let code = (*first == b'%')
            .then(|| std::str::from_utf8(more.get(..2)?).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            .filter(|byte| *byte > 127);
        out.push(code.unwrap_or(*first));
        rest = if code.is_some() { &more[2..] } else { more };
    }
    String::from_utf8(out).unwrap_or_else(|_| whole())
}

/// Whether an address starts with what it is one of, like `https:`.
fn has_scheme(address: &str) -> bool {
    address.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    })
}

/// One of the lists newer versions added to a sheet.
pub(super) fn extension<'a>(root: &'a Node, name: &str) -> Option<&'a Node> {
    let list = root.child("extLst").into_iter().flat_map(Node::nodes);
    list.filter_map(|e| e.child(name)).next()
}

/// The id by which a newer look of a rule names it.
fn id_of(rule: &Node) -> Option<String> {
    let list = rule.child("extLst").into_iter().flat_map(Node::nodes);
    list.filter_map(|e| e.child("x14:id"))
        .map(|id| id.text().trim().to_owned())
        .next()
}

fn newer_rules(root: &Node) -> impl Iterator<Item = &Node> {
    extension(root, "x14:conditionalFormattings")
        .into_iter()
        .flat_map(|list| list.all("x14:conditionalFormatting"))
        .flat_map(|format| format.all("x14:cfRule"))
}

/// What newer versions say of bars, by the ids of their rules.
fn newer_bars(root: &Node) -> Vec<(String, &Node)> {
    newer_rules(root)
        .filter_map(|rule| {
            let bar = rule.child("x14:dataBar")?;
            Some((rule.get("id")?.to_owned(), bar))
        })
        .collect()
}

fn has_newer_rules(root: &Node) -> bool {
    newer_rules(root).any(|rule| rule.child("x14:dataBar").is_none())
}
