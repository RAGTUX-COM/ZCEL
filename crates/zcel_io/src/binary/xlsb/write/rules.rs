//! What a sheet has for ranges of its cells: filters, conditional formats,
//! validations and sparklines.

use super::super::super::filters::{DYNAMIC, operator};
use super::super::super::model::{comparison_name, icon_set_name};
use super::super::super::source::{is_set, number, rects, whole};
use super::super::super::xml::{Child, Node};
use super::super::SORTING;
use super::super::{Range, top_left};
use super::records::{Put, Records};
use super::styles::{color, dxf};
use super::tokens::{Links, Place, Tokens};
use super::{Lost, SOME_RULES, sorts};
use crate::cells::unescape_excel;

/// The cells an element is for.
fn ranges(text: &str) -> Vec<Range> {
    rects(text)
        .into_iter()
        .map(|[r1, r2, c1, c2]| [r1.min(r2), r1.max(r2), c1.min(c2), c1.max(c2)])
        .collect()
}

/// The sorting `node`, a sheet, a filter or a table, remembers.
pub(super) fn remembered(node: &Node, out: &mut Records, lost: &mut Lost) {
    if let Some(sort) = node.child("sortState")
        && sorts::sorting(sort, out).is_none()
    {
        lost.add(SORTING);
    }
}

/// An AutoFilter, a sheet's or a table's.
pub(super) fn filter(node: &Node, out: &mut Records, lost: &mut Lost) -> Option<()> {
    let mut data = Vec::new();
    data.range(*ranges(node.get("ref")?).first()?);
    out.put(161, &data);
    for column in node.all("filterColumn") {
        let mut data = Vec::new();
        data.u32(whole(column, "colId").unwrap_or(0));
        let hidden = is_set(column, "hiddenButton", false);
        let shown = is_set(column, "showButton", true);
        data.u16(u16::from(hidden) | u16::from(!shown) << 1);
        out.put(163, &data);
        for filter in column.nodes() {
            condition(filter, out);
        }
        out.mark(164);
    }
    remembered(node, out, lost);
    out.mark(162);
    Some(())
}

/// What a column is filtered by.
fn condition(node: &Node, out: &mut Records) {
    let mut data = Vec::new();
    match node.tag.name.as_str() {
        "filters" => {
            data.u32(u32::from(is_set(node, "blank", false)));
            data.u32(0);
            out.put(165, &data);
            for item in node.nodes() {
                let mut data = Vec::new();
                if item.is("filter") {
                    data.wide(&unescape_excel(item.get("val").unwrap_or_default()));
                    out.put(167, &data);
                } else if item.is("dateGroupItem") {
                    let of = |name: &str| whole::<u16>(item, name).unwrap_or(0);
                    data.u16(of("year"));
                    data.u16(of("month"));
                    data.u32(of("day").into());
                    for name in ["hour", "minute", "second"] {
                        data.u16(of(name));
                    }
                    let grouping = item.get("dateTimeGrouping").unwrap_or("year");
                    let kinds = ["year", "month", "day", "hour", "minute", "second"];
                    let kind = kinds.iter().position(|k| *k == grouping);
                    data.u32(kind.unwrap_or(0) as u32);
                    out.put(175, &data);
                }
            }
            out.mark(166);
        }
        "customFilters" => {
            data.u32(u32::from(is_set(node, "and", false)));
            out.put(172, &data);
            for item in node.all("customFilter") {
                let name = item.get("operator").unwrap_or("equal");
                let sign = (0..7).find(|s| operator(*s) == Some(name)).unwrap_or(2);
                let value = unescape_excel(item.get("val").unwrap_or_default());
                let mut data = Vec::new();
                if value == " " {
                    data.extend([if sign == 5 { 14 } else { 12 }, sign]);
                    data.extend([0; 8]);
                } else if let Some(value) = value.parse::<f64>().ok().filter(|v| v.is_finite()) {
                    data.extend([4, sign]);
                    data.f64(value);
                } else {
                    data.extend([6, sign]);
                    // Whether the letters are compared for their order, not
                    // as a pattern: without it Excel filters by something
                    // else when it applies the filter again.
                    data.push(u8::from(!matches!(sign, 2 | 5)));
                    data.extend([0; 7]);
                    data.wide(&value);
                }
                out.put(174, &data);
            }
            out.mark(173);
        }
        "colorFilter" => {
            data.u32(whole(node, "dxfId").unwrap_or(u32::MAX));
            data.u32(u32::from(is_set(node, "cellColor", true)));
            out.put(168, &data);
        }
        "iconFilter" => {
            data.u32(icon_set(node.get("iconSet")));
            data.u32(whole(node, "iconId").unwrap_or(u32::MAX));
            out.put(169, &data);
        }
        // An icon of Excel 2010, and what older programs filter by.
        "mc:AlternateContent" => {
            let icon = node
                .child("mc:Choice")
                .and_then(|choice| choice.child("x14:iconFilter"));
            let Some(icon) = icon else { return };
            out.put(37, &[1, 0, 2, 14, 0, 0x80]);
            data.u32(icon_set(icon.get("iconSet")));
            data.u32(whole(icon, "iconId").unwrap_or(0));
            out.put(1181, &data);
            out.mark(38);
            if let Some(instead) = node.child("mc:Fallback") {
                out.put(37, &[1, 0, 12, 0, 0, 0]);
                for filter in instead.nodes() {
                    condition(filter, out);
                }
                out.mark(38);
            }
        }
        "top10" => {
            let value = number(node, "filterVal");
            data.push(
                u8::from(is_set(node, "top", true))
                    | u8::from(is_set(node, "percent", false)) << 1
                    | u8::from(value.is_some()) << 2,
            );
            data.f64(number(node, "val").unwrap_or(10.));
            data.f64(value.unwrap_or(0.));
            out.put(170, &data);
        }
        "dynamicFilter" => {
            let name = node.get("type").unwrap_or_default();
            let Some(place) = DYNAMIC.iter().position(|n| *n == name) else {
                return;
            };
            data.u32(if place < 2 { place + 1 } else { place + 6 } as u32);
            let (value, most) = (number(node, "val"), number(node, "maxVal"));
            data.push(u8::from(value.is_some()) | u8::from(most.is_some()) << 1);
            data.f64(value.unwrap_or(0.));
            data.f64(most.unwrap_or(0.));
            out.put(171, &data);
        }
        _ => {}
    }
}

/// The number of a set of icons; `NoIcons` has none.
pub(super) fn icon_set(name: Option<&str>) -> u32 {
    let name = name.unwrap_or("3TrafficLights1");
    (0..20)
        .find(|i| icon_set_name(*i) == Some(name))
        .unwrap_or(u32::MAX)
}

/// What the records of newer rules start with: their cells and formulas.
fn head(cells: Option<&[Range]>, formulas: &[Tokens]) -> Vec<u8> {
    let mut out = Vec::new();
    out.u32(u32::from(cells.is_some()) << 1 | u32::from(!formulas.is_empty()) << 2);
    if let Some(cells) = cells {
        out.u32(1);
        out.u32(2);
        out.ranges(cells);
    }
    if !formulas.is_empty() {
        out.u32(formulas.len() as u32);
        for formula in formulas {
            out.u32(2);
            out.u32(formula.tokens.len() as u32);
            out.u32(formula.arrays.len() as u32);
            out.extend(&formula.tokens);
            out.extend(&formula.arrays);
        }
    }
    out
}

/// A GUID from its text; `None` for what is none.
pub(super) fn guid(text: &str) -> Option<Vec<u8>> {
    let hex: String = text.chars().filter(char::is_ascii_hexdigit).collect();
    if hex.len() != 32 {
        return None;
    }
    let bytes: Vec<u8> = (0..16)
        .filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok())
        .collect();
    let places = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
    Some(places.iter().map(|i| bytes[*i]).collect())
}

/// A rule's kind: its number, its template and what it is set to.
struct Kind {
    kind: u32,
    template: u32,
    param: u32,
    flags: u16,
    text: Option<String>,
}

fn kind(rule: &Node) -> Option<Kind> {
    let mut flags = u16::from(is_set(rule, "stopIfTrue", false)) << 1;
    let mut text = None;
    let (kind, template, param) = match rule.get("type")? {
        "cellIs" => {
            let name = rule.get("operator").unwrap_or("equal");
            let sign = (0..8).find(|i| comparison_name(*i) == Some(name))?;
            (1, 0, sign + 1)
        }
        "expression" => (2, 1, 0),
        "colorScale" => (3, 2, 0),
        "dataBar" => (4, 3, 0),
        "iconSet" => (6, 4, 0),
        "top10" => {
            flags |= u16::from(is_set(rule, "bottom", false)) << 3
                | u16::from(is_set(rule, "percent", false)) << 4;
            (5, 5, whole(rule, "rank").unwrap_or(10))
        }
        "uniqueValues" => (2, 7, 0),
        "duplicateValues" => (2, 27, 0),
        "containsBlanks" => (2, 9, 0),
        "notContainsBlanks" => (2, 10, 0),
        "containsErrors" => (2, 11, 0),
        "notContainsErrors" => (2, 12, 0),
        "timePeriod" => {
            // The templates' order, and the periods' own numbers.
            let period = match rule.get("timePeriod")? {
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
            (2, period.0, period.1)
        }
        "aboveAverage" => {
            let above = is_set(rule, "aboveAverage", true);
            let equal = is_set(rule, "equalAverage", false);
            flags |= u16::from(above) << 2;
            let template = if equal { 29 } else { 25 } + u32::from(!above);
            (2, template, whole(rule, "stdDev").unwrap_or(0))
        }
        name => {
            let param = match name {
                "containsText" => 0,
                "notContainsText" => 1,
                "beginsWith" => 2,
                "endsWith" => 3,
                _ => return None,
            };
            text = Some(unescape_excel(rule.get("text")?).into_owned());
            (2, 8, param)
        }
    };
    Some(Kind {
        kind,
        template,
        param,
        flags,
        text,
    })
}

/// Writes rules, with what their formulas need.
pub(super) struct Rules<'a> {
    pub links: &'a mut Links,
    pub lost: &'a mut Lost,
    /// The place of the sheet.
    pub sheet: usize,
    /// The looks rules have by number.
    pub looks: &'a [Node],
}

/// Whether a formula refers to cells by their sheet.
fn names_a_sheet(formula: &str) -> bool {
    formula.split('"').step_by(2).any(|text| text.contains('!'))
}

/// What a formula is of.
#[derive(Clone, Copy)]
enum Of {
    /// A conditional format.
    Look,
    /// A rule for what cells may hold.
    Rule,
    /// The cells such a rule or a sparkline takes its values from.
    List,
}

impl Rules<'_> {
    fn formula(&mut self, text: &str, at: (u32, u32), kind: Of) -> Option<Tokens> {
        let text = unescape_excel(text);
        let text = text.trim().trim_start_matches('=');
        let sheet = self.sheet;
        let place = match kind {
            Of::Look => Place::Look { sheet, at },
            Of::Rule => Place::Rule { sheet, at },
            Of::List => Place::List { sheet, at },
        };
        self.links.compile(text, place)
    }

    /// The formulas in the elements called `name`.
    fn formulas(&mut self, node: &Node, name: &str, at: (u32, u32)) -> Option<Vec<Tokens>> {
        node.all(name)
            .filter(|f| !f.text().trim().is_empty())
            .take(3)
            .map(|f| self.formula(&f.text(), at, Of::Look))
            .collect()
    }

    /// The conditional formats the first Excel with .xlsb had. That one
    /// had no rules about other sheets, and Excel refuses a file with one
    /// in its place: those are given back as the newer kind.
    pub(super) fn conditional(&mut self, root: &Node, out: &mut Records) -> Vec<Node> {
        let mut newer = Vec::new();
        for node in root.all("conditionalFormatting") {
            let cells = ranges(node.get("sqref").unwrap_or_default());
            // One of a PivotTable may have no cells just now.
            let pivot = is_set(node, "pivot", false);
            if cells.is_empty() && !pivot {
                continue;
            }
            let at = top_left(&cells);
            let mut written = Records::default();
            let mut count = 0;
            for rule in node.all("cfRule") {
                if rule.all("formula").any(|f| names_a_sheet(&f.text())) {
                    newer.push(self.as_newer(node, rule, newer.len()));
                    continue;
                }
                match self.rule(rule, at) {
                    Some(rule) => {
                        written.0.extend(rule.0);
                        count += 1;
                    }
                    None => self.lost.add(SOME_RULES),
                }
            }
            if count == 0 {
                continue;
            }
            let mut data = Vec::new();
            data.u32(count);
            data.u32(u32::from(pivot));
            if cells.is_empty() {
                data.u32(u32::MAX);
            } else {
                data.ranges(&cells);
            }
            out.put(461, &data);
            out.0.extend(written.0);
            out.mark(462);
        }
        newer
    }

    /// The rule `rule` of `format` as one of those Excel 2010 added, which
    /// have their look with them.
    fn as_newer(&self, format: &Node, rule: &Node, count: usize) -> Node {
        let mut out = rule.clone();
        out.tag.name = "x14:cfRule".to_owned();
        out.tag.attrs.retain(|(name, _)| name != "dxfId");
        let id = format!("{{5A43454C-0000-4000-{:04X}-{count:012X}}}", self.sheet);
        out.tag.attrs.push(("id".to_owned(), id));
        for child in &mut out.children {
            if let Child::Node(node) = child
                && node.is("formula")
            {
                node.tag.name = "xm:f".to_owned();
            }
        }
        let look = whole::<usize>(rule, "dxfId").and_then(|id| self.looks.get(id));
        if let Some(mut look) = look.cloned() {
            look.tag.name = "x14:dxf".to_owned();
            out.children.push(Child::Node(look));
        }
        let mut cells = Node::default();
        cells.tag.name = "xm:sqref".to_owned();
        let places = format.get("sqref").unwrap_or_default();
        cells.children.push(Child::Text(places.to_owned()));
        let mut whole = Node::default();
        whole.tag.name = "x14:conditionalFormatting".to_owned();
        whole.children = vec![Child::Node(out), Child::Node(cells)];
        whole
    }

    fn rule(&mut self, rule: &Node, at: (u32, u32)) -> Option<Records> {
        let kind = kind(rule)?;
        let formulas = self.formulas(rule, "formula", at)?;
        let mut data = Vec::new();
        data.u32(kind.kind);
        data.u32(kind.template);
        data.u32(whole(rule, "dxfId").unwrap_or(u32::MAX));
        data.i32(whole(rule, "priority").unwrap_or(1));
        data.u32(kind.param);
        data.extend([0; 8]);
        data.u16(kind.flags);
        sizes(&formulas, &mut data);
        data.wide_or_none(kind.text.as_deref());
        for formula in &formulas {
            formula.put(&mut data);
        }
        let mut out = Records::default();
        out.put(463, &data);
        if let Some(scale) = rule.child("colorScale") {
            out.mark(469);
            self.places(scale, at, &mut out)?;
            out.mark(470);
        } else if let Some(bar) = rule.child("dataBar") {
            let of = |name: &str, usual| whole::<u8>(bar, name).unwrap_or(usual);
            let shown = u8::from(is_set(bar, "showValue", true));
            out.put(467, &[of("minLength", 10), of("maxLength", 90), shown]);
            self.places(bar, at, &mut out)?;
            out.mark(468);
        } else if let Some(icons) = rule.child("iconSet") {
            let mut data = Vec::new();
            data.u32(icon_set(icons.get("iconSet")));
            data.u16(icon_flags(icons, "cfvo"));
            out.put(465, &data);
            self.places(icons, at, &mut out)?;
            out.mark(466);
        }
        // The id by which a newer look of the rule names it.
        let id = rule
            .child("extLst")
            .into_iter()
            .flat_map(Node::nodes)
            .find_map(|e| e.child("x14:id"))
            .and_then(|id| guid(&id.text()));
        if let Some(id) = id {
            out.newer(|out| out.put(1146, &[vec![0; 4], id].concat()));
        }
        out.mark(464);
        Some(out)
    }

    /// The places of a scale, bars or icons, and their colours.
    fn places(&mut self, node: &Node, at: (u32, u32), out: &mut Records) -> Option<()> {
        for place in node.all("cfvo") {
            let value = place.get("val").unwrap_or_default();
            let (kind, number, formula) = self.place(place, value, at)?;
            let mut data = Vec::new();
            data.u32(kind);
            data.f64(number);
            data.u32(u32::from(node.is("iconSet")));
            data.u32(u32::from(node.is("iconSet") && is_set(place, "gte", true)));
            data.u32(formula.as_ref().map_or(0, |f| f.tokens.len() as u32));
            if let Some(formula) = formula {
                formula.put(&mut data);
            }
            out.put(471, &data);
        }
        for node in node.all("color") {
            let mut data = Vec::new();
            data.color(color(Some(node)));
            out.put(564, &data);
        }
        Some(())
    }

    /// The kind of a place, and its number or its formula.
    fn place(
        &mut self,
        node: &Node,
        value: &str,
        at: (u32, u32),
    ) -> Option<(u32, f64, Option<Tokens>)> {
        let kind = match node.get("type")? {
            "num" => 1,
            "min" => return Some((2, 0., None)),
            "max" => return Some((3, 0., None)),
            "percent" => 4,
            "percentile" => 5,
            "autoMin" => return Some((8, 0., None)),
            "autoMax" => return Some((9, 0., None)),
            _ => 7,
        };
        if kind != 7
            && let Some(number) = value.trim().parse::<f64>().ok().filter(|n| n.is_finite())
        {
            return Some((kind, number, None));
        }
        Some((kind, 0., Some(self.formula(value, at, Of::Look)?)))
    }

    /// The formats Excel 2010 added.
    pub(super) fn newer_conditional(&mut self, list: &[&Node], out: &mut Records) {
        let mut written = Records::default();
        for node in list {
            let cells = node.child("xm:sqref").map(Node::text).unwrap_or_default();
            let cells = ranges(&cells);
            if cells.is_empty() {
                continue;
            }
            let at = top_left(&cells);
            let mut rules = Records::default();
            let mut count = 0;
            for rule in node.all("x14:cfRule") {
                match self.newer_rule(rule, at) {
                    Some(rule) => {
                        rules.0.extend(rule.0);
                        count += 1;
                    }
                    None => self.lost.add(SOME_RULES),
                }
            }
            if count == 0 {
                continue;
            }
            let mut data = head(Some(&cells), &[]);
            data.u32(count);
            data.u32(u32::from(is_set(node, "pivot", false)));
            written.put(1046, &data);
            written.0.extend(rules.0);
            written.mark(1047);
        }
        if !written.0.is_empty() {
            out.newer(|out| {
                out.mark(1135);
                out.0.extend(written.0);
                out.mark(1136);
            });
        }
    }

    fn newer_rule(&mut self, rule: &Node, at: (u32, u32)) -> Option<Records> {
        let kind = kind(rule)?;
        let formulas = self.formulas(rule, "xm:f", at)?;
        let look = rule.child("x14:dxf");
        let bar = rule.child("x14:dataBar");
        let icons = rule.child("x14:iconSet");
        if kind.kind == 3 {
            return None;
        }
        let mut data = head(None, &formulas);
        data.u32(kind.kind);
        data.u32(if bar.is_some() { 0 } else { kind.template });
        let own = look.is_some() || bar.is_some();
        data.u32(if own { 0 } else { u32::MAX });
        data.i32(whole(rule, "priority").unwrap_or(-1));
        data.u32(kind.param);
        data.extend([0; 8]);
        data.u16(kind.flags);
        sizes(&formulas, &mut data);
        data.wide(kind.text.as_deref().unwrap_or_default());
        data.extend(rule.get("id").and_then(guid).unwrap_or_else(|| vec![0; 16]));
        data.u32(1);
        let mut out = Records::default();
        out.put(1048, &data);
        if let Some(look) = look {
            let mut count = vec![0; 4];
            count.u32(1);
            out.put(505, &count);
            out.put(507, &[vec![0; 4], dxf(look)].concat());
            out.mark(506);
        }
        if let Some(bar) = bar {
            self.newer_bar(bar, at, &mut out)?;
        }
        if let Some(icons) = icons {
            let mut data = vec![0; 4];
            data.u32(icon_set(icons.get("iconSet")));
            let custom = is_set(icons, "custom", false);
            data.u16(icon_flags(icons, "x14:cfvo") | u16::from(custom));
            out.put(1052, &data);
            self.newer_places(icons, at, &mut out)?;
            for icon in icons.all("x14:cfIcon") {
                let mut data = vec![0; 4];
                let set = icon_set(icon.get("iconSet"));
                data.u32(set);
                let id = whole(icon, "iconId").unwrap_or(0);
                data.u32(if set == u32::MAX { u32::MAX } else { id });
                out.put(1112, &data);
            }
            out.mark(1155);
        }
        out.mark(1049);
        Some(out)
    }

    fn newer_bar(&mut self, bar: &Node, at: (u32, u32), out: &mut Records) -> Option<()> {
        let of = |name: &str, usual| whole::<u8>(bar, name).unwrap_or(usual);
        let border = is_set(bar, "border", false);
        let fill = !is_set(bar, "negativeBarColorSameAsPositive", false);
        let edge = !is_set(bar, "negativeBarBorderColorSameAsPositive", true);
        let direction = match bar.get("direction") {
            Some("leftToRight") => 1,
            Some("rightToLeft") => 2,
            _ => 0,
        };
        let axis = match bar.get("axisPosition") {
            Some("middle") => 1,
            Some("none") => 2,
            _ => 0,
        };
        let mut data = vec![0; 4];
        data.extend([of("minLength", 10), of("maxLength", 90)]);
        data.push(u8::from(is_set(bar, "showValue", true)));
        data.extend([direction, axis]);
        data.u16(
            u16::from(border)
                | u16::from(is_set(bar, "gradient", true)) << 1
                | u16::from(fill) << 2
                | u16::from(edge) << 3,
        );
        out.put(1051, &data);
        self.newer_places(bar, at, out)?;
        for (there, name) in [
            (border, "x14:borderColor"),
            (fill, "x14:negativeFillColor"),
            (border && edge, "x14:negativeBorderColor"),
            (axis != 2, "x14:axisColor"),
        ] {
            if there {
                let mut data = vec![0; 4];
                data.color(color(bar.child(name)));
                out.put(1055, &data);
            }
        }
        out.mark(1156);
        Some(())
    }

    fn newer_places(&mut self, node: &Node, at: (u32, u32), out: &mut Records) -> Option<()> {
        let icons = node.is("x14:iconSet");
        for place in node.all("x14:cfvo") {
            let value = place.child("xm:f").map(Node::text).unwrap_or_default();
            let (kind, number, formula) = self.place(place, &value, at)?;
            let size = formula.as_ref().map_or(0, |f| f.tokens.len() as u32);
            let mut data = head(None, formula.as_slice());
            data.u32(kind);
            data.f64(number);
            data.u32(u32::from(icons));
            data.u32(u32::from(icons && is_set(place, "gte", true)));
            data.u32(size);
            out.put(1050, &data);
        }
        Some(())
    }

    /// The validations of the sheet's own list.
    pub(super) fn validations(&mut self, list: &Node, out: &mut Records) {
        let mut written = Records::default();
        let mut count: u32 = 0;
        for node in list.all("dataValidation") {
            let cells = ranges(node.get("sqref").unwrap_or_default());
            let formulas = ["formula1", "formula2"].map(|name| node.child(name).map(Node::text));
            let Some((flags, formulas)) = self.validation(node, formulas, &cells) else {
                self.lost.add("some of the rules for input");
                continue;
            };
            let mut data = Vec::new();
            data.u32(flags);
            data.ranges(&cells);
            messages(node, &mut data);
            for formula in formulas {
                formula.unwrap_or_default().put(&mut data);
            }
            written.put(64, &data);
            count += 1;
        }
        if count > 0 {
            let quiet = is_set(list, "disablePrompts", false);
            let mut data = Vec::new();
            data.u16(u16::from(quiet));
            data.extend([0; 12]);
            data.u32(count);
            out.put(573, &data);
            out.0.extend(written.0);
            out.mark(574);
        }
    }

    /// Those that refer to other sheets.
    pub(super) fn newer_validations(&mut self, list: &Node, out: &mut Records) {
        let mut written = Records::default();
        let mut count: u32 = 0;
        for node in list.all("x14:dataValidation") {
            let cells = node.child("xm:sqref").map(Node::text).unwrap_or_default();
            let cells = ranges(&cells);
            let formulas = ["x14:formula1", "x14:formula2"]
                .map(|name| node.child(name).and_then(|f| f.child("xm:f")));
            let formulas = formulas.map(|f| f.map(Node::text));
            let Some((mut flags, formulas)) = self.validation(node, formulas, &cells) else {
                self.lost.add("some of the rules for input");
                continue;
            };
            for (bit, formula) in [24, 25].into_iter().zip(&formulas) {
                flags |= u32::from(formula.is_some()) << bit;
            }
            let formulas: Vec<Tokens> = formulas.into_iter().flatten().collect();
            let mut data = head(Some(&cells), &formulas);
            data.u32(flags);
            messages(node, &mut data);
            written.put(1053, &data);
            count += 1;
        }
        if count > 0 {
            let quiet = is_set(list, "disablePrompts", false);
            let mut data = vec![0; 4];
            data.u16(u16::from(quiet));
            data.extend([0; 12]);
            data.u32(count);
            out.newer(|out| {
                out.put(1054, &data);
                out.0.extend(written.0);
                out.mark(1154);
            });
        }
    }

    /// A validation's bits and formulas.
    fn validation(
        &mut self,
        node: &Node,
        formulas: [Option<String>; 2],
        cells: &[Range],
    ) -> Option<(u32, [Option<Tokens>; 2])> {
        if cells.is_empty() {
            return None;
        }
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
        let at = top_left(cells);
        let mut out = [None, None];
        for (out, text) in out.iter_mut().zip(formulas) {
            let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
                continue;
            };
            // A list written out, not cells that hold it.
            flags |= u32::from(list && text.trim().starts_with('"')) << 7;
            *out = Some(self.formula(&text, at, if list { Of::List } else { Of::Rule })?);
        }
        Some((flags, out))
    }

    pub(super) fn sparklines(&mut self, list: &Node, out: &mut Records) {
        let mut written = Records::default();
        for group in list.all("x14:sparklineGroup") {
            match self.sparkline_group(group) {
                Some(group) => written.0.extend(group.0),
                None => self.lost.add("some sparklines"),
            }
        }
        if !written.0.is_empty() {
            out.newer(|out| {
                out.mark(1058);
                out.0.extend(written.0);
                out.mark(1059);
            });
        }
    }

    fn sparkline_group(&mut self, group: &Node) -> Option<Records> {
        let mut lines = Records::default();
        for line in group
            .child("x14:sparklines")
            .into_iter()
            .flat_map(|l| l.all("x14:sparkline"))
        {
            let cells = ranges(&line.child("xm:sqref")?.text());
            let at = top_left(&cells);
            let mut formulas = Vec::new();
            if let Some(source) = line.child("xm:f") {
                formulas.push(self.formula(&source.text(), at, Of::List)?);
            }
            lines.put(1043, &head(Some(&cells), &formulas));
        }
        let mut dates = Vec::new();
        let dated = is_set(group, "dateAxis", false);
        if let Some(source) = group.child("xm:f").filter(|_| dated) {
            dates.push(self.formula(&source.text(), (0, 0), Of::List)?);
        }
        let axis = |name: &str| group.get(name).unwrap_or("individual");
        let (most, least) = (axis("maxAxisType"), axis("minAxisType"));
        let empty = match group.get("displayEmptyCellsAs") {
            Some("gap") => 1,
            Some("span") => 2,
            _ => 0,
        };
        let mut flags = u16::from(!dates.is_empty()) | empty << 1;
        for (bit, name) in [
            (3, "markers"),
            (4, "high"),
            (5, "low"),
            (6, "first"),
            (7, "last"),
            (8, "negative"),
            (9, "displayXAxis"),
            (10, "displayHidden"),
            (15, "rightToLeft"),
        ] {
            flags |= u16::from(is_set(group, name, false)) << bit;
        }
        flags |= u16::from(most == "individual") << 11
            | u16::from(least == "individual") << 12
            | u16::from(most == "group") << 13
            | u16::from(least == "group") << 14;
        let mut data = head(None, &dates);
        data.u16(flags);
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
            data.color(color(group.child(name)));
        }
        data.f64(number(group, "manualMax").unwrap_or(0.));
        data.f64(number(group, "manualMin").unwrap_or(0.));
        data.f64(number(group, "lineWeight").unwrap_or(0.75));
        data.u32(match group.get("type") {
            Some("column") => 1,
            Some("stacked") => 2,
            _ => 0,
        });
        let mut out = Records::default();
        out.put(1041, &data);
        out.mark(1056);
        out.0.extend(lines.0);
        out.mark(1057);
        out.mark(1042);
        Some(out)
    }
}

/// How long the formulas of a rule are; there are three at most.
fn sizes(formulas: &[Tokens], out: &mut Vec<u8>) {
    for i in 0..3 {
        out.u32(formulas.get(i).map_or(0, |f| f.tokens.len() as u32));
    }
}

/// A set of icons' bits but the first: whether the values are hidden, the
/// icons are turned round, and which places a value may just reach.
fn icon_flags(node: &Node, place: &str) -> u16 {
    let mut out = u16::from(!is_set(node, "showValue", true)) << 1
        | u16::from(is_set(node, "reverse", false)) << 2;
    for (i, place) in node.all(place).enumerate().take(4) {
        out |= u16::from(is_set(place, "gte", true)) << (3 + i);
    }
    out
}

/// A validation's texts, those that are there.
fn messages(node: &Node, out: &mut Vec<u8>) {
    for name in ["errorTitle", "error", "promptTitle", "prompt"] {
        let text = node.get(name).filter(|t| !t.is_empty());
        out.wide_or_none(text.map(unescape_excel).as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::slicers::parsed;
    use super::*;

    /// A text a filter compares cells with for their order is marked as
    /// Excel marks it, and one that is a pattern is not.
    #[test]
    fn texts_a_filter_compares_are_marked() {
        for (operator, start) in [
            ("greaterThan", [6, 4, 1]),
            ("greaterThanOrEqual", [6, 6, 1]),
            ("lessThan", [6, 1, 1]),
            ("lessThanOrEqual", [6, 3, 1]),
            ("equal", [6, 2, 0]),
            ("notEqual", [6, 5, 0]),
        ] {
            let filters = format!(
                r#"<customFilters><customFilter operator="{operator}" val="Figs"/></customFilters>"#
            );
            let filters = parsed(&filters).unwrap();
            let mut out = Records::default();
            condition(&filters, &mut out);
            // After the records of both elements' heads.
            let at = out.0.windows(3).position(|w| w == start);
            assert!(at.is_some(), "{operator}: {:?}", out.0);
            assert_eq!(out.0[at.unwrap() + 3..][..7], [0; 7], "{operator}");
        }
    }
}
