//! The sorting and filtering of a pivot table's fields in its part: each
//! field's `sortType` and `autoSortScope`, and the table's `filters`.
//!
//! A definition keeps what it says of them where the table's fields still
//! say the same; what changed is written as Excel writes it.

use std::collections::BTreeMap;

use zcel_core::{
    DynamicKind, PivotCompare, PivotLabelFilter, PivotLabelTest, PivotSort, PivotSortBy,
    PivotTable, PivotTopOf, PivotValueFilter, PivotValueTest,
};

use super::pivots::{TABLE_ORDER, escape, parsed, set_flag};
use super::{Child, Doc, Tag, children, local, merge_children, split_element};
use crate::charts::Node;

const X15_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
/// The extension of a filter by dates that says it is of whole days.
const WHOLE_DAY_EXT: &str = "{0605FD5F-26C8-4aeb-8148-2DB25E43C511}";

/// The number a pivot area's reference names the value fields by.
const VALUES: &str = "4294967294";

/// The name of the item at a place among those a field's `pivotField`
/// lists, with the field's name.
pub(super) type ItemAt<'a> = dyn Fn(usize, usize) -> Option<(String, String)> + 'a;

/// The ways a filter compares, as the end of its `type` has them: of
/// labels and values, and of dates.
const COMPARES: [(PivotCompare, &str, &str); 14] = [
    (PivotCompare::Equal, "Equal", "Equal"),
    (PivotCompare::NotEqual, "NotEqual", "NotEqual"),
    (PivotCompare::BeginsWith, "BeginsWith", ""),
    (PivotCompare::NotBeginsWith, "NotBeginsWith", ""),
    (PivotCompare::EndsWith, "EndsWith", ""),
    (PivotCompare::NotEndsWith, "NotEndsWith", ""),
    (PivotCompare::Contains, "Contains", ""),
    (PivotCompare::NotContains, "NotContains", ""),
    (PivotCompare::Greater, "GreaterThan", "NewerThan"),
    (
        PivotCompare::GreaterOrEqual,
        "GreaterThanOrEqual",
        "NewerThanOrEqual",
    ),
    (PivotCompare::Less, "LessThan", "OlderThan"),
    (
        PivotCompare::LessOrEqual,
        "LessThanOrEqual",
        "OlderThanOrEqual",
    ),
    (PivotCompare::Between, "Between", "Between"),
    (PivotCompare::NotBetween, "NotBetween", "NotBetween"),
];

/// How a `pivotField` is sorted; `item_at` names the items of the line it
/// may be sorted by.
pub(super) fn read_sort(field: &Node, item_at: &ItemAt) -> Option<PivotSort> {
    let descending = match field.attr("sortType")? {
        "ascending" => false,
        "descending" => true,
        _ => return None,
    };
    let by = field
        .at(&["autoSortScope", "pivotArea", "references"])
        .map(|references| {
            let mut by = PivotSortBy {
                data: 0,
                line: Vec::new(),
            };
            for reference in references.all("reference") {
                let place = reference
                    .child("x")
                    .and_then(|x| x.attr("v")?.parse::<usize>().ok());
                match (reference.attr("field"), place) {
                    (Some(VALUES), Some(place)) => by.data = place,
                    (Some(field), Some(place)) => by
                        .line
                        .extend(field.parse().ok().and_then(|f| item_at(f, place))),
                    _ => {}
                }
            }
            by
        });
    Some(PivotSort { descending, by })
}

/// Gives the fields of `pivot` the filters its definition lists, and says
/// whether zcel knows them all.
pub(super) fn read_filters(def: &Node, pivot: &mut PivotTable) -> bool {
    let mut all = true;
    let listed = def.child("filters").into_iter();
    // Label filters come before those by values, and each kind in the
    // order they are worked out in.
    for (at, filter) in listed.flat_map(|f| f.all("filter")).enumerate() {
        let turn = filter
            .attr("id")
            .and_then(|id| id.parse().ok())
            .unwrap_or(at as u32 + 1);
        let field = filter
            .attr("fld")
            .and_then(|f| f.parse::<usize>().ok())
            .and_then(|f| pivot.fields.get_mut(f));
        match (
            field,
            filter.attr("type").and_then(|t| read_test(t, filter)),
        ) {
            (Some(field), Some(Test::Label(test))) => {
                field.label_filter = Some(PivotLabelFilter { test, turn });
            }
            (Some(field), Some(Test::Value(test))) => {
                let data = filter
                    .attr("iMeasureFld")
                    .and_then(|d| d.parse().ok())
                    .unwrap_or(0);
                field.value_filter = Some(PivotValueFilter { data, test, turn });
            }
            _ => all = false,
        }
    }
    all
}

enum Test {
    Label(PivotLabelTest),
    Value(PivotValueTest),
}

/// What a `filter` of type `kind` lets through.
fn read_test(kind: &str, filter: &Node) -> Option<Test> {
    let column = filter.at(&["autoFilter", "filterColumn"]);
    let bound = |at: usize| -> Option<&str> {
        let column = column?;
        let listed = column
            .child("customFilters")
            .into_iter()
            .flat_map(|c| c.all("customFilter"));
        let one = column
            .child("filters")
            .into_iter()
            .flat_map(|c| c.all("filter"));
        listed.chain(one).nth(at)?.attr("val")
    };
    let number = |at: usize| bound(at).and_then(|v| v.parse::<f64>().ok());
    let of = match kind {
        "count" => Some(PivotTopOf::Items),
        "percent" => Some(PivotTopOf::Percent),
        "sum" => Some(PivotTopOf::Sum),
        _ => None,
    };
    if let Some(of) = of {
        let top = column?.child("top10")?;
        return Some(Test::Value(PivotValueTest::Top {
            top: !matches!(top.attr("top"), Some("0" | "false")),
            of,
            count: top.attr("val")?.parse().ok()?,
        }));
    }
    let compared = |ending: &str, dates: bool| {
        COMPARES
            .iter()
            .find(|(_, value, date)| ending == if dates { *date } else { *value })
            .map(|(compare, _, _)| *compare)
    };
    if let Some(compare) = kind
        .strip_prefix("caption")
        .and_then(|ending| compared(ending, false))
    {
        let text = |key: &str, at: usize| {
            let text = filter.attr(key).or_else(|| bound(at));
            text.unwrap_or_default().to_owned()
        };
        let high = if compare.takes_two() {
            text("stringValue2", 1)
        } else {
            String::new()
        };
        return Some(Test::Label(PivotLabelTest::Text {
            compare,
            value: text("stringValue1", 0),
            high,
        }));
    }
    if let Some(compare) = kind
        .strip_prefix("value")
        .and_then(|ending| compared(ending, false))
        .filter(|c| !c.is_text())
    {
        return Some(Test::Value(PivotValueTest::Compare {
            compare,
            value: number(0)?,
            high: number(1).unwrap_or(0.),
        }));
    }
    if let Some(compare) = kind
        .strip_prefix("date")
        .filter(|ending| !ending.is_empty())
        .and_then(|ending| compared(ending, true))
    {
        return Some(Test::Label(PivotLabelTest::Date {
            compare,
            value: number(0)?,
            high: number(1).unwrap_or(0.),
        }));
    }
    DynamicKind::from_name(kind)
        .filter(|k| k.is_date())
        .map(|k| Test::Label(PivotLabelTest::Period(k)))
}

/// The test of a timeline's own filter (`timelinePivotFilter`) of type
/// `kind`, which has the elements a table's does.
pub(super) fn date_test(kind: &str, filter: &Node) -> Option<PivotLabelTest> {
    match read_test(kind, filter)? {
        Test::Label(test) if test.is_of_dates() => Some(test),
        _ => None,
    }
}

/// A run of days or none.
type Days = Option<(f64, f64)>;

/// The type of a filter by dates, what its column holds, and the days it
/// lets through where they are one run: as `test` has them, or for a
/// period the first and the one after the last, as 1900 serials.
pub(super) fn date_test_parts(test: &PivotLabelTest, today: f64) -> Option<(String, String, Days)> {
    match test {
        PivotLabelTest::Text { .. } => None,
        PivotLabelTest::Date {
            compare,
            value,
            high,
        } => {
            let (_, _, ending) = COMPARES.iter().find(|(c, _, _)| c == compare)?;
            let run = match compare {
                PivotCompare::Between => Some((*value, *high)),
                PivotCompare::Equal => Some((*value, *value)),
                _ => None,
            };
            let column = conditions(*compare, &value.to_string(), &high.to_string());
            Some((format!("date{ending}"), column, run))
        }
        PivotLabelTest::Period(kind) => {
            let (name, run) = (kind.name(), kind.period(today));
            let days = run.map_or_else(String::new, |(from, to)| {
                format!(r#" val="{from}" maxVal="{to}""#)
            });
            let column = format!(r#"<dynamicFilter type="{name}"{days}/>"#);
            Some((name.to_string(), column, run))
        }
    }
}

/// The conditions of a comparison with the bounds `low` and `high`, as a
/// filter's column has them.
fn conditions(compare: PivotCompare, low: &str, high: &str) -> String {
    let one = |operator: &str, val: &str| {
        let operator = if operator.is_empty() {
            String::new()
        } else {
            format!(r#" operator="{operator}""#)
        };
        format!(r#"<customFilter{operator} val="{}"/>"#, escape(val))
    };
    let (and, inner) = match compare {
        PivotCompare::Equal => ("", one("", low)),
        PivotCompare::NotEqual => ("", one("notEqual", low)),
        PivotCompare::BeginsWith => ("", one("", &format!("{low}*"))),
        PivotCompare::NotBeginsWith => ("", one("notEqual", &format!("{low}*"))),
        PivotCompare::EndsWith => ("", one("", &format!("*{low}"))),
        PivotCompare::NotEndsWith => ("", one("notEqual", &format!("*{low}"))),
        PivotCompare::Contains => ("", one("", &format!("*{low}*"))),
        PivotCompare::NotContains => ("", one("notEqual", &format!("*{low}*"))),
        PivotCompare::Greater => ("", one("greaterThan", low)),
        PivotCompare::GreaterOrEqual => ("", one("greaterThanOrEqual", low)),
        PivotCompare::Less => ("", one("lessThan", low)),
        PivotCompare::LessOrEqual => ("", one("lessThanOrEqual", low)),
        PivotCompare::Between => (
            r#" and="1""#,
            one("greaterThanOrEqual", low) + &one("lessThanOrEqual", high),
        ),
        PivotCompare::NotBetween => ("", one("lessThan", low) + &one("greaterThan", high)),
    };
    format!("<customFilters{and}>{inner}</customFilters>")
}

/// A `filter` on field `field`: its type, its other attributes and what
/// its column holds.
fn filter_xml(field: usize, kind: &str, turn: u32, attrs: &str, column: &str) -> String {
    format!(
        r#"<filter fld="{field}" type="{kind}" evalOrder="-1" id="{turn}"{attrs}><autoFilter ref="A1"><filterColumn colId="0">{column}</filterColumn></autoFilter></filter>"#
    )
}

/// `timeline` is the name of the timeline of the field, which Excel writes
/// with the filter.
fn label_xml(
    field: usize,
    filter: &PivotLabelFilter,
    today: f64,
    timeline: Option<&str>,
) -> String {
    let ending = |compare: PivotCompare| {
        COMPARES
            .iter()
            .find(|(c, _, _)| *c == compare)
            .map_or(("", ""), |(_, value, date)| (*value, *date))
    };
    match &filter.test {
        PivotLabelTest::Text {
            compare,
            value,
            high,
        } => {
            let mut attrs = format!(r#" stringValue1="{}""#, escape(value));
            if compare.takes_two() {
                attrs.push_str(&format!(r#" stringValue2="{}""#, escape(high)));
            }
            // An exact label is listed as one picked by hand would be.
            let column = if *compare == PivotCompare::Equal {
                format!(r#"<filters><filter val="{}"/></filters>"#, escape(value))
            } else {
                conditions(*compare, value, high)
            };
            let kind = format!("caption{}", ending(*compare).0);
            filter_xml(field, &kind, filter.turn, &attrs, &column)
        }
        test => {
            let (kind, column, _) = date_test_parts(test, today).unwrap_or_default();
            let Some(timeline) = timeline else {
                return filter_xml(field, &kind, filter.turn, "", &column);
            };
            // With a timeline the days it names are whole ones.
            let name = format!(r#" name="{}""#, escape(timeline));
            let whole = format!(
                r#"<extLst><ext uri="{WHOLE_DAY_EXT}" xmlns:x15="{X15_NS}"><x15:pivotFilter useWholeDay="1"/></ext></extLst></filter>"#
            );
            filter_xml(field, &kind, filter.turn, &name, &column).replace("</filter>", &whole)
        }
    }
}

fn value_xml(field: usize, filter: &PivotValueFilter) -> String {
    let attrs = format!(r#" iMeasureFld="{}""#, filter.data);
    match filter.test {
        PivotValueTest::Compare {
            compare,
            value,
            high,
        } => {
            let ending = COMPARES.iter().find(|(c, _, _)| *c == compare);
            filter_xml(
                field,
                &format!("value{}", ending.map_or("Equal", |(_, value, _)| *value)),
                filter.turn,
                &attrs,
                &conditions(compare, &value.to_string(), &high.to_string()),
            )
        }
        PivotValueTest::Top { top, of, count } => {
            let (kind, percent) = match of {
                PivotTopOf::Items => ("count", ""),
                PivotTopOf::Percent => ("percent", r#" percent="1""#),
                PivotTopOf::Sum => ("sum", ""),
            };
            let bottom = if top { "" } else { r#" top="0""# };
            let column = format!(r#"<top10{bottom}{percent} val="{count}" filterVal="{count}"/>"#);
            filter_xml(field, kind, filter.turn, &attrs, &column)
        }
    }
}

/// The `filters` of a table, none when it has none; `timelines` are the
/// names of the timelines of its fields.
fn filters_xml(pivot: &PivotTable, today: f64, timelines: &[(usize, String)]) -> Option<String> {
    let timeline = |field: usize| {
        let mut all = timelines.iter();
        all.find(|(f, _)| *f == field)
            .map(|(_, name)| name.as_str())
    };
    let fields = || pivot.fields.iter().enumerate();
    let mut labels: Vec<_> = fields()
        .filter_map(|(at, f)| Some((at, f.label_filter.as_ref()?)))
        .collect();
    labels.sort_by_key(|(_, f)| f.turn);
    let mut values: Vec<_> = fields()
        .filter_map(|(at, f)| Some((at, f.value_filter.as_ref()?)))
        .collect();
    values.sort_by_key(|(_, f)| f.turn);
    let count = labels.len() + values.len();
    let inner: String = labels
        .into_iter()
        .map(|(at, f)| label_xml(at, f, today, timeline(at)))
        .chain(values.into_iter().map(|(at, f)| value_xml(at, f)))
        .collect();
    (count > 0).then(|| format!(r#"<filters count="{count}">{inner}</filters>"#))
}

/// The `autoSortScope` of a field sorted by values; `place` says where an
/// item is among those the field of that name lists.
fn scope_xml(by: &PivotSortBy, place: &impl Fn(&str, &str) -> Option<(usize, usize)>) -> String {
    let reference = |field: &str, at: usize| {
        format!(r#"<reference field="{field}" count="1" selected="0"><x v="{at}"/></reference>"#)
    };
    let mut references = vec![reference(VALUES, by.data)];
    for (field, item) in &by.line {
        if let Some((field, at)) = place(field, item) {
            references.push(reference(&field.to_string(), at));
        }
    }
    format!(
        r#"<autoSortScope><pivotArea dataOnly="0" outline="0" fieldPosition="0"><references count="{}">{}</references></pivotArea></autoSortScope>"#,
        references.len(),
        references.concat()
    )
}

/// A table definition with its fields sorted and filtered as `pivot` has
/// them, `None` where it says so already (or cannot be read). `lists` are
/// the values the cache lists for each field, which its items name;
/// `today` is a 1900 serial.
pub(super) fn with_sorting(
    xml: &str,
    pivot: &PivotTable,
    lists: &dyn Fn(usize) -> Vec<String>,
    today: f64,
    timelines: &[(usize, String)],
) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let node = parsed(xml)?;
    let def = node.child("pivotTableDefinition")?;
    let mut read = pivot.clone();
    for field in &mut read.fields {
        (field.label_filter, field.value_filter) = (None, None);
    }
    // What the definition cannot say otherwise stays as it is.
    let known = read_filters(def, &mut read);
    let nodes: Vec<&Node> = def
        .child("pivotFields")
        .into_iter()
        .flat_map(|f| f.all("pivotField"))
        .collect();
    // The items each field lists, by place.
    let items = |field: usize| -> Vec<Option<String>> {
        let list = lists(field);
        nodes
            .get(field)
            .and_then(|n| n.child("items"))
            .into_iter()
            .flat_map(|i| i.all("item"))
            .map(|i| list.get(i.attr("x")?.parse::<usize>().ok()?).cloned())
            .collect()
    };
    let item_at = |field: usize, at: usize| {
        let name = pivot.fields.get(field)?.name.clone();
        Some((name, items(field).get(at)?.clone()?))
    };
    let place = |name: &str, item: &str| {
        let field = pivot.fields.iter().position(|f| f.name == name)?;
        let at = items(field)
            .iter()
            .position(|i| i.as_deref() == Some(item))?;
        Some((field, at))
    };
    let mut changed = false;
    for child in &mut doc.children {
        if local(&child.name) != "pivotFields" {
            continue;
        }
        let (list_tag, _) = split_element(&child.xml)?;
        let fields: Vec<String> = children(&child.xml)
            .into_iter()
            .enumerate()
            .map(|(at, part)| {
                let (Some(field), Some(node)) = (pivot.fields.get(at), nodes.get(at)) else {
                    return Some(part.xml);
                };
                let sorted = read_sort(node, &item_at) == field.sort;
                let (mut tag, inner) = split_element(&part.xml)?;
                let by_value = field.value_filter.is_some();
                let marked = matches!(node.attr("measureFilter"), Some("1" | "true"));
                if sorted && (by_value == marked || !known) {
                    return Some(part.xml);
                }
                changed = true;
                set_flag(&mut tag, "measureFilter", by_value, false);
                if sorted {
                    super::pivots::in_field_order(&mut tag);
                    return Some(tag.to_xml(inner));
                }
                match &field.sort {
                    Some(sort) => tag.set(
                        "sortType",
                        if sort.descending {
                            "descending"
                        } else {
                            "ascending"
                        },
                    ),
                    None => tag.remove("sortType"),
                }
                let mut parts: Vec<String> = children(&part.xml)
                    .into_iter()
                    .filter(|c| local(&c.name) != "autoSortScope")
                    .map(|c| c.xml)
                    .collect();
                if let Some(by) = field.sort.as_ref().and_then(|s| s.by.as_ref()) {
                    // After the items, before the extensions.
                    let after = parts
                        .iter()
                        .position(|p| Tag::parse(p).is_some_and(|t| local(&t.name) == "extLst"))
                        .unwrap_or(parts.len());
                    parts.insert(after, scope_xml(by, &place));
                }
                super::pivots::in_field_order(&mut tag);
                Some(tag.to_xml(&parts.concat()))
            })
            .collect::<Option<_>>()?;
        if changed {
            child.xml = list_tag.to_xml(&fields.concat());
        }
    }
    // A table that never said allows several filters on a field.
    let several = !matches!(def.attr("multipleFieldFilters"), Some("0" | "false"));
    if several != pivot.several_filters {
        changed = true;
        set_flag(
            &mut doc.root,
            "multipleFieldFilters",
            pivot.several_filters,
            true,
        );
    }
    let same = read
        .fields
        .iter()
        .zip(&pivot.fields)
        .all(|(a, b)| a.label_filter == b.label_filter && a.value_filter == b.value_filter);
    if known && !same {
        changed = true;
        let filters: Vec<String> = filters_xml(pivot, today, timelines).into_iter().collect();
        let replace = BTreeMap::from([("filters", filters)]);
        doc.children = merge_children(&doc.children, &replace, TABLE_ORDER)
            .into_iter()
            .map(|xml| Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            })
            .collect();
    }
    changed.then(|| doc.to_xml())
}
