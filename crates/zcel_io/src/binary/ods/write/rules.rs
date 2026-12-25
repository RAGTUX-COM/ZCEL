//! What a sheet asks of its cells, as OpenDocument says it: conditional
//! formats as conditions of the cells' styles, which is what Excel reads,
//! and again in LibreOffice's elements, which have scales, bars and icons
//! too; data validation; and filters and tables as ranges of a database.

use std::collections::HashMap;
use std::fmt::Write;

use super::super::super::model::{attr, range_text};
use super::super::super::source::{Lost, is_set, rects};
use super::super::super::xml::Node;
use super::super::rules::Rect;
use super::formula::sheet as sheet_address;
use super::looks::Styles;
use super::{Formulas, paragraphs};

/// A range with its sheet at both ends, as addresses outside formulas are.
pub(super) fn address(sheet: &str, [r1, r2, c1, c2]: Rect) -> String {
    let sheet = sheet_address(sheet);
    let cell = |row, col| range_text(row, row, col, col);
    let from = format!("{sheet}.{}", cell(r1, c1));
    if (r1, c1) == (r2, c2) {
        from
    } else {
        format!("{from}:{sheet}.{}", cell(r2, c2))
    }
}

/// The cell formulas about `rects` count from.
fn corner(rects: &[Rect]) -> (u32, u32) {
    (
        rects.iter().map(|r| r[0]).min().unwrap_or(0),
        rects.iter().map(|r| r[2]).min().unwrap_or(0),
    )
}

/// Conditions as they apply to cells.
#[derive(Default)]
pub(super) struct Conditional {
    /// The cells of each rule that a style can say, and the rule's place
    /// in `maps`.
    pub places: Vec<(Rect, usize)>,
    /// The `<style:map>` of each rule, the first to count first.
    pub maps: Vec<String>,
    /// LibreOffice's list of all rules.
    pub listed: String,
}

/// A rule and where it is.
struct Placed<'a> {
    node: &'a Node,
    rects: Vec<Rect>,
    priority: i64,
}

/// What the parts of a rule are called without the prefix of the newer
/// kind.
pub(super) fn part<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    node.nodes().find(|n| local(n) == name)
}

pub(super) fn local(node: &Node) -> &str {
    let name = node.tag.name.as_str();
    name.rsplit_once(':').map_or(name, |(_, own)| own)
}

pub(super) fn conditional(
    sheet: &Node,
    name: &str,
    styles: &mut Styles,
    formulas: &Formulas<'_>,
    lost: &mut Lost,
) -> Conditional {
    let mut newer: HashMap<String, &Node> = HashMap::new();
    let mut placed: Vec<Placed<'_>> = Vec::new();
    for format in sheet.all("conditionalFormatting") {
        for node in format.all("cfRule") {
            placed.push(Placed {
                node,
                rects: rects(format.get("sqref").unwrap_or_default()),
                priority: priority(node),
            });
        }
    }
    for format in extended(sheet, "conditionalFormattings") {
        let sqref = part(format, "sqref").map(Node::text).unwrap_or_default();
        for node in format.nodes().filter(|n| local(n) == "cfRule") {
            // One without a priority only says more about an older one.
            if node.get("priority").is_none() {
                if let Some(id) = node.get("id") {
                    newer.insert(id.to_owned(), node);
                }
                continue;
            }
            placed.push(Placed {
                node,
                rects: rects(&sqref),
                priority: priority(node),
            });
        }
    }
    placed.sort_by_key(|r| r.priority);

    let mut out = Conditional::default();
    for rule in placed.iter().filter(|r| !r.rects.is_empty()) {
        let (row, col) = corner(&rule.rects);
        let context = Asked {
            node: rule.node,
            rects: &rule.rects,
            cell: format!("[.{}]", range_text(row, row, col, col)),
            formulas: rule
                .node
                .nodes()
                .filter(|n| matches!(local(n), "formula" | "f"))
                .map(|n| formulas.expression(&n.text(), name, (row, col)))
                .collect::<Option<Vec<_>>>(),
        };
        let base = address(name, [row, row, col, col]);
        let more = rule
            .node
            .child("extLst")
            .and_then(|l| l.nodes().find_map(|e| part(e, "id")))
            .and_then(|id| newer.get(&id.text()).copied());
        let point = |node: &Node| {
            let value = node
                .get("val")
                .map(str::to_owned)
                .or_else(|| part(node, "f").map(Node::text))
                .unwrap_or_default();
            formulas.expression(&value, name, (row, col))
        };
        let (listed, asked) = match rule.node.get("type").unwrap_or_default() {
            "colorScale" => (scale(rule.node, styles, &point), None),
            "dataBar" => (bars(rule.node, more, styles, &point), None),
            "iconSet" => (icons(rule.node, &point), None),
            _ => {
                let look = match (rule.node.get("dxfId"), part(rule.node, "dxf")) {
                    (Some(id), _) => styles.applied(id.parse().unwrap_or(usize::MAX)),
                    (None, Some(dxf)) => styles.applied_look(dxf),
                    (None, None) => styles.applied(usize::MAX),
                };
                let condition = context.condition();
                let listed = condition.as_ref().map(|asked| {
                    context.listed(&look, &base).unwrap_or_else(|| {
                        let text = asked
                            .strip_prefix("cell-content()")
                            .map(str::to_owned)
                            .unwrap_or_else(|| {
                                asked
                                    .replacen("is-true-formula(", "formula-is(", 1)
                                    .replacen("cell-content-is-", "", 1)
                            });
                        listed_condition(&look, &text, &base)
                    })
                });
                (listed, condition.map(|c| (c, look)))
            }
        };
        let Some(listed) = listed else {
            lost.add("some conditional formats");
            continue;
        };
        let ranges: Vec<String> = rule.rects.iter().map(|r| address(name, *r)).collect();
        let _ = write!(
            out.listed,
            "<calcext:conditional-format{}>{listed}</calcext:conditional-format>",
            attr("calcext:target-range-address", ranges.join(" "))
        );
        let Some((condition, look)) = asked else {
            lost.add("color scales, data bars and icon sets, which only LibreOffice and zcel find in the file");
            continue;
        };
        let place = out.maps.len();
        out.maps.push(format!(
            "<style:map{}{}{}/>",
            attr("style:condition", format!("of:{condition}")),
            attr("style:apply-style-name", look),
            attr("style:base-cell-address", &base)
        ));
        out.places.extend(rule.rects.iter().map(|r| (*r, place)));
    }
    if !out.listed.is_empty() {
        out.listed = format!(
            "<calcext:conditional-formats>{}</calcext:conditional-formats>",
            out.listed
        );
    }
    out
}

fn priority(node: &Node) -> i64 {
    node.get("priority")
        .and_then(|p| p.parse().ok())
        .unwrap_or(i64::MAX)
}

/// What stands in a sheet's extensions under `list`.
fn extended<'a>(sheet: &'a Node, list: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
    sheet
        .child("extLst")
        .into_iter()
        .flat_map(Node::nodes)
        .flat_map(Node::nodes)
        .filter(move |n| local(n) == list)
        .flat_map(Node::nodes)
}

fn listed_condition(look: &str, text: &str, base: &str) -> String {
    format!(
        "<calcext:condition{}{}{}/>",
        attr("calcext:apply-style-name", look),
        attr("calcext:value", text),
        attr("calcext:base-cell-address", base)
    )
}

/// A rule that gives cells another look where something holds.
struct Asked<'a> {
    node: &'a Node,
    rects: &'a [Rect],
    /// The first cell, as a formula has it.
    cell: String,
    formulas: Option<Vec<String>>,
}

impl Asked<'_> {
    /// All the cells, as `each` puts them into a formula.
    fn all(&self, between: &str, each: impl Fn(&str) -> String) -> String {
        let list: Vec<String> = self
            .rects
            .iter()
            .map(|[r1, r2, c1, c2]| {
                let cell =
                    |row: &u32, col: &u32| format!("${}${}", zcel_core::column_name(*col), row + 1);
                each(&format!("[.{}:.{}]", cell(r1, c1), cell(r2, c2)))
            })
            .collect();
        list.join(between)
    }

    fn rank(&self) -> u32 {
        self.node
            .get("rank")
            .and_then(|r| r.parse().ok())
            .unwrap_or(10)
    }

    /// The condition in the words Excel writes.
    fn condition(&self) -> Option<String> {
        let formulas = self.formulas.as_ref()?;
        let cell = &self.cell;
        let all = || self.all("~", str::to_owned);
        let formula = match self.node.get("type")? {
            "cellIs" => {
                return comparison(
                    self.node.get("operator").unwrap_or("equal"),
                    "cell-content",
                    formulas,
                );
            }
            "top10" => {
                let bottom = is_set(self.node, "bottom", false);
                let all = all();
                let count = if is_set(self.node, "percent", false) {
                    format!("MAX(1;INT(COUNT({all})*{}/100))", self.rank())
                } else {
                    format!("MIN({};COUNT({all}))", self.rank())
                };
                if bottom {
                    format!("AND(ISNUMBER({cell});SMALL(({all});{count})>={cell})")
                } else {
                    format!("AND(ISNUMBER({cell});LARGE(({all});{count})<={cell})")
                }
            }
            kind @ ("duplicateValues" | "uniqueValues") => {
                let times = self.all("+", |r| format!("COUNTIF({r};{cell})"));
                let sign = if kind == "duplicateValues" {
                    ">1"
                } else {
                    "=1"
                };
                format!("AND({times}{sign};NOT(ISBLANK({cell})))")
            }
            "aboveAverage" => {
                let above = is_set(self.node, "aboveAverage", true);
                let all = all();
                let away = match self.node.get("stdDev").and_then(|n| n.parse::<u32>().ok()) {
                    Some(n) if n > 0 => {
                        format!("{}{n}*STDEVP({all})", if above { '+' } else { '-' })
                    }
                    _ => String::new(),
                };
                let sign = if above { '>' } else { '<' };
                let equal = if is_set(self.node, "equalAverage", false) {
                    "="
                } else {
                    ""
                };
                format!("AND(ISNUMBER({cell});{cell}{sign}{equal}AVERAGE({all}){away})")
            }
            _ => formulas.first()?.clone(),
        };
        Some(format!("is-true-formula({formula})"))
    }

    /// The rule in LibreOffice's words, when it has its own for it.
    fn listed(&self, look: &str, base: &str) -> Option<String> {
        let text = match self.node.get("type")? {
            "top10" => {
                let side = if is_set(self.node, "bottom", false) {
                    "bottom"
                } else {
                    "top"
                };
                let of = if is_set(self.node, "percent", false) {
                    "percent"
                } else {
                    "elements"
                };
                format!("{side}-{of}({})", self.rank())
            }
            "duplicateValues" => "duplicate".into(),
            "uniqueValues" => "unique".into(),
            "aboveAverage" if self.node.get("stdDev").is_none_or(|n| n == "0") => {
                let above = is_set(self.node, "aboveAverage", true);
                let side = if above { "above" } else { "below" };
                let equal = is_set(self.node, "equalAverage", false);
                format!("{side}-{}average", if equal { "equal-" } else { "" })
            }
            "containsErrors" => "is-error".into(),
            "notContainsErrors" => "is-no-error".into(),
            kind @ ("containsText" | "notContainsText" | "beginsWith" | "endsWith") => {
                let words = self.node.get("text").filter(|t| !t.is_empty())?;
                let name = match kind {
                    "containsText" => "contains-text",
                    "notContainsText" => "not-contains-text",
                    "beginsWith" => "begins-with",
                    _ => "ends-with",
                };
                format!("{name}(\"{}\")", words.replace('"', "\"\""))
            }
            "timePeriod" => {
                let period = match self.node.get("timePeriod")? {
                    "last7Days" => "last-7-days",
                    "lastMonth" => "last-month",
                    "nextMonth" => "next-month",
                    "thisWeek" => "this-week",
                    "nextWeek" => "next-week",
                    "lastWeek" => "last-week",
                    "thisMonth" => "this-month",
                    day => day,
                };
                return Some(format!(
                    "<calcext:date-is{}{}/>",
                    attr("calcext:style", look),
                    attr("calcext:date", period)
                ));
            }
            _ => return None,
        };
        Some(listed_condition(look, &text, base))
    }
}

/// `what()>1`, or `what-is-between(1,2)`.
fn comparison(operator: &str, what: &str, formulas: &[String]) -> Option<String> {
    let first = formulas.first()?;
    let sign = match operator {
        "between" | "notBetween" => {
            let not = if operator == "between" { "" } else { "not-" };
            return Some(format!(
                "{what}-is-{not}between({first},{})",
                formulas.get(1)?
            ));
        }
        "notEqual" => "!=",
        "greaterThan" => ">",
        "lessThan" => "<",
        "greaterThanOrEqual" => ">=",
        "lessThanOrEqual" => "<=",
        _ => "=",
    };
    Some(format!("{what}(){sign}{first}"))
}

type Point<'a> = &'a dyn Fn(&Node) -> Option<String>;

/// The kind and value of a point of a scale, bar or set of icons.
fn point(node: &Node, value: Point<'_>) -> Option<String> {
    let kind = match node.get("type")? {
        "min" => "minimum",
        "max" => "maximum",
        "autoMin" => "auto-minimum",
        "autoMax" => "auto-maximum",
        "num" => "number",
        kind => kind,
    };
    let mut value = value(node)?;
    let mut kind = kind;
    if kind.ends_with("imum") {
        value = "0".into();
    } else if value.trim().parse::<f64>().is_err() {
        // A number out of a cell.
        kind = "formula";
    }
    Some(attr("calcext:value", value) + &attr("calcext:type", kind))
}

fn scale(rule: &Node, styles: &Styles, value: Point<'_>) -> Option<String> {
    let scale = part(rule, "colorScale")?;
    let points = scale.nodes().filter(|n| local(n) == "cfvo");
    let colors = scale.nodes().filter(|n| local(n) == "color");
    let mut out = String::from("<calcext:color-scale>");
    for (at, color) in points.zip(colors) {
        let _ = write!(
            out,
            "<calcext:color-scale-entry{}{}/>",
            point(at, value)?,
            attr("calcext:color", styles.tab_color(Some(color))?)
        );
    }
    Some(out + "</calcext:color-scale>")
}

fn bars(rule: &Node, more: Option<&Node>, styles: &Styles, value: Point<'_>) -> Option<String> {
    let bar = part(rule, "dataBar")?;
    let more = more.and_then(|m| part(m, "dataBar"));
    let mut out = String::from("<calcext:data-bar");
    for (name, from) in [
        ("calcext:min-length", "minLength"),
        ("calcext:max-length", "maxLength"),
    ] {
        if let Some(length) = more.and_then(|m| m.get(from)).or(bar.get(from)) {
            out += &attr(name, length);
        }
    }
    let color = |node: Option<&Node>, name: &str| {
        let node = node.and_then(|n| part(n, name));
        styles.tab_color(node)
    };
    let own = color(Some(bar), "color").or_else(|| color(Some(bar), "fillColor"))?;
    if !is_set(bar, "showValue", true) {
        out += r#" calcext:show-value="false""#;
    }
    if more.is_some_and(|m| !is_set(m, "gradient", true)) {
        out += r#" calcext:gradient="false""#;
    }
    let negative = color(more, "negativeFillColor").unwrap_or_else(|| own.clone());
    out += &attr("calcext:positive-color", own);
    out += &attr("calcext:negative-color", negative);
    out.push('>');
    // Since Excel 2010 a bar has its ends in its other half too, where they
    // may be automatic.
    let ends = |bar: &Node| -> Option<Vec<String>> {
        let ends = bar.nodes().filter(|n| local(n) == "cfvo");
        ends.map(|at| point(at, value)).collect()
    };
    let ends = match more.and_then(ends).filter(|e| e.len() == 2) {
        Some(ends) => ends,
        None => ends(bar)?,
    };
    for end in ends {
        let _ = write!(out, "<calcext:formatting-entry{end}/>");
    }
    Some(out + "</calcext:data-bar>")
}

fn icons(rule: &Node, value: Point<'_>) -> Option<String> {
    let set = part(rule, "iconSet")?;
    // Without a word for the other order the icons would say the opposite.
    if is_set(set, "custom", false) || is_set(set, "reverse", false) {
        return None;
    }
    let mut out = String::from("<calcext:icon-set");
    out += &attr(
        "calcext:icon-set-type",
        set.get("iconSet").unwrap_or("3TrafficLights1"),
    );
    if !is_set(set, "showValue", true) {
        out += r#" calcext:show-value="false""#;
    }
    out.push('>');
    for at in set.nodes().filter(|n| local(n) == "cfvo") {
        let _ = write!(out, "<calcext:formatting-entry{}/>", point(at, value)?);
    }
    Some(out + "</calcext:icon-set>")
}

/// Data validation: where each is, with its name, and what they ask is
/// added to `out`.
pub(super) fn validations(
    sheet: &Node,
    name: &str,
    formulas: &Formulas<'_>,
    out: &mut Vec<String>,
    lost: &mut Lost,
) -> Vec<(Rect, String)> {
    let mut places = Vec::new();
    let older = sheet
        .child("dataValidations")
        .into_iter()
        .flat_map(Node::nodes);
    for node in older.chain(extended(sheet, "dataValidations")) {
        let sqref = node
            .get("sqref")
            .map(str::to_owned)
            .or_else(|| part(node, "sqref").map(Node::text))
            .unwrap_or_default();
        let rects = rects(&sqref);
        if rects.is_empty() {
            continue;
        }
        let id = format!("val{}", out.len() + 1);
        match validation(node, name, corner(&rects), formulas, &id) {
            Some(xml) => {
                out.push(xml);
                places.extend(rects.into_iter().map(|r| (r, id.clone())));
            }
            None => lost.add("some data validation"),
        }
    }
    places
}

fn validation(
    node: &Node,
    sheet: &str,
    (row, col): (u32, u32),
    formulas: &Formulas<'_>,
    id: &str,
) -> Option<String> {
    let raw = |name: &str| {
        part(node, name)
            .map(|f| f.text())
            .filter(|t| !t.trim().is_empty())
    };
    let mut list = Vec::new();
    for name in ["formula1", "formula2"] {
        if let Some(text) = raw(name) {
            list.push(formulas.expression(&text, sheet, (row, col))?);
        }
    }
    let operator = node.get("operator").unwrap_or("between");
    let kind = node.get("type").unwrap_or("none");
    let condition = match kind {
        "none" => None,
        "list" => {
            let text = raw("formula1")?;
            let items = match text.trim().strip_prefix('"') {
                Some(quoted) => quoted
                    .strip_suffix('"')?
                    .replace("\"\"", "\"")
                    .split(',')
                    .map(|item| format!("\"{}\"", item.trim().replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(";"),
                None => list.first()?.clone(),
            };
            Some(format!("cell-content-is-in-list({items})"))
        }
        "custom" => Some(format!("is-true-formula({})", list.first()?)),
        "textLength" => Some(comparison(operator, "cell-content-text-length", &list)?),
        _ => {
            let number = match kind {
                "whole" => "whole-number",
                "decimal" => "decimal-number",
                "date" => "date",
                "time" => "time",
                _ => return None,
            };
            let asked = comparison(operator, "cell-content", &list)?;
            Some(format!("cell-content-is-{number}() and {asked}"))
        }
    };
    let mut out = format!(r#"<table:content-validation table:name="{id}""#);
    if let Some(condition) = condition {
        out += &attr("table:condition", format!("of:{condition}"));
    }
    out += &attr("table:allow-empty-cell", is_set(node, "allowBlank", false));
    if kind == "list" {
        let hidden = is_set(node, "showDropDown", false);
        out += &attr(
            "table:display-list",
            if hidden { "none" } else { "unsorted" },
        );
    }
    out += &attr(
        "table:base-cell-address",
        address(sheet, [row, row, col, col]),
    );
    out.push('>');
    for (tag, shown, title, text) in [
        ("help", "showInputMessage", "promptTitle", "prompt"),
        ("error", "showErrorMessage", "errorTitle", "error"),
    ] {
        let _ = write!(out, "<table:{tag}-message");
        if let Some(title) = node.get(title) {
            out += &attr("table:title", crate::cells::unescape_excel(title));
        }
        out += &attr("table:display", is_set(node, shown, false));
        if tag == "error" {
            out += &attr(
                "table:message-type",
                node.get("errorStyle").unwrap_or("stop"),
            );
        }
        out.push('>');
        if let Some(text) = node.get(text) {
            out += &paragraphs(&crate::cells::unescape_excel(text));
        }
        let _ = write!(out, "</table:{tag}-message>");
    }
    Some(out + "</table:content-validation>")
}

/// The range of a filter, or with a name of a table, as a database has it.
pub(super) fn database(
    sheet: &str,
    rect: Rect,
    table: Option<&Node>,
    filter: Option<&Node>,
    lost: &mut Lost,
) -> String {
    let mut out = String::from("<table:database-range");
    if let Some(name) = table.and_then(|t| t.get("displayName").or(t.get("name"))) {
        out += &attr("table:name", name);
    }
    out += &attr("table:target-range-address", address(sheet, rect));
    if filter.is_some() {
        out += r#" table:display-filter-buttons="true""#;
    }
    let count = |name: &str| table.and_then(|t| t.get(name));
    if count("headerRowCount") == Some("0") {
        out += r#" table:contains-header="false""#;
    }
    if count("totalsRowCount").is_some_and(|n| n != "0") {
        out += r#" calcext:contains-footer="true""#;
    }
    out.push('>');
    let mut conditions = Vec::new();
    for column in filter.into_iter().flat_map(|f| f.all("filterColumn")) {
        match condition(column) {
            Some(xml) => conditions.extend(Some(xml).filter(|x| !x.is_empty())),
            None => lost.add("some filters"),
        }
    }
    // All of them hold, so what asks for two is not apart from the rest:
    // Excel drops a column whose conditions are.
    if conditions.len() > 1 {
        for one in &mut conditions {
            let inner = one
                .strip_prefix("<table:filter-and>")
                .and_then(|o| o.strip_suffix("</table:filter-and>"));
            if let Some(inner) = inner {
                *one = inner.to_owned();
            }
        }
    }
    match conditions.as_slice() {
        [] => {}
        [one] => {
            let _ = write!(out, "<table:filter>{one}</table:filter>");
        }
        all => {
            let _ = write!(
                out,
                "<table:filter><table:filter-and>{}</table:filter-and></table:filter>",
                all.concat()
            );
        }
    }
    out + "</table:database-range>"
}

/// What a filter asks of a column; `None` for what has no form here.
fn condition(column: &Node) -> Option<String> {
    let field = column.get("colId")?;
    let ask = |operator: &str, value: &str| {
        // Excel compares with a number what looks like one.
        let kind = if value.trim().parse::<f64>().is_ok() {
            r#" table:data-type="number""#
        } else {
            ""
        };
        format!(
            "<table:filter-condition{}{}{}{kind}/>",
            attr("table:field-number", field),
            attr("table:value", value),
            attr("table:operator", operator)
        )
    };
    let Some(node) = column.nodes().next() else {
        return Some(String::new());
    };
    match node.tag.name.as_str() {
        "filters" => {
            if node.child("dateGroupItem").is_some() {
                return None;
            }
            let mut values: Vec<&str> = node.all("filter").filter_map(|f| f.get("val")).collect();
            if is_set(node, "blank", false) {
                values.push("");
            }
            match values.as_slice() {
                [] => Some(String::new()),
                [""] => Some(ask("empty", "")),
                [one] => Some(ask("=", one)),
                // As Excel has them; it reads one of a set of values.
                all => {
                    let list: String = all
                        .iter()
                        .map(|v| ask(if v.is_empty() { "empty" } else { "=" }, v))
                        .collect();
                    Some(format!("<table:filter-or>{list}</table:filter-or>"))
                }
            }
        }
        "customFilters" => {
            let list: Vec<String> = node
                .all("customFilter")
                .map(|f| {
                    let value = f.get("val").unwrap_or_default();
                    let not = f.get("operator") == Some("notEqual");
                    let operator = match f.get("operator").unwrap_or("equal") {
                        "lessThan" => "<",
                        "lessThanOrEqual" => "<=",
                        "greaterThan" => ">",
                        "greaterThanOrEqual" => ">=",
                        _ if not && value == " " => return ask("!empty", ""),
                        _ => {
                            let (operator, value) = wild(value, not);
                            return ask(operator, &value);
                        }
                    };
                    ask(operator, value)
                })
                .collect();
            let kind = if is_set(node, "and", false) {
                "and"
            } else {
                "or"
            };
            Some(match list.as_slice() {
                [one] => one.clone(),
                all => format!(
                    "<table:filter-{kind}>{}</table:filter-{kind}>",
                    all.concat()
                ),
            })
        }
        "top10" => {
            let side = if is_set(node, "top", true) {
                "top"
            } else {
                "bottom"
            };
            let of = if is_set(node, "percent", false) {
                "percent"
            } else {
                "values"
            };
            Some(ask(&format!("{side} {of}"), node.get("val")?))
        }
        _ => None,
    }
}

/// Text to find with `*` around it, as the comparison it is.
fn wild(value: &str, not: bool) -> (&'static str, String) {
    let start = value.strip_prefix('*');
    let inner = start.unwrap_or(value);
    let end = inner.strip_suffix('*').filter(|i| !i.ends_with('~'));
    let words = end.unwrap_or(inner);
    let mut plain = String::new();
    let mut chars = words.chars();
    while let Some(c) = chars.next() {
        match c {
            '~' => plain.extend(chars.next()),
            // Something else than words at an end.
            '*' | '?' => return (if not { "!=" } else { "=" }, value.to_owned()),
            c => plain.push(c),
        }
    }
    let operator = match (start.is_some(), end.is_some(), not) {
        _ if plain.is_empty() => return (if not { "!=" } else { "=" }, value.to_owned()),
        (true, true, false) => "contains",
        (true, true, true) => "!contains",
        (false, true, false) => "begins",
        (false, true, true) => "!begins",
        (true, false, false) => "ends",
        (true, false, true) => "!ends",
        (false, false, false) => "=",
        (false, false, true) => "!=",
    };
    (operator, plain)
}
