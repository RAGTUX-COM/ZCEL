//! What an .ods file asks of a sheet's cells: conditional formats (as
//! conditions of a cell's style, and in LibreOffice's own elements), data
//! validation and filters.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use zcel_core::formula::shift_references_wrapping;
use zcel_core::{CellRef, MAX_COLS};

use super::super::model::{Color, Rule, Validation, attr, flag, range_text, text_value};
use super::super::xml::Node;
use super::formula::{Foreign, arguments, expression, reference};
use super::looks::{Looks, Map, rgb};

/// First and last row, first and last column.
pub(super) type Rect = [u32; 4];

/// The cells something applies to, by its name: gathered cell by cell, and
/// kept as few rectangles.
#[derive(Debug, Default)]
pub(super) struct Regions {
    places: HashMap<String, usize>,
    pub list: Vec<(String, Vec<Rect>)>,
    /// The last rectangle of some columns.
    last: HashMap<(usize, u32, u32), usize>,
}

impl Regions {
    pub(super) fn add(&mut self, name: &str, rect: Rect) {
        let place = match self.places.get(name) {
            Some(place) => *place,
            None => {
                self.list.push((name.to_owned(), Vec::new()));
                self.places.insert(name.to_owned(), self.list.len() - 1);
                self.list.len() - 1
            }
        };
        let rects = &mut self.list[place].1;
        let columns = (place, rect[2], rect[3]);
        if let Some(last) = self.last.get(&columns).map(|i| &mut rects[*i])
            && last[1] + 1 == rect[0]
        {
            last[1] = rect[1];
            return;
        }
        rects.push(rect);
        self.last.insert(columns, rects.len() - 1);
    }

    /// Whether [`Self::add`] would only make a rectangle longer.
    pub(super) fn goes_on(&self, name: &str, rect: Rect) -> bool {
        self.places.get(name).is_some_and(|place| {
            let last = self.last.get(&(*place, rect[2], rect[3]));
            last.is_some_and(|i| self.list[*place].1[*i][1] + 1 == rect[0])
        })
    }

    /// Each with its rectangles, those side by side as one.
    pub(super) fn take(&mut self) -> Vec<(String, Vec<Rect>)> {
        self.places.clear();
        self.last.clear();
        let mut list = std::mem::take(&mut self.list);
        for (_, rects) in &mut list {
            join(rects);
        }
        list
    }
}

/// Makes rectangles that touch along a whole side one.
fn join(rects: &mut Vec<Rect>) {
    // Those under each other, and then those side by side.
    for (sides, from, to) in [([2, 3], 0, 1), ([0, 1], 2, 3)] {
        rects.sort_unstable_by_key(|r| (r[sides[0]], r[sides[1]], r[from]));
        let mut joined: Vec<Rect> = Vec::with_capacity(rects.len());
        for rect in rects.drain(..) {
            match joined.last_mut() {
                Some(last)
                    if sides.iter().all(|s| last[*s] == rect[*s]) && last[to] + 1 == rect[from] =>
                {
                    last[to] = rect[to];
                }
                _ => joined.push(rect),
            }
        }
        *rects = joined;
    }
    rects.sort_unstable();
}

/// The rectangles as an `sqref`, and its top left corner, which the
/// formulas count from.
fn sqref(rects: &[Rect]) -> (String, CellRef) {
    let list: Vec<String> = rects
        .iter()
        .map(|[r1, r2, c1, c2]| range_text(*r1, *r2, *c1, *c2))
        .collect();
    let row = rects.iter().map(|r| r[0]).min().unwrap_or(0);
    let col = rects.iter().map(|r| r[2]).min().unwrap_or(0);
    (list.join(" "), CellRef::new(row, col))
}

/// The cell or range an address names, whatever its sheet.
pub(super) fn cells(address: &str) -> Option<Rect> {
    let text = reference(address).ok()?;
    let cells = text.rsplit_once('!').map_or(text.as_str(), |(_, c)| c);
    let cells = cells.replace('$', "");
    let (from, to) = cells.split_once(':').unwrap_or((&cells, &cells));
    let (from, to) = (from.parse::<CellRef>().ok()?, to.parse::<CellRef>().ok()?);
    Some([
        from.row.min(to.row),
        from.row.max(to.row),
        from.col.min(to.col),
        from.col.max(to.col),
    ])
}

/// The ranges of a list of addresses, which spaces outside quotes part.
pub(super) fn ranges(list: &str) -> Vec<Rect> {
    let mut quoted = false;
    list.split(|c: char| {
        quoted ^= c == '\'';
        c == ' ' && !quoted
    })
    .filter_map(cells)
    .collect()
}

/// What a condition asks, its formulas still as the file has them.
#[derive(Debug, Clone, PartialEq)]
enum Ask<'a> {
    /// The value, by the number of the comparison and with what.
    Value(u32, Vec<&'a str>),
    Length(u32, Vec<&'a str>),
    Formula(&'a str),
    List(Vec<&'a str>),
    Top(bool, bool, &'a str),
    Unique(bool),
    /// Contains, does not contain, begins or ends with.
    Text(u32, &'a str),
    Error(bool),
    /// The template number of a rule about the average.
    Average(u32),
}

/// `name(inner)` at the start of `text`: what is inside.
fn call<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.strip_prefix(name)?
        .trim_start()
        .strip_prefix('(')?
        .trim_end()
        .strip_suffix(')')
}

/// A comparison's number and what comes after it.
fn comparison(text: &str) -> Option<(u32, &str)> {
    let text = text.trim_start();
    [
        ("<=", 7),
        (">=", 6),
        ("!=", 3),
        ("<>", 3),
        ("=", 2),
        (">", 4),
        ("<", 5),
    ]
    .iter()
    .find_map(|(sign, number)| Some((*number, text.strip_prefix(sign)?.trim())))
}

fn ask(text: &str) -> Option<Ask<'_>> {
    let text = text.trim();
    let between = |name: &str, number: u32| {
        let list = arguments(call(text, name)?);
        (list.len() == 2).then_some((number, list))
    };
    for (name, number) in [
        ("cell-content-is-between", 0),
        ("cell-content-is-not-between", 1),
        ("between", 0),
        ("not-between", 1),
    ] {
        if let Some((number, list)) = between(name, number) {
            return Some(Ask::Value(number, list));
        }
    }
    for (name, number) in [
        ("cell-content-text-length-is-between", 0),
        ("cell-content-text-length-is-not-between", 1),
    ] {
        if let Some((number, list)) = between(name, number) {
            return Some(Ask::Length(number, list));
        }
    }
    if let Some(rest) = text.strip_prefix("cell-content-text-length()") {
        let (number, value) = comparison(rest)?;
        return Some(Ask::Length(number, vec![value]));
    }
    for name in ["is-true-formula", "formula-is"] {
        if let Some(inner) = call(text, name) {
            return Some(Ask::Formula(inner));
        }
    }
    if let Some(inner) = call(text, "cell-content-is-in-list") {
        return Some(Ask::List(arguments(inner)));
    }
    for (name, bottom, percent) in [
        ("top-elements", false, false),
        ("bottom-elements", true, false),
        ("top-percent", false, true),
        ("bottom-percent", true, true),
    ] {
        if let Some(inner) = call(text, name) {
            return Some(Ask::Top(bottom, percent, inner));
        }
    }
    for (name, kind) in [
        ("contains-text", 0),
        ("not-contains-text", 1),
        ("begins-with", 2),
        ("ends-with", 3),
    ] {
        if let Some(inner) = call(text, name) {
            return Some(Ask::Text(kind, inner));
        }
    }
    Some(match text {
        "unique" => Ask::Unique(true),
        "duplicate" => Ask::Unique(false),
        "is-error" => Ask::Error(true),
        "is-no-error" => Ask::Error(false),
        "above-average" => Ask::Average(25),
        "below-average" => Ask::Average(26),
        "above-equal-average" => Ask::Average(29),
        "below-equal-average" => Ask::Average(30),
        _ => {
            let rest = text.strip_prefix("cell-content()").unwrap_or(text);
            let (number, value) = comparison(rest)?;
            Ask::Value(number, vec![value])
        }
    })
}

/// A condition without the name of the language it is in.
fn plain(text: &str) -> &str {
    let text = text.trim();
    match text.split_once(':') {
        Some((space, rest)) if space.bytes().all(|b| b.is_ascii_lowercase()) => rest,
        _ => text,
    }
}

/// Formulas written for the cell `base`, for `at`.
fn moved(formula: &str, base: Option<CellRef>, at: CellRef) -> Result<String, Foreign> {
    let text = expression(formula)?;
    let Some(base) = base.filter(|b| *b != at) else {
        return Ok(text);
    };
    Ok(shift_references_wrapping(
        &text,
        i64::from(at.row) - i64::from(base.row),
        i64::from(at.col) - i64::from(base.col),
    ))
}

/// The conditional formats of a sheet, as they are made.
#[derive(Debug, Default)]
pub(super) struct Conditional {
    pub xml: String,
    /// The rules about other sheets, which a file has in a newer place.
    extended: String,
    priority: u32,
    /// Some rule has no form in Excel.
    pub lost: bool,
    /// The most XML they are written as.
    room: usize,
}

/// The most XML a sheet's conditional formats are written as.
const MOST_RULES: usize = 16 << 20;

impl Conditional {
    /// None yet, to be written as `room` bytes at most.
    pub(super) fn with_room(room: usize) -> Self {
        Self {
            room: room.min(MOST_RULES),
            ..Self::default()
        }
    }

    fn rule(&mut self, text: &str, base: Option<CellRef>, at: CellRef, look: u32) -> Option<Rule> {
        let formulas = |list: &[&str]| -> Option<Vec<String>> {
            list.iter().map(|f| moved(f, base, at).ok()).collect()
        };
        let cell = at.to_string();
        let mut rule = Rule {
            kind: 2,
            look: Some(look),
            stop: true,
            ..Rule::default()
        };
        match ask(plain(text))? {
            Ask::Value(number, list) => {
                rule.kind = 1;
                rule.param = number + 1;
                rule.formulas = formulas(&list)?;
            }
            Ask::Formula(formula) => rule.formulas = formulas(&[formula])?,
            Ask::Top(bottom, percent, rank) => {
                rule.kind = 5;
                rule.bottom = bottom;
                rule.percent = percent;
                rule.param = rank
                    .trim()
                    .parse()
                    .ok()
                    .filter(|r| (1..=1000).contains(r))?;
            }
            Ask::Unique(unique) => rule.template = if unique { 7 } else { 27 },
            Ask::Text(kind, words) => {
                rule.template = 8;
                rule.param = kind;
                let words = formulas(&[words])?.pop()?;
                rule.text = Some(match words.strip_prefix('"') {
                    Some(quoted) => quoted.strip_suffix('"')?.replace("\"\"", "\""),
                    // Text out of a cell: the formula says it all.
                    None => String::new(),
                });
                rule.formulas = vec![match kind {
                    0 => format!("NOT(ISERROR(SEARCH({words},{cell})))"),
                    1 => format!("ISERROR(SEARCH({words},{cell}))"),
                    2 => format!("LEFT({cell},LEN({words}))={words}"),
                    _ => format!("RIGHT({cell},LEN({words}))={words}"),
                }];
                if rule.text.as_deref() == Some("") {
                    rule.template = 0;
                }
            }
            Ask::Error(error) => {
                rule.template = if error { 11 } else { 12 };
                rule.formulas = vec![if error {
                    format!("ISERROR({cell})")
                } else {
                    format!("NOT(ISERROR({cell}))")
                }];
            }
            Ask::Average(template) => rule.template = template,
            Ask::Length(..) | Ask::List(_) => return None,
        }
        Some(rule)
    }

    fn add(&mut self, looks: &Looks, ranges: &str, rule: Option<Rule>) {
        self.priority += 1;
        let Some(mut rule) = rule else {
            self.lost = true;
            return;
        };
        rule.priority = self.priority;
        // Each rule says all its ranges again, so a file's many rules for
        // many ranges are as much as the two multiplied.
        if self.xml.len() + self.extended.len() + ranges.len() > self.room {
            self.lost = true;
            return;
        }
        let other_sheet = rule
            .formulas
            .iter()
            .any(|f| f.replace("#REF!", "").contains('!'));
        if let Some(look) = rule.look.filter(|_| other_sheet) {
            rule.look = None;
            let id = format!("{{00000000-0000-0000-0001-{:012}}}", self.priority);
            match rule.extended_xml(&id, looks.dxf_at(look)) {
                Some(xml) => {
                    let _ = write!(
                        self.extended,
                        r#"<x14:conditionalFormatting>{xml}<xm:sqref>{ranges}</xm:sqref></x14:conditionalFormatting>"#
                    );
                }
                None => self.lost = true,
            }
            return;
        }
        match rule.xml() {
            Some(xml) => {
                let _ = write!(
                    self.xml,
                    r#"<conditionalFormatting sqref="{ranges}">{xml}</conditionalFormatting>"#
                );
            }
            None => self.lost = true,
        }
    }

    /// The `<ext>` of the rules about other sheets.
    pub(super) fn extension(&self) -> String {
        if self.extended.is_empty() {
            return String::new();
        }
        format!(
            r#"<ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:conditionalFormattings>{}</x14:conditionalFormattings></ext>"#,
            self.extended
        )
    }

    /// The conditions of styles, for the cells that have them. Cells that
    /// differ in other ways too have other styles, whose conditions are
    /// the same.
    pub(super) fn styles(&mut self, looks: &mut Looks, list: Vec<(String, Vec<Rect>)>) {
        let mut same: Vec<(String, Vec<Rect>)> = Vec::new();
        let mut places: HashMap<Vec<Option<(String, String)>>, usize> = HashMap::new();
        let base = |map: &Map| {
            let [row, _, col, _] = map.base.as_deref().and_then(cells)?;
            Some(CellRef::new(row, col))
        };
        for (name, mut rects) in list {
            let first = CellRef::new(0, 0);
            let asks = looks
                .conditions(&name)
                .iter()
                .map(|map| {
                    let rule = self.rule(&map.condition, base(map), first, 0)?;
                    Some((rule.xml()?, map.style.clone()))
                })
                .collect();
            match places.entry(asks) {
                Entry::Occupied(place) => same[*place.get()].1.append(&mut rects),
                Entry::Vacant(place) => {
                    place.insert(same.len());
                    same.push((name, rects));
                }
            }
        }
        for (name, mut rects) in same {
            join(&mut rects);
            let (list, at) = sqref(&rects);
            for map in looks.conditions(&name) {
                let look = looks.dxf(&map.style);
                let rule = self.rule(&map.condition, base(&map), at, look);
                self.add(looks, &list, rule);
            }
        }
    }

    /// LibreOffice's own list, which has the scales, bars and icons too.
    pub(super) fn listed(&mut self, looks: &mut Looks, list: &Node) {
        for format in list.all("calcext:conditional-format") {
            let rects = ranges(
                format
                    .get("calcext:target-range-address")
                    .unwrap_or_default(),
            );
            if rects.is_empty() {
                self.lost = true;
                continue;
            }
            let (list, at) = sqref(&rects);
            let top = Some(at);
            for entry in format.nodes() {
                let rule = match entry.tag.name.as_str() {
                    "calcext:condition" => {
                        let base = entry
                            .get("calcext:base-cell-address")
                            .and_then(cells)
                            .map(|[row, _, col, _]| CellRef::new(row, col));
                        let look =
                            looks.dxf(entry.get("calcext:apply-style-name").unwrap_or_default());
                        let text = entry.get("calcext:value").unwrap_or_default();
                        self.rule(text, base, at, look)
                    }
                    "calcext:date-is" => {
                        let look = looks.dxf(entry.get("calcext:style").unwrap_or_default());
                        period(entry.get("calcext:date").unwrap_or_default()).map(|period| Rule {
                            kind: 2,
                            template: 15 + period,
                            look: Some(look),
                            stop: true,
                            formulas: Vec::new(),
                            ..Rule::default()
                        })
                    }
                    "calcext:color-scale" => scale(entry, top, at),
                    "calcext:data-bar" => bars(entry, top, at),
                    "calcext:icon-set" => icons(entry, top, at),
                    _ => continue,
                };
                self.add(looks, &list, rule);
            }
        }
    }
}

fn period(name: &str) -> Option<u32> {
    [
        "today",
        "tomorrow",
        "yesterday",
        "last-7-days",
        "last-month",
        "next-month",
        "this-week",
        "next-week",
        "last-week",
        "this-month",
    ]
    .iter()
    .position(|n| *n == name)
    .map(|i| i as u32)
}

/// A point of a scale, bar or set of icons as `<cfvo>`.
fn point(entry: &Node, base: Option<CellRef>, at: CellRef) -> Option<String> {
    let value = entry.get("calcext:value").unwrap_or_default();
    let kind = match entry.get("calcext:type")? {
        "minimum" | "auto-minimum" => return Some(r#"<cfvo type="min"/>"#.into()),
        "maximum" | "auto-maximum" => return Some(r#"<cfvo type="max"/>"#.into()),
        "number" => "num",
        "percent" => "percent",
        "percentile" => "percentile",
        "formula" => "formula",
        _ => return None,
    };
    let value = if kind == "formula" {
        moved(value.strip_prefix('=').unwrap_or(value), base, at).ok()?
    } else {
        value.parse::<f64>().ok().filter(|v| v.is_finite())?;
        value.to_owned()
    };
    Some(format!(
        r#"<cfvo type="{kind}" val="{}"/>"#,
        text_value(&value)
    ))
}

fn scale(entry: &Node, base: Option<CellRef>, at: CellRef) -> Option<Rule> {
    let entries: Vec<&Node> = entry.all("calcext:color-scale-entry").collect();
    if !(2..=3).contains(&entries.len()) {
        return None;
    }
    let mut inner = String::from("<colorScale>");
    for entry in &entries {
        inner += &point(entry, base, at)?;
    }
    for entry in &entries {
        inner += &Color::Rgb(rgb(entry.get("calcext:color")?)?).xml("color");
    }
    Some(Rule {
        kind: 3,
        inner: inner + "</colorScale>",
        ..Rule::default()
    })
}

fn bars(entry: &Node, base: Option<CellRef>, at: CellRef) -> Option<Rule> {
    let mut inner = String::from("<dataBar");
    for (name, from, usual) in [
        ("minLength", "calcext:min-length", 10),
        ("maxLength", "calcext:max-length", 90),
    ] {
        let value = entry.get(from).and_then(|v| v.parse::<f64>().ok());
        if let Some(value) = value.map(|v| v.round().clamp(0., 100.) as u32)
            && value != usual
        {
            inner += &attr(name, value);
        }
    }
    if entry.get("calcext:show-value") == Some("false") {
        inner += r#" showValue="0""#;
    }
    inner.push('>');
    let points: Vec<String> = entry
        .nodes()
        .filter(|n| n.is("calcext:formatting-entry") || n.is("calcext:data-bar-entry"))
        .map(|p| point(p, base, at))
        .collect::<Option<_>>()?;
    if points.len() != 2 {
        return None;
    }
    inner += &points.concat();
    inner += &Color::Rgb(rgb(entry.get("calcext:positive-color")?)?).xml("color");
    Some(Rule {
        kind: 4,
        inner: inner + "</dataBar>",
        ..Rule::default()
    })
}

fn icons(entry: &Node, base: Option<CellRef>, at: CellRef) -> Option<Rule> {
    let set = entry.get("calcext:icon-set-type")?;
    // The sets of Excel 2007; the three since have another place in a
    // file, where the reader of .xlsx files looks for them.
    let known = (0..20).filter_map(super::super::model::icon_set_name);
    let place = known.take_while(|n| *n != set).count();
    if place >= 17 {
        return None;
    }
    let points: Vec<String> = entry
        .all("calcext:formatting-entry")
        .map(|p| point(p, base, at))
        .collect::<Option<_>>()?;
    if points.len().to_string() != set[..1] {
        return None;
    }
    let shown = if entry.get("calcext:show-value") == Some("false") {
        r#" showValue="0""#
    } else {
        ""
    };
    Some(Rule {
        kind: 6,
        inner: format!(
            r#"<iconSet iconSet="{set}"{shown}>{}</iconSet>"#,
            points.concat()
        ),
        ..Rule::default()
    })
}

/// A validation of the cells `rects`; `None` for one Excel has no form
/// for.
pub(super) fn validation(node: &Node, rects: &[Rect]) -> Option<Validation> {
    let (ranges, at) = sqref(rects);
    let base = node
        .get("table:base-cell-address")
        .and_then(cells)
        .map(|[row, _, col, _]| CellRef::new(row, col));
    let mut out = Validation {
        ranges,
        ..Validation::default()
    };
    let mut kind = 0;
    if let Some(text) = node.get("table:condition") {
        let mut text = plain(text).trim();
        for (name, number) in [
            ("cell-content-is-whole-number()", 1),
            ("cell-content-is-decimal-number()", 2),
            ("cell-content-is-date()", 4),
            ("cell-content-is-time()", 5),
            ("cell-content-is-text()", 6),
        ] {
            if let Some(rest) = text.strip_prefix(name) {
                kind = number;
                text = rest.trim_start();
                text = text.strip_prefix("and").unwrap_or(text).trim_start();
            }
        }
        if text.is_empty() {
            // A number and nothing else: Excel has any there is.
            if kind == 0 {
                return None;
            }
            out.flags |= 6 << 20;
            out.formulas[0] = Some("-1E+307".into());
        } else {
            let (operator, list) = match ask(text)? {
                Ask::Value(number, list) => {
                    if kind == 0 {
                        kind = 2;
                    }
                    (number, list)
                }
                Ask::Length(number, list) => {
                    kind = 6;
                    (number, list)
                }
                Ask::Formula(formula) => {
                    kind = 7;
                    (0, vec![formula])
                }
                Ask::List(list) => {
                    kind = 3;
                    out.formulas[0] = Some(items(&list, base, at)?);
                    (0, Vec::new())
                }
                _ => return None,
            };
            out.flags |= operator << 20;
            for (to, from) in out.formulas.iter_mut().zip(list) {
                *to = Some(moved(from, base, at).ok()?);
            }
        }
    }
    out.flags |= kind;
    if node.get("table:allow-empty-cell") != Some("false") {
        out.flags |= 1 << 8;
    }
    // Excel says that the arrow is not shown.
    if matches!(node.get("table:display-list"), Some("none" | "no")) {
        out.flags |= 1 << 9;
    }
    let message = |name: &str| {
        let message = node.child(name)?;
        let text = super::text::paragraphs(message).text;
        Some((
            message.get("table:display") == Some("true"),
            message.get("table:title").map(str::to_owned),
            (!text.is_empty()).then_some(text),
        ))
    };
    if let Some((shown, title, text)) = message("table:help-message") {
        out.flags |= u32::from(shown) << 18;
        out.prompt_title = title;
        out.prompt = text;
    }
    if let Some((shown, title, text)) = message("table:error-message") {
        out.flags |= u32::from(shown) << 19;
        out.error_title = title;
        out.error = text;
        out.flags |= match node
            .child("table:error-message")
            .and_then(|m| m.get("table:message-type"))
        {
            Some("warning") => 1 << 4,
            Some("information") => 2 << 4,
            _ => 0,
        };
    }
    Some(out)
}

/// A list's items: a range or a name as it is, texts in one, as Excel has
/// them.
fn items(list: &[&str], base: Option<CellRef>, at: CellRef) -> Option<String> {
    if let [one] = list
        && !one.starts_with('"')
        && one.parse::<f64>().is_err()
    {
        return moved(one, base, at).ok();
    }
    let mut out = Vec::new();
    for item in list {
        let text = match item.strip_prefix('"') {
            Some(quoted) => quoted.strip_suffix('"')?.replace("\"\"", "\""),
            None => (*item).to_owned(),
        };
        // A comma parts the items in Excel, so none has one.
        if text.contains(',') {
            return None;
        }
        out.push(text.replace('"', "\"\""));
    }
    Some(format!("\"{}\"", out.join(",")))
}

/// One column of a filter, as it is gathered.
#[derive(Debug, Default)]
struct Column {
    values: Vec<String>,
    blank: bool,
    custom: Vec<(&'static str, String)>,
    top: Option<String>,
    /// One of the conditions is enough.
    any: bool,
}

type Columns = BTreeMap<u32, Column>;

impl Column {
    fn count(&self) -> usize {
        self.values.len()
            + usize::from(self.blank)
            + self.custom.len()
            + usize::from(self.top.is_some())
    }

    /// Adds what `other` asks, to hold as well or, with `any`, instead.
    /// Returns whether a filter can ask it.
    fn join(&mut self, other: Self, any: bool) -> bool {
        let fits = |c: &Self| c.top.is_none() && (c.count() < 2 || c.any == any);
        if !fits(self) || !fits(&other) {
            return false;
        }
        self.values.extend(other.values);
        self.custom.extend(other.custom);
        self.blank |= other.blank;
        self.any = any;
        true
    }
}

/// The `<autoFilter>` of a range, and whether some condition has no form
/// in Excel.
pub(super) fn filter(range: &str, node: Option<&Node>) -> (String, bool) {
    let mut columns = Columns::new();
    let mut lost = false;
    if let Some(node) = node {
        gather(node, false, &mut columns, &mut lost, 0);
    }
    let mut inner = String::new();
    for (i, column) in columns {
        if i >= MAX_COLS {
            continue;
        }
        let mut xml = String::new();
        if let Some(top) = &column.top {
            xml += top;
        } else if !column.custom.is_empty() || (!column.any && column.count() > 1) {
            // Values and comparisons in one column are all comparisons.
            let mut list = column.custom.clone();
            list.extend(column.values.iter().map(|v| ("equal", v.clone())));
            list.extend(column.blank.then(|| ("equal", " ".to_owned())));
            if list.len() > 2 {
                lost = true;
                continue;
            }
            let _ = write!(
                xml,
                "<customFilters{}>",
                flag("and", !column.any && list.len() == 2)
            );
            for (operator, value) in &list {
                xml += "<customFilter";
                if *operator != "equal" {
                    xml += &attr("operator", operator);
                }
                let _ = write!(xml, r#" val="{}"/>"#, text_value(value));
            }
            xml += "</customFilters>";
        } else {
            let _ = write!(xml, "<filters{}>", flag("blank", column.blank));
            for value in &column.values {
                let _ = write!(xml, r#"<filter val="{}"/>"#, text_value(value));
            }
            xml += "</filters>";
        }
        let _ = write!(inner, r#"<filterColumn colId="{i}">{xml}</filterColumn>"#);
    }
    (
        format!(r#"<autoFilter ref="{range}">{inner}</autoFilter>"#),
        lost,
    )
}

/// Gathers what the conditions in `node` ask of each column. They hold all
/// together or, with `any`, one of them does.
fn gather(node: &Node, any: bool, columns: &mut Columns, lost: &mut bool, depth: u32) {
    let alone = node.nodes().count() == 1;
    for child in node.nodes() {
        let mut own = Columns::new();
        match child.tag.name.as_str() {
            "table:filter-and" | "table:filter-or" if depth < 8 => {
                gather(
                    child,
                    child.is("table:filter-or"),
                    &mut own,
                    lost,
                    depth + 1,
                );
            }
            "table:filter-condition" => {
                let Some(field) = child
                    .get("table:field-number")
                    .and_then(|f| f.parse::<u32>().ok())
                else {
                    *lost = true;
                    continue;
                };
                condition(child, own.entry(field).or_default(), lost);
            }
            _ => continue,
        }
        if alone {
            *columns = own;
            return;
        }
        // Columns that need only one of them to hold, which Excel's filter
        // does not do.
        let same = |own: &Columns| own.len() == 1 && own.keys().all(|c| columns.contains_key(c));
        if any && (own.len() > 1 || !columns.is_empty() && !same(&own)) {
            *lost = true;
            columns.clear();
            return;
        }
        for (field, column) in own {
            let Some(there) = columns.get_mut(&field) else {
                columns.insert(field, column);
                continue;
            };
            if !there.join(column, any) {
                *lost = true;
                // Without one of them the rest would hide too much.
                if any {
                    columns.clear();
                    return;
                }
            }
        }
    }
}

fn condition(node: &Node, column: &mut Column, lost: &mut bool) {
    let value = node.get("table:value").unwrap_or_default().to_owned();
    // In Excel these stand for any letters, unless a `~` is before them.
    let exact = || {
        value
            .replace('~', "~~")
            .replace('*', "~*")
            .replace('?', "~?")
    };
    let top = |percent: bool, bottom: bool| {
        let rank = value.trim().parse::<f64>().ok()?;
        Some(format!(
            r#"<top10{}{} val="{}"/>"#,
            if bottom { r#" top="0""# } else { "" },
            flag("percent", percent),
            rank.round().clamp(1., 500.)
        ))
    };
    let mut custom = |operator: &'static str, value: String| column.custom.push((operator, value));
    match node.get("table:operator").unwrap_or("=") {
        "=" => {
            let mut items = node.all("table:filter-set-item").peekable();
            if items.peek().is_none() {
                column.values.push(value);
            } else {
                column.any = true;
                for item in items {
                    let value = item.get("table:value").unwrap_or_default();
                    if value.is_empty() {
                        column.blank = true;
                    } else {
                        column.values.push(value.to_owned());
                    }
                }
            }
        }
        "!=" => custom("notEqual", value),
        "<" => custom("lessThan", value),
        "<=" => custom("lessThanOrEqual", value),
        ">" => custom("greaterThan", value),
        ">=" => custom("greaterThanOrEqual", value),
        "contains" => custom("equal", format!("*{}*", exact())),
        "!contains" | "does-not-contain" => custom("notEqual", format!("*{}*", exact())),
        "begins" | "begins-with" => custom("equal", format!("{}*", exact())),
        "!begins" | "does-not-begin-with" => custom("notEqual", format!("{}*", exact())),
        "ends" | "ends-with" => custom("equal", format!("*{}", exact())),
        "!ends" | "does-not-end-with" => custom("notEqual", format!("*{}", exact())),
        "empty" => column.blank = true,
        "!empty" => custom("notEqual", " ".into()),
        "top values" => column.top = top(false, false),
        "bottom values" => column.top = top(false, true),
        "top percent" => column.top = top(true, false),
        "bottom percent" => column.top = top(true, true),
        // Regular expressions, and what else there may be.
        _ => *lost = true,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn node(xml: &str) -> Node {
        let whole = Pull::new(xml.as_bytes()).all();
        let Some(super::super::super::xml::Child::Node(node)) = whole.children.into_iter().next()
        else {
            panic!("no element");
        };
        node
    }

    #[test]
    fn regions_are_as_few_rectangles_as_they_can_be() {
        let mut regions = Regions::default();
        for row in 0..100 {
            regions.add("a", [row, row, 2, 2]);
            regions.add("a", [row, row, 3, 3]);
        }
        regions.add("b", [5, 5, 0, 0]);
        regions.add("b", [7, 9, 0, 0]);
        assert_eq!(
            regions.take(),
            [
                ("a".into(), vec![[0, 99, 2, 3]]),
                ("b".into(), vec![[5, 5, 0, 0], [7, 9, 0, 0]])
            ]
        );
    }

    #[test]
    fn addresses_are_ranges() {
        assert_eq!(cells("Rules.A2:Rules.B12"), Some([1, 11, 0, 1]));
        assert_eq!(cells("$'a b'.$C$3"), Some([2, 2, 2, 2]));
        assert_eq!(cells("nothing"), None);
        assert_eq!(ranges("'a b'.A1 'a b'.C1:.D2").len(), 2);
    }

    #[test]
    fn conditions_are_rules() {
        let at = CellRef::new(1, 0);
        for (text, xml) in [
            (
                "cell-content()>10",
                r#"<cfRule type="cellIs" dxfId="0" stopIfTrue="1" operator="greaterThan"><formula>10</formula></cfRule>"#,
            ),
            (
                "between(2,4)",
                r#"<cfRule type="cellIs" dxfId="0" stopIfTrue="1" operator="between"><formula>2</formula><formula>4</formula></cfRule>"#,
            ),
            (
                "of:is-true-formula([.B1]>[.$A1])",
                r#"<cfRule type="expression" dxfId="0" stopIfTrue="1"><formula>B2&gt;$A2</formula></cfRule>"#,
            ),
            (
                "top-percent(10)",
                r#"<cfRule type="top10" dxfId="0" stopIfTrue="1" percent="1" rank="10"></cfRule>"#,
            ),
            (
                "duplicate",
                r#"<cfRule type="duplicateValues" dxfId="0" stopIfTrue="1"></cfRule>"#,
            ),
            (
                "begins-with(\"a\"\"b\")",
                r#"<cfRule type="beginsWith" dxfId="0" stopIfTrue="1" operator="beginsWith" text="a&quot;b"><formula>LEFT(A2,LEN(&quot;a&quot;&quot;b&quot;))=&quot;a&quot;&quot;b&quot;</formula></cfRule>"#,
            ),
        ] {
            let rule = Conditional::default().rule(text, Some(CellRef::new(0, 0)), at, 0);
            let made = rule.and_then(|r| r.xml()).unwrap_or_default();
            assert_eq!(made, xml, "{text}");
        }
        for text in ["", "cell-content", "between(1)", "top-elements(x)", "of:"] {
            assert!(
                Conditional::default().rule(text, None, at, 0).is_none(),
                "{text}"
            );
        }
    }

    #[test]
    fn validations_are_excels() {
        let read = |condition: &str| {
            let node = node(&format!(
                r#"<table:content-validation table:condition="{condition}" table:base-cell-address="S.A1" table:allow-empty-cell="false"/>"#
            ));
            validation(&node, &[[1, 4, 0, 0]]).map(|v| v.xml())
        };
        for (condition, xml) in [
            (
                "of:cell-content-is-in-list(&quot;yes&quot;;&quot;a&quot;&quot;b&quot;)",
                r#"<dataValidation type="list" sqref="A2:A5"><formula1>&quot;yes,a&quot;&quot;b&quot;</formula1></dataValidation>"#,
            ),
            (
                "of:cell-content-is-whole-number() and cell-content-is-between(1,[.B1]+5)",
                r#"<dataValidation type="whole" sqref="A2:A5"><formula1>1</formula1><formula2>B2+5</formula2></dataValidation>"#,
            ),
            (
                "of:cell-content-text-length()&lt;=5",
                r#"<dataValidation type="textLength" operator="lessThanOrEqual" sqref="A2:A5"><formula1>5</formula1></dataValidation>"#,
            ),
            (
                "of:cell-content-is-in-list([.$C$1:.$C$9])",
                r#"<dataValidation type="list" sqref="A2:A5"><formula1>$C$1:$C$9</formula1></dataValidation>"#,
            ),
        ] {
            assert_eq!(read(condition).as_deref(), Some(xml), "{condition}");
        }
        assert_eq!(read("of:cell-content-is-in-list(&quot;a,b&quot;)"), None);
        assert_eq!(read("nonsense"), None);
    }

    #[test]
    fn filters_are_excels() {
        let read = |inner: &str| {
            let node = node(&format!("<table:filter>{inner}</table:filter>"));
            filter("A1:C9", Some(&node))
        };
        let (xml, lost) = read(
            r#"<table:filter-and><table:filter-condition table:field-number="0" table:value="3" table:operator="&gt;"/><table:filter-condition table:field-number="0" table:value="14" table:operator="&lt;="/><table:filter-condition table:field-number="1" table:value="8" table:operator="top values"/></table:filter-and>"#,
        );
        assert!(!lost);
        assert_eq!(
            xml,
            r#"<autoFilter ref="A1:C9"><filterColumn colId="0"><customFilters and="1"><customFilter operator="greaterThan" val="3"/><customFilter operator="lessThanOrEqual" val="14"/></customFilters></filterColumn><filterColumn colId="1"><top10 val="8"/></filterColumn></autoFilter>"#
        );
        let (xml, lost) = read(
            r#"<table:filter-condition table:field-number="2" table:value="" table:operator="="><table:filter-set-item table:value="a"/><table:filter-set-item table:value=""/></table:filter-condition>"#,
        );
        assert!(!lost);
        assert!(
            xml.contains(
                r#"<filterColumn colId="2"><filters blank="1"><filter val="a"/></filters>"#
            ),
            "{xml}"
        );
        assert!(read(r#"<table:filter-condition table:field-number="0" table:value="a.*" table:operator="match"/>"#).1);
        // One within the other: a column of two values and another of one, or
        // of two comparisons.
        let ask = |field: u32, operator: &str, value: &str| {
            format!(
                r#"<table:filter-condition table:field-number="{field}" table:value="{value}" table:operator="{operator}"/>"#
            )
        };
        let any =
            |list: [String; 2]| format!("<table:filter-or>{}</table:filter-or>", list.concat());
        let all =
            |list: [String; 2]| format!("<table:filter-and>{}</table:filter-and>", list.concat());
        let list = any([ask(1, "=", "a"), ask(1, "=", "b")]);
        let (xml, lost) = read(&all([ask(0, "&gt;", "3"), list.clone()]));
        assert!(!lost);
        assert_eq!(
            xml,
            r#"<autoFilter ref="A1:C9"><filterColumn colId="0"><customFilters><customFilter operator="greaterThan" val="3"/></customFilters></filterColumn><filterColumn colId="1"><filters><filter val="a"/><filter val="b"/></filters></filterColumn></autoFilter>"#
        );
        let ends = any([ask(0, "&lt;", "2"), ask(0, "&gt;", "8")]);
        let (xml, lost) = read(&all([ends, list]));
        assert!(!lost);
        assert_eq!(xml.matches("<filterColumn ").count(), 2, "{xml}");
        assert!(xml.contains(r#"<customFilters><customFilter operator="lessThan" val="2"/>"#));
        // What Excel's filter cannot ask is told of, and nothing else asked.
        for inner in [
            any([ask(0, "=", "a"), ask(1, "=", "b")]),
            any([
                all([ask(0, "&gt;", "1"), ask(0, "&lt;", "3")]),
                ask(0, "=", "9"),
            ]),
        ] {
            assert!(read(&inner).1, "{inner}");
        }
    }
}
