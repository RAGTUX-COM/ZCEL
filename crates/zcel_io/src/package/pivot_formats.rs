//! A pivot table's formats (`formats`, `conditionalFormats` and
//! `chartFormats`), read into the book's [`PivotFormat`]s and written
//! back: as the file had them, each pivot area's references to items and
//! value fields renamed by where those are now, a button's area moved
//! with its field, and each conditional format pointing at the priority
//! its rule on the sheet is written with.

use std::collections::HashMap;

use zcel_core::{
    Book, PivotArea, PivotAreaKind, PivotAxis, PivotDim, PivotFormat, PivotFormatKind,
    PivotReference, PivotTable, SheetId, StylePatch,
};

use super::{Child, Doc, Tag, children, local, split_element};
use crate::charts::Node;

/// The value fields, as a pivot area's `reference` names them.
const VALUES: &str = "4294967294";

/// The element lists a definition keeps its formats in, and what each
/// of their elements is called.
const LISTS: [(&str, &str); 3] = [
    ("formats", "format"),
    ("conditionalFormats", "conditionalFormat"),
    ("chartFormats", "chartFormat"),
];

fn flag(node: &Node, key: &str, default: bool) -> bool {
    node.attr(key)
        .map_or(default, |v| !matches!(v, "0" | "false"))
}

/// A `pivotArea`, its items named from `items` (each field's `item`
/// elements by place: the value each names, if it names one).
fn read_area(node: &Node, items: &[Vec<Option<String>>]) -> Option<PivotArea> {
    let mut references = Vec::new();
    for reference in node
        .child("references")
        .into_iter()
        .flat_map(|r| r.all("reference"))
    {
        let field = reference.attr("field")?;
        let xs: Vec<usize> = reference
            .all("x")
            .map(|x| x.attr("v").map_or(Some(0), |v| v.parse().ok()))
            .collect::<Option<_>>()?;
        let (dim, names) = if field == VALUES || field == "-2" {
            (
                PivotDim::Values,
                xs.iter().map(ToString::to_string).collect(),
            )
        } else {
            let f: usize = field.parse().ok()?;
            let list = items.get(f)?;
            let names = xs
                .iter()
                .map(|x| list.get(*x).cloned().flatten())
                .collect::<Option<Vec<String>>>()?;
            (PivotDim::Field(f), names)
        };
        references.push(PivotReference {
            dim,
            items: names,
            subtotal: flag(reference, "defaultSubtotal", false),
        });
    }
    Some(PivotArea {
        kind: PivotAreaKind::from_file(node.attr("type").unwrap_or("normal")),
        data_only: flag(node, "dataOnly", true),
        label_only: flag(node, "labelOnly", false),
        grand_row: flag(node, "grandRow", false),
        grand_col: flag(node, "grandCol", false),
        field: node.attr("field").and_then(|f| f.parse().ok()),
        offset: node.attr("offset").map(str::to_owned),
        references,
    })
}

/// The formats of a table definition `def`, whose fields list their
/// items as `items` says, in a file whose differential formats are
/// `dxfs`. One whose area names what the table does not have is left
/// out (and so out of the file when the table is written afresh).
pub(super) fn read(
    def: &Node,
    items: &[Vec<Option<String>>],
    dxfs: &[StylePatch],
) -> Vec<PivotFormat> {
    let mut out = Vec::new();
    for (list, element) in LISTS {
        for (place, node) in def
            .child(list)
            .into_iter()
            .flat_map(|l| l.all(element))
            .enumerate()
        {
            let areas: Option<Vec<PivotArea>> = match element {
                "conditionalFormat" => node
                    .child("pivotAreas")
                    .into_iter()
                    .flat_map(|a| a.all("pivotArea"))
                    .map(|a| read_area(a, items))
                    .collect(),
                _ => node
                    .child("pivotArea")
                    .map(|a| read_area(a, items).map(|a| vec![a]))
                    .unwrap_or(Some(Vec::new())),
            };
            let Some(areas) = areas else {
                continue;
            };
            let kind = match element {
                "format" => PivotFormatKind::Cells(
                    node.attr("dxfId")
                        .and_then(|d| d.parse::<usize>().ok())
                        .and_then(|d| dxfs.get(d).copied())
                        .unwrap_or_default(),
                ),
                "conditionalFormat" => {
                    let Some(priority) = node.attr("priority").and_then(|p| p.parse().ok()) else {
                        continue;
                    };
                    PivotFormatKind::Conditional(priority)
                }
                _ => {
                    let number = |key| node.attr(key).and_then(|v| v.parse().ok());
                    let (Some(chart), Some(format)) = (number("chart"), number("format")) else {
                        continue;
                    };
                    PivotFormatKind::Chart {
                        chart,
                        format,
                        series: flag(node, "series", false),
                    }
                }
            };
            out.push(PivotFormat {
                kind,
                areas,
                place: Some(place),
            });
        }
    }
    out
}

/// The priority each of a sheet's pivot rules is written with (its
/// place among the rules a save writes, from one), by the id the table
/// names it by; and the priorities of those over no cells.
pub(super) fn written_priorities(book: &Book, sheet: SheetId) -> (HashMap<u32, u32>, Vec<u32>) {
    let mut out = HashMap::new();
    let mut empty = Vec::new();
    let written = book
        .conditional_rules(sheet)
        .iter()
        .filter(|r| !r.ranges.is_empty() || r.pivot.is_some());
    for (i, rule) in written.enumerate() {
        let priority = i as u32 + 1;
        if let Some(id) = rule.pivot {
            out.insert(id, priority);
            if rule.ranges.is_empty() {
                empty.push(priority);
            }
        }
    }
    (out, empty)
}

fn kind_list(kind: &PivotFormatKind) -> &'static str {
    match kind {
        PivotFormatKind::Cells(_) => "formats",
        PivotFormatKind::Conditional(_) => "conditionalFormats",
        PivotFormatKind::Chart { .. } => "chartFormats",
    }
}

/// `xml`, a `pivotArea` as the file had it, saying what `area` says as
/// `pivot` is now laid out, its fields listing their items as `items`
/// says (by field, the values in the order the written field lists
/// them). `None` when it names an item the field no longer lists.
fn area_xml(
    xml: &str,
    area: &PivotArea,
    pivot: &PivotTable,
    items: &dyn Fn(usize) -> Vec<String>,
) -> Option<String> {
    let (mut tag, _) = split_element(xml)?;
    if let Some(field) = area.field {
        // Where the field is now: fields taken away move later ones down.
        tag.set("field", field.to_string());
        match pivot.axis_of(field) {
            Some((axis, at)) => {
                let name = match axis {
                    PivotAxis::Rows => "axisRow",
                    PivotAxis::Cols => "axisCol",
                    PivotAxis::Page => "axisPage",
                };
                tag.set("axis", name);
                tag.set("fieldPosition", at.to_string());
            }
            None => {
                tag.remove("axis");
                tag.remove("fieldPosition");
            }
        }
    }
    match &area.offset {
        Some(offset) => tag.set("offset", offset.clone()),
        None => tag.remove("offset"),
    }
    let mut parts: Vec<String> = Vec::new();
    for part in children(xml) {
        if local(&part.name) != "references" {
            parts.push(part.xml);
            continue;
        }
        let (list_tag, _) = split_element(&part.xml)?;
        let theirs = children(&part.xml);
        let mut refs = Vec::new();
        for (reference, theirs) in area.references.iter().zip(&theirs) {
            let (mut t, _) = split_element(&theirs.xml)?;
            let xs: Vec<usize> = match reference.dim {
                PivotDim::Values => reference
                    .items
                    .iter()
                    .map(|i| i.parse().ok())
                    .collect::<Option<_>>()?,
                PivotDim::Field(f) => {
                    t.set("field", f.to_string());
                    let list = items(f);
                    reference
                        .items
                        .iter()
                        .map(|i| list.iter().position(|l| l == i))
                        .collect::<Option<_>>()?
                }
            };
            t.set("count", xs.len().to_string());
            let inner: String = xs.iter().map(|x| format!(r#"<x v="{x}"/>"#)).collect();
            refs.push(t.to_xml(&inner));
        }
        let mut list_tag = list_tag;
        list_tag.set("count", refs.len().to_string());
        parts.push(list_tag.to_xml(&refs.concat()));
    }
    Some(tag.to_xml(&parts.concat()))
}

/// The format lists of a definition for `pivot` as it is now, from the
/// file's own (`theirs`, the definition the table was read from): each
/// format the table keeps, as the file wrote it but for its areas
/// ([`area_xml`]) and, for a conditional format, the priority its rule is
/// written with (`priorities`; one whose rule is gone is left out). By
/// list name, empty lists left out.
pub(super) fn lists(
    pivot: &PivotTable,
    theirs: &Doc,
    items: &dyn Fn(usize) -> Vec<String>,
    priorities: &HashMap<u32, u32>,
) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for (list, element) in LISTS {
        let their_list = theirs.child(list);
        let their_elements: Vec<Child> = their_list
            .map(|l| children(&l.xml))
            .unwrap_or_default()
            .into_iter()
            .filter(|c| local(&c.name) == element)
            .collect();
        let mut written = Vec::new();
        let mut formats: Vec<&PivotFormat> = pivot
            .formats
            .iter()
            .filter(|f| kind_list(&f.kind) == list)
            .collect();
        // Those of each chart together, by their numbers.
        formats.sort_by_key(|f| match f.kind {
            PivotFormatKind::Chart { chart, format, .. } => (chart, format),
            _ => (0, 0),
        });
        for format in formats {
            let Some(theirs) = format.place.and_then(|p| their_elements.get(p)) else {
                written.extend(chart_format_xml(format, items));
                continue;
            };
            if let Some(xml) = format_xml(&theirs.xml, format, pivot, items, priorities) {
                written.push(xml);
            }
        }
        if written.is_empty() {
            continue;
        }
        let theirs = their_list.and_then(|l| split_element(&l.xml));
        let (mut tag, _) = theirs.unwrap_or((
            Tag {
                name: list.to_owned(),
                attrs: Vec::new(),
            },
            "",
        ));
        tag.set("count", written.len().to_string());
        out.push((list, tag.to_xml(&written.concat())));
    }
    out
}

/// The `chartFormat` of a series zcel first gave a chart, as Excel writes
/// one; `None` for a format of another kind, and for one naming an item
/// its field does not list.
fn chart_format_xml(format: &PivotFormat, items: &dyn Fn(usize) -> Vec<String>) -> Option<String> {
    let PivotFormatKind::Chart {
        chart,
        format: number,
        series,
    } = format.kind
    else {
        return None;
    };
    let references = &format.areas.first()?.references;
    let mut inner = String::new();
    for reference in references {
        let (field, xs) = match reference.dim {
            PivotDim::Values => (VALUES.to_owned(), reference.items.clone()),
            PivotDim::Field(f) => {
                let list = items(f);
                let place = |i: &String| Some(list.iter().position(|l| l == i)?.to_string());
                let xs = reference.items.iter().map(place).collect::<Option<_>>()?;
                (f.to_string(), xs)
            }
        };
        let list: String = xs.iter().map(|x| format!(r#"<x v="{x}"/>"#)).collect();
        inner += &format!(
            r#"<reference field="{field}" count="{}" selected="0">{list}</reference>"#,
            xs.len()
        );
    }
    let series = if series { r#" series="1""# } else { "" };
    Some(format!(
        r#"<chartFormat chart="{chart}" format="{number}"{series}><pivotArea type="data" outline="0" fieldPosition="0"><references count="{}">{inner}</references></pivotArea></chartFormat>"#,
        references.len()
    ))
}

/// The number a table gives its next chart (`chartFormat`): one more than
/// any it has, `None` with no chart.
pub(super) fn next_chart(pivot: &PivotTable) -> Option<u32> {
    let numbers = pivot.formats.iter().filter_map(|f| match f.kind {
        PivotFormatKind::Chart { chart, .. } => Some(chart.saturating_add(1)),
        _ => None,
    });
    numbers.max()
}

/// One format element (`xml`, as the file had it) saying what `format`
/// does now; `None` to leave it out.
fn format_xml(
    xml: &str,
    format: &PivotFormat,
    pivot: &PivotTable,
    items: &dyn Fn(usize) -> Vec<String>,
    priorities: &HashMap<u32, u32>,
) -> Option<String> {
    let (mut tag, _) = split_element(xml)?;
    if let PivotFormatKind::Conditional(id) = format.kind {
        tag.set("priority", priorities.get(&id)?.to_string());
    }
    let mut areas = format.areas.iter();
    let mut parts = Vec::new();
    for part in children(xml) {
        match local(&part.name) {
            "pivotArea" => parts.push(area_xml(&part.xml, areas.next()?, pivot, items)?),
            "pivotAreas" => {
                let (mut list_tag, _) = split_element(&part.xml)?;
                let mut written = Vec::new();
                for area in children(&part.xml) {
                    written.push(area_xml(&area.xml, areas.next()?, pivot, items)?);
                }
                list_tag.set("count", written.len().to_string());
                parts.push(list_tag.to_xml(&written.concat()));
            }
            _ => parts.push(part.xml),
        }
    }
    Some(tag.to_xml(&parts.concat()))
}

/// A definition kept as the file wrote it, its conditional formats
/// pointing at the priorities their rules are now written with, those
/// whose rules are gone left out. `None` when nothing changes.
pub(super) fn with_priorities(xml: &str, priorities: &HashMap<u32, u32>) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let at = doc
        .children
        .iter()
        .position(|c| local(&c.name) == "conditionalFormats")?;
    let list = &doc.children[at];
    let (mut tag, _) = split_element(&list.xml)?;
    let mut written = Vec::new();
    for cf in children(&list.xml) {
        let (mut t, inner) = split_element(&cf.xml)?;
        let Some(id) = t.get("priority").and_then(|p| p.parse::<u32>().ok()) else {
            continue;
        };
        let Some(now) = priorities.get(&id) else {
            continue;
        };
        t.set("priority", now.to_string());
        written.push(t.to_xml(inner));
    }
    let new = if written.is_empty() {
        None
    } else {
        tag.set("count", written.len().to_string());
        Some(tag.to_xml(&written.concat()))
    };
    match new {
        Some(new) if new == list.xml => return None,
        Some(new) => doc.children[at].xml = new,
        None => {
            doc.children.remove(at);
        }
    }
    Some(doc.to_xml())
}

/// A worksheet with `pivot="1"` on each conditional formatting whose
/// rules are pivot tables' (by their written `priorities`), those over no
/// cells (`empty`, written at A1) each in one of its own without a range,
/// as Excel writes them. `None` when nothing changes.
pub(super) fn sheet_with_pivot_rules(
    xml: &str,
    priorities: &[u32],
    empty: &[u32],
) -> Option<String> {
    if priorities.is_empty() {
        return None;
    }
    let mut doc = Doc::parse(xml)?;
    let mut changed = false;
    let mut out: Vec<Child> = Vec::new();
    for child in std::mem::take(&mut doc.children) {
        if local(&child.name) != "conditionalFormatting" {
            out.push(child);
            continue;
        }
        let priority = |rule: &Child| {
            Tag::parse(&rule.xml)
                .and_then(|t| t.get("priority"))
                .and_then(|p| p.parse::<u32>().ok())
        };
        let rules = children(&child.xml);
        let pivot = rules
            .iter()
            .any(|r| priority(r).is_some_and(|p| priorities.contains(&p)));
        if !pivot {
            out.push(child);
            continue;
        }
        let Some((mut tag, _)) = split_element(&child.xml) else {
            out.push(child);
            continue;
        };
        let (bare, kept): (Vec<Child>, Vec<Child>) = rules
            .into_iter()
            .partition(|r| priority(r).is_some_and(|p| empty.contains(&p)));
        if tag.get("pivot").is_none() {
            // Excel writes it first.
            tag.attrs.insert(0, ("pivot".to_owned(), "1".to_owned()));
        }
        if !kept.is_empty() {
            let inner: String = kept.iter().map(|r| r.xml.as_str()).collect();
            out.push(Child {
                name: child.name.clone(),
                xml: tag.to_xml(&inner),
            });
        }
        for rule in bare {
            out.push(Child {
                name: child.name.clone(),
                xml: format!(
                    r#"<conditionalFormatting pivot="1">{}</conditionalFormatting>"#,
                    rule.xml
                ),
            });
        }
        changed = true;
    }
    doc.children = out;
    changed.then(|| doc.to_xml())
}
