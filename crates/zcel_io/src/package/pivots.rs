//! Pivot tables in the package: reading each table part with its cache's
//! definition into the book, and writing back what zcel changed.
//!
//! A table the book did not touch keeps its parts byte for byte. One zcel
//! refreshed or moved has its location and source rewritten in place and
//! its cache marked to refresh when the file is opened, so that Excel
//! rebuilds its own records of the table from the data rather than trust
//! ones that are behind. One whose fields zcel rearranged, or made, is
//! written as a definition with just the layout in it, marked the same
//! way, which Excel fills in on opening.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use zip::ZipArchive;

use zcel_core::{
    Aggregate, Book, DataField, PivotDim, PivotField, PivotLine, PivotSource, PivotStyleInfo,
    PivotTable, SheetId,
};

use super::{
    CONTENT_TYPES, Child, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_ORDER, WORKBOOK_RELS, children,
    escape, local, malformed, merge_children, rels_part, required, rewrite_zip, sheet_entries,
    split_element, text, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::charts::Node;

const TABLE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable";
const CACHE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition";
const TABLE_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const CACHE_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
/// The extension of a `pivotField` holding Excel 2010's settings.
const FIELD_EXT: &str = "{2946ED86-A175-432a-8AC1-64E0C546D7DE}";

fn dir_of(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Every pivot table in the package on a sheet `sheet_named` knows.
/// `None` if the package cannot be read.
pub(crate) fn read(
    archive: &Archive,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<Vec<PivotTable>> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let mut out = Vec::new();
    for sheet in sheet_entries(&workbook, &rels) {
        let Some(id) = sheet_named(&sheet.name) else {
            continue;
        };
        let Some(sheet_rels) = archive
            .read_entry(&rels_part(&sheet.part))
            .and_then(|x| Rels::parse(&x))
        else {
            continue;
        };
        for rel in sheet_rels.all() {
            if !rel.kind.ends_with("/pivotTable") || rel.external {
                continue;
            }
            let part = rel.part(dir_of(&sheet.part));
            let cache_part = archive
                .read_entry(&rels_part(&part))
                .and_then(|x| Rels::parse(&x))
                .and_then(|r| {
                    r.all()
                        .into_iter()
                        .find(|r| r.kind.ends_with("/pivotCacheDefinition"))
                })
                .map(|r| r.part(dir_of(&part)));
            let cache = cache_part.as_ref().and_then(|p| archive.read_entry(p));
            if let Some(mut pivot) = archive
                .read_entry(&part)
                .and_then(|xml| read_table(&xml, cache.as_deref(), id))
            {
                pivot.part = Some(part);
                pivot.cache_part = cache_part;
                out.push(pivot);
            }
        }
    }
    Some(out)
}

fn flag(node: &Node, key: &str, default: bool) -> bool {
    node.attr(key)
        .map_or(default, |v| !matches!(v, "0" | "false"))
}

/// Whether a `pivotField` repeats its labels ("Repeat All Item Labels"),
/// which Excel 2010 keeps in an extension; `None` if it does not say.
fn fill_down(field: &Node) -> Option<bool> {
    field
        .child("extLst")?
        .all("ext")
        .filter(|e| e.attr("uri") == Some(FIELD_EXT))
        .find_map(|e| e.child("pivotField"))?
        .attr("fillDownLabels")
        .map(|v| !matches!(v, "0" | "false"))
}

/// What each `i` of a `rowItems` or `colItems` is: an item at the level
/// its `r` (the levels it shares with the line before) and its `x`s come
/// to, a subtotal or blank line at the level of `r`, or the grand total.
fn line_kinds(items: Option<&Node>) -> Vec<PivotLine> {
    items
        .into_iter()
        .flat_map(|items| items.all("i"))
        .map(|i| {
            let from = i.attr("r").and_then(|r| r.parse::<u8>().ok()).unwrap_or(0);
            match i.attr("t") {
                Some("grand") => PivotLine::Grand,
                Some("blank") => PivotLine::Blank { level: from },
                Some("default" | "sum" | "count" | "avg" | "max" | "min") => {
                    PivotLine::Subtotal { level: from }
                }
                _ => PivotLine::Item {
                    level: from + (i.all("x").count() as u8).saturating_sub(1),
                },
            }
        })
        .collect()
}

/// A pivot table on `sheet` from its part and its cache's definition.
fn read_table(xml: &str, cache: Option<&str>, sheet: SheetId) -> Option<PivotTable> {
    let root = Node::parse(xml)?;
    let def = root.child("pivotTableDefinition")?;
    let location = def.child("location")?;
    let range = super::parse_range(location.attr("ref")?)?;
    let mut pivot = PivotTable::new(def.attr("name")?, sheet, range.start);
    pivot.range = range;
    pivot.header_rows = location
        .attr("firstDataRow")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    pivot.label_cols = location
        .attr("firstDataCol")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    pivot.page_rows = location
        .attr("rowPageCount")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    pivot.row_grand_totals = flag(def, "rowGrandTotals", true);
    pivot.col_grand_totals = flag(def, "colGrandTotals", true);
    pivot.compact = flag(def, "compact", true);
    pivot.outline = flag(def, "outline", false);
    pivot.compact_data = flag(def, "compactData", true);
    pivot.outline_data = flag(def, "outlineData", false);
    // The classic layout puts drop zones in the grid and heads it
    // differently, which zcel does not lay out.
    if flag(def, "gridDropZones", false) {
        pivot.unsupported = Some("it is in the classic layout");
    }
    // What new fields would repeat, for a field that does not say.
    let fill_down_default = def
        .at(&["extLst"])
        .into_iter()
        .flat_map(|e| e.all("ext"))
        .filter_map(|e| e.child("pivotTableDefinition"))
        .any(|d| flag(d, "fillDownLabelsDefault", false));

    // The cache: where the records come from, and each field's name and
    // the values it has taken.
    let cache = cache.and_then(Node::parse);
    let cache = cache.as_ref().and_then(|c| c.child("pivotCacheDefinition"));
    let mut shared: Vec<Vec<String>> = Vec::new();
    if let Some(cache) = cache {
        if let Some(source) = cache.at(&["cacheSource", "worksheetSource"]) {
            pivot.source = PivotSource {
                sheet: source.attr("sheet").map(str::to_owned),
                range: source.attr("ref").and_then(super::parse_range),
                name: source.attr("name").map(str::to_owned),
            };
        }
        for field in cache
            .child("cacheFields")
            .into_iter()
            .flat_map(|f| f.all("cacheField"))
        {
            pivot.fields.push(PivotField {
                name: field.attr("name").unwrap_or_default().to_owned(),
                subtotal: true,
                ..PivotField::default()
            });
            // A field worked out from others, or grouped, is beyond a
            // refresh here.
            if field.attr("formula").is_some() || field.child("fieldGroup").is_some() {
                pivot.unsupported = Some("it has calculated or grouped fields");
            }
            shared.push(
                field
                    .child("sharedItems")
                    .map(|items| {
                        items
                            .children
                            .iter()
                            .map(|item| match (item.name.as_str(), item.attr("v")) {
                                ("m", _) | (_, None) => "(blank)".to_owned(),
                                ("n", Some(v)) => v
                                    .parse::<f64>()
                                    .map_or_else(|_| v.to_owned(), zcel_core::format_general),
                                ("b", Some(v)) => if matches!(v, "1" | "true") {
                                    "TRUE"
                                } else {
                                    "FALSE"
                                }
                                .to_owned(),
                                (_, Some(v)) => v.to_owned(),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            );
            if let (Some(target), Some(list)) = (pivot.fields.last_mut(), shared.last()) {
                target.cache_items.clone_from(list);
            }
        }
        if cache
            .child("cacheSource")
            .and_then(|s| s.attr("type"))
            .is_some_and(|t| t != "worksheet")
        {
            pivot.unsupported = Some("its data comes from outside the workbook");
        }
    }
    // The table's own word on each field: the order of its items, the
    // hidden ones, whether it shows subtotals and in which form.
    for (index, field) in def
        .child("pivotFields")
        .into_iter()
        .flat_map(|f| f.all("pivotField"))
        .enumerate()
    {
        if index >= pivot.fields.len() {
            pivot.fields.push(PivotField::default());
            shared.push(Vec::new());
        }
        let target = &mut pivot.fields[index];
        target.subtotal = flag(field, "defaultSubtotal", true);
        target.outline = flag(field, "outline", true);
        target.compact = flag(field, "compact", true);
        target.subtotal_top = flag(field, "subtotalTop", true);
        target.blank_row = flag(field, "insertBlankRow", false);
        target.repeat_labels = fill_down(field).unwrap_or(fill_down_default);
        target.show_all = flag(field, "showAll", true);
        if let Some(name) = field.attr("name") {
            target.name = name.to_owned();
        }
        for item in field.child("items").into_iter().flat_map(|i| i.all("item")) {
            let Some(text) = item
                .attr("x")
                .and_then(|x| x.parse::<usize>().ok())
                .and_then(|x| shared[index].get(x))
            else {
                continue;
            };
            target.items.push(text.clone());
            if flag(item, "h", false) {
                target.hidden.push(text.clone());
            }
        }
        // A field not on an axis still knows its values.
        if target.items.is_empty() {
            target.items = shared[index].clone();
        }
    }
    let on_axis = |name: &str| -> Vec<i64> {
        def.child(name)
            .into_iter()
            .flat_map(|f| f.all("field"))
            .filter_map(|f| f.attr("x")?.parse().ok())
            .collect()
    };
    let fields = |axis: &[i64]| -> Vec<usize> {
        axis.iter()
            .filter(|x| **x >= 0)
            .map(|x| *x as usize)
            .collect()
    };
    // What each line and column of the body is, for the style.
    pivot.lines = line_kinds(def.child("rowItems"));
    pivot.columns = line_kinds(def.child("colItems"));
    let (rows, cols) = (on_axis("rowFields"), on_axis("colFields"));
    // The values as a field of their own (`x="-2"`): down the side or
    // across the top, at their place among the fields there.
    pivot.data_on_rows = flag(def, "dataOnRows", false) || rows.contains(&-2);
    let values_at = |axis: &[i64]| axis.iter().position(|x| *x == -2);
    pivot.data_position = if pivot.data_on_rows {
        values_at(&rows)
    } else {
        values_at(&cols)
    }
    .or_else(|| def.attr("dataPosition")?.parse().ok());
    pivot.rows = fields(&rows);
    pivot.cols = fields(&cols);
    // At the end is where the values go when nothing says.
    let placed = if pivot.data_on_rows {
        &pivot.rows
    } else {
        &pivot.cols
    };
    if pivot.data_position == Some(placed.len()) {
        pivot.data_position = None;
    }
    for page in def
        .child("pageFields")
        .into_iter()
        .flat_map(|f| f.all("pageField"))
    {
        let Some(field) = page.attr("fld").and_then(|f| f.parse::<usize>().ok()) else {
            continue;
        };
        let item = page
            .attr("item")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| pivot.fields.get(field)?.items.get(i).cloned());
        pivot.filters.push((field, item));
    }
    for data in def
        .child("dataFields")
        .into_iter()
        .flat_map(|f| f.all("dataField"))
    {
        let Some(field) = data.attr("fld").and_then(|f| f.parse::<usize>().ok()) else {
            continue;
        };
        if data.attr("showDataAs").is_some_and(|s| s != "normal") {
            pivot.unsupported = Some("a value is shown as a share or a difference");
        }
        let function = data
            .attr("subtotal")
            .map_or(Some(Aggregate::Sum), Aggregate::from_file)?;
        pivot.data.push(DataField {
            field,
            name: data.attr("name").unwrap_or_default().to_owned(),
            function,
        });
    }
    if let Some(style) = def.child("pivotTableStyleInfo") {
        pivot.style = PivotStyleInfo {
            name: style.attr("name").map(str::to_owned),
            row_headers: flag(style, "showRowHeaders", false),
            col_headers: flag(style, "showColHeaders", false),
            row_stripes: flag(style, "showRowStripes", false),
            col_stripes: flag(style, "showColStripes", false),
            last_column: flag(style, "showLastColumn", false),
        };
    } else {
        pivot.style = PivotStyleInfo::default();
    }
    Some(pivot)
}

// ---- Writing -----------------------------------------------------------

/// The item the filter on field `index` lets through, if it is set to one.
fn page_item(pivot: &PivotTable, index: usize) -> Option<&str> {
    pivot
        .filters
        .iter()
        .find(|(f, _)| *f == index)
        .and_then(|(_, item)| item.as_deref())
}

/// The values the cache lists for field `index`, as the save will have
/// them: the file's own, then those a filter set to an item needs that
/// they lack. A field the file's cache lists no values for (a column of
/// numbers no table has used as a field) gets none: its records hold
/// their values, not where they are in a list. `fresh` for a cache zcel
/// writes whole.
fn cache_list(pivot: &PivotTable, index: usize, fresh: bool) -> Vec<String> {
    let field = &pivot.fields[index];
    let mut list = field.cache_items.clone();
    if let Some(item) = page_item(pivot, index)
        && (fresh || !list.is_empty())
    {
        for value in field.items.iter().map(String::as_str).chain([item]) {
            if !list.iter().any(|l| l == value) {
                list.push(value.to_owned());
            }
        }
    }
    list
}

/// The items of a filter's field set to `item`, to write in its
/// `pivotField` as `x`s into `list`, and where `item` is among them; `None`
/// if `list` cannot name them all.
fn page_items(field: &PivotField, item: &str, list: &[String]) -> Option<(Vec<usize>, usize)> {
    let mut items = field.items.clone();
    if !items.iter().any(|i| i == item) {
        items.push(item.to_owned());
    }
    let xs = items
        .iter()
        .map(|i| list.iter().position(|l| l == i))
        .collect::<Option<Vec<usize>>>()?;
    let at = items.iter().position(|i| i == item)?;
    Some((xs, at))
}

/// The `x` attribute of a field on an axis: the values are `-2`.
fn dim_x(dim: PivotDim) -> i64 {
    match dim {
        PivotDim::Field(f) => f as i64,
        PivotDim::Values => -2,
    }
}

/// The definition of a pivot table with just its layout, for Excel to
/// fill in when it refreshes on opening the file. `fresh` when zcel
/// writes its cache whole.
fn table_xml(pivot: &PivotTable, cache_id: u32, fresh: bool) -> String {
    // Which item each filter lets through, by where it is among its
    // field's items.
    let mut page_at: HashMap<usize, usize> = HashMap::new();
    let mut fields = String::new();
    for (index, _) in pivot.fields.iter().enumerate() {
        let axis = if pivot.rows.contains(&index) {
            Some("axisRow")
        } else if pivot.cols.contains(&index) {
            Some("axisCol")
        } else if pivot.filters.iter().any(|(f, _)| *f == index) {
            Some("axisPage")
        } else {
            None
        };
        let data = pivot.data.iter().any(|d| d.field == index);
        let mut attrs = String::new();
        if let Some(axis) = axis {
            attrs.push_str(&format!(r#" axis="{axis}""#));
        }
        if data {
            attrs.push_str(r#" dataField="1""#);
        }
        let field = &pivot.fields[index];
        for (key, value, default) in field_flags(field) {
            if value != default {
                attrs.push_str(&format!(r#" {key}="{}""#, u8::from(value)));
            }
        }
        let mut inner = String::new();
        // A filter set to an item lists its field's items, to name it
        // by; and a field's subtotal is an item of its own.
        let mut items: Vec<String> = page_item(pivot, index)
            .and_then(|item| page_items(field, item, &cache_list(pivot, index, fresh)))
            .map(|(xs, at)| {
                page_at.insert(index, at);
                xs.iter().map(|x| format!(r#"<item x="{x}"/>"#)).collect()
            })
            .unwrap_or_default();
        if axis.is_some() && field.subtotal {
            items.push(r#"<item t="default"/>"#.to_owned());
        }
        if !items.is_empty() {
            inner.push_str(&format!(
                r#"<items count="{}">{}</items>"#,
                items.len(),
                items.concat()
            ));
        }
        if field.repeat_labels {
            inner.push_str(&format!("<extLst>{}</extLst>", fill_down_ext(true)));
        }
        if inner.is_empty() {
            fields.push_str(&format!(r#"<pivotField{attrs}/>"#));
        } else {
            fields.push_str(&format!(r#"<pivotField{attrs}>{inner}</pivotField>"#));
        }
    }
    let axis = |name: &str, dims: &[PivotDim]| -> String {
        let inner: String = dims
            .iter()
            .map(|d| format!(r#"<field x="{}"/>"#, dim_x(*d)))
            .collect();
        if dims.is_empty() {
            String::new()
        } else {
            format!(r#"<{name} count="{}">{inner}</{name}>"#, dims.len())
        }
    };
    let items = |name: &str| format!(r#"<{name} count="1"><i t="grand"><x/></i></{name}>"#);
    let pages = if pivot.filters.is_empty() {
        String::new()
    } else {
        format!(
            r#"<pageFields count="{}">{}</pageFields>"#,
            pivot.filters.len(),
            pivot
                .filters
                .iter()
                .map(|(f, _)| match page_at.get(f) {
                    Some(at) => format!(r#"<pageField fld="{f}" item="{at}" hier="-1"/>"#),
                    None => format!(r#"<pageField fld="{f}" hier="-1"/>"#),
                })
                .collect::<String>()
        )
    };
    let data: String = pivot
        .data
        .iter()
        .map(|d| {
            let function = match d.function {
                Aggregate::Sum => String::new(),
                other => format!(r#" subtotal="{}""#, other.file_name()),
            };
            format!(
                r#"<dataField name="{}" fld="{}"{function} baseField="0" baseItem="0"/>"#,
                escape(&d.name),
                d.field
            )
        })
        .collect();
    let style = pivot.style.name.as_deref().map_or_else(String::new, |name| {
        let b = |v: bool| u8::from(v);
        format!(
            r#"<pivotTableStyleInfo name="{}" showRowHeaders="{}" showColHeaders="{}" showRowStripes="{}" showColStripes="{}" showLastColumn="{}"/>"#,
            escape(name),
            b(pivot.style.row_headers),
            b(pivot.style.col_headers),
            b(pivot.style.row_stripes),
            b(pivot.style.col_stripes),
            b(pivot.style.last_column)
        )
    });
    let grand = |key: &str, on: bool| {
        if on {
            String::new()
        } else {
            format!(r#" {key}="0""#)
        }
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{MAIN_NS}" name="{name}" cacheId="{cache_id}"{data_place} applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="6" minRefreshableVersion="3" useAutoFormatting="1"{row_grand}{col_grand} itemPrintTitles="1" createdVersion="6" indent="0"{forms} multipleFieldFilters="0"><location ref="{range}" firstHeaderRow="1" firstDataRow="{first_data_row}" firstDataCol="{first_data_col}"{page_counts}/><pivotFields count="{count}">{fields}</pivotFields>{rows}{row_items}{cols}{col_items}{pages}<dataFields count="{data_count}">{data}</dataFields>{style}</pivotTableDefinition>"#,
        name = escape(&pivot.name),
        forms = table_flags(pivot)
            .into_iter()
            .filter(|(_, value, default)| value != default)
            .map(|(key, value, _)| format!(r#" {key}="{}""#, u8::from(value)))
            .collect::<String>(),
        row_grand = grand("rowGrandTotals", pivot.row_grand_totals),
        col_grand = grand("colGrandTotals", pivot.col_grand_totals),
        range = pivot.range,
        first_data_row = pivot.header_rows.max(1),
        first_data_col = pivot.label_cols.max(1),
        count = pivot.fields.len(),
        data_place = data_place(pivot),
        page_counts = if pivot.filters.is_empty() {
            String::new()
        } else {
            format!(
                r#" rowPageCount="{}" colPageCount="1""#,
                pivot.filters.len()
            )
        },
        rows = axis("rowFields", &pivot.row_dims()),
        row_items = items("rowItems"),
        cols = axis("colFields", &pivot.col_dims()),
        col_items = items("colItems"),
        data_count = pivot.data.len(),
    )
}

/// Where a table's values go, as its definition's attributes say:
/// `dataOnRows`, and `dataPosition` when not after the other fields.
fn data_place(pivot: &PivotTable) -> String {
    let mut out = String::new();
    if pivot.data_on_rows {
        out.push_str(r#" dataOnRows="1""#);
    }
    if let Some(at) = pivot.data_position {
        out.push_str(&format!(r#" dataPosition="{at}""#));
    }
    out
}

/// The attributes of the cache's source for `pivot`.
fn source_attrs(source: &PivotSource) -> String {
    let mut out = String::new();
    if let Some(range) = source.range {
        out.push_str(&format!(r#" ref="{range}""#));
    }
    if let Some(name) = &source.name {
        out.push_str(&format!(r#" name="{}""#, escape(name)));
    }
    if let Some(sheet) = &source.sheet {
        out.push_str(&format!(r#" sheet="{}""#, escape(sheet)));
    }
    out
}

/// A cache definition with the fields' names and nothing cached, for
/// Excel to fill on opening the file.
fn cache_xml(pivot: &PivotTable) -> String {
    let fields: String = pivot
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            format!(
                r#"<cacheField name="{}" numFmtId="0">{}</cacheField>"#,
                escape(&f.name),
                shared_items_xml(&cache_list(pivot, i, true))
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{MAIN_NS}" xmlns:r="{R_NS}" refreshOnLoad="1" refreshedBy="zcel" createdVersion="6" refreshedVersion="6" minRefreshableVersion="3" recordCount="0"><cacheSource type="worksheet"><worksheetSource{}/></cacheSource><cacheFields count="{}">{fields}</cacheFields></pivotCacheDefinition>"#,
        source_attrs(&pivot.source),
        pivot.fields.len()
    )
}

/// A value as a cache lists it among a field's shared items.
fn shared_item(value: &str) -> String {
    if value == "(blank)" {
        "<m/>".to_owned()
    } else if value.parse::<f64>().is_ok_and(f64::is_finite) {
        format!(r#"<n v="{value}"/>"#)
    } else {
        format!(r#"<s v="{}"/>"#, escape(value))
    }
}

/// A cache field's `sharedItems` listing `list`, saying what kinds of
/// value they are as Excel does.
fn shared_items_xml(list: &[String]) -> String {
    if list.is_empty() {
        return "<sharedItems/>".to_owned();
    }
    let number = |v: &String| v.parse::<f64>().is_ok_and(f64::is_finite);
    let numbers = list.iter().filter(|v| number(v)).count();
    let blanks = list.iter().filter(|v| *v == "(blank)").count();
    let strings = list.len() - numbers - blanks;
    let mut attrs = String::new();
    if strings == 0 {
        attrs.push_str(r#" containsSemiMixedTypes="0" containsString="0""#);
    }
    if numbers > 0 {
        attrs.push_str(if strings > 0 {
            r#" containsMixedTypes="1" containsNumber="1""#
        } else {
            r#" containsNumber="1""#
        });
    }
    if blanks > 0 {
        attrs.push_str(r#" containsBlank="1""#);
    }
    let items: String = list.iter().map(|v| shared_item(v)).collect();
    format!(
        r#"<sharedItems{attrs} count="{}">{items}</sharedItems>"#,
        list.len()
    )
}

/// The `cacheFields` of a cache definition with the values `pivot`'s
/// filters need that its fields' shared items lack added after the ones
/// they have, so that the table can name them.
fn with_page_values(xml: &str, pivot: &PivotTable) -> Option<String> {
    let (tag, _) = split_element(xml)?;
    let fields: Vec<String> = children(xml)
        .into_iter()
        .enumerate()
        .map(|(i, field)| {
            let Some(list) = pivot.fields.get(i).map(|_| cache_list(pivot, i, false)) else {
                return Some(field.xml);
            };
            let had = pivot.fields[i].cache_items.len();
            if list.len() <= had {
                return Some(field.xml);
            }
            let (field_tag, _) = split_element(&field.xml)?;
            let parts: Vec<String> = children(&field.xml)
                .into_iter()
                .map(|c| {
                    if local(&c.name) != "sharedItems" {
                        return Some(c.xml);
                    }
                    let (mut items_tag, inner) = split_element(&c.xml)?;
                    items_tag.set("count", list.len().to_string());
                    let added: String = list[had..].iter().map(|v| shared_item(v)).collect();
                    Some(items_tag.to_xml(&format!("{inner}{added}")))
                })
                .collect::<Option<_>>()?;
            Some(field_tag.to_xml(&parts.concat()))
        })
        .collect::<Option<_>>()?;
    Some(tag.to_xml(&fields.concat()))
}

/// An existing cache definition, marked to refresh when the file opens,
/// reading from `pivot`'s source and listing the values its filters
/// need.
fn refreshed_cache(xml: &str, pivot: &PivotTable) -> Option<String> {
    let source = &pivot.source;
    let mut doc = Doc::parse(xml)?;
    doc.root.set("refreshOnLoad", "1");
    for child in &mut doc.children {
        if local(&child.name) == "cacheFields" {
            child.xml = with_page_values(&child.xml, pivot)?;
            continue;
        }
        if local(&child.name) != "cacheSource" {
            continue;
        }
        let (tag, _) = split_element(&child.xml)?;
        let parts: Vec<Child> = children(&child.xml);
        let inner: String = parts
            .iter()
            .map(|c| {
                if local(&c.name) == "worksheetSource" {
                    // Its own relationship id, for a source in another
                    // file, stays.
                    let kept: String = Tag::parse(&c.xml)
                        .map(|t| {
                            t.attrs
                                .iter()
                                .filter(|(k, _)| !matches!(k.as_str(), "ref" | "name" | "sheet"))
                                .map(|(k, v)| format!(r#" {k}="{v}""#))
                                .collect()
                        })
                        .unwrap_or_default();
                    format!("<{}{}{kept}/>", c.name, source_attrs(source))
                } else {
                    c.xml.clone()
                }
            })
            .collect();
        child.xml = tag.to_xml(&inner);
    }
    Some(doc.to_xml())
}

/// The layout attributes of a table definition: name, value, default.
fn table_flags(pivot: &PivotTable) -> [(&'static str, bool, bool); 4] {
    [
        ("compact", pivot.compact, true),
        ("compactData", pivot.compact_data, true),
        ("outline", pivot.outline, false),
        ("outlineData", pivot.outline_data, false),
    ]
}

/// The layout attributes of a `pivotField`, in the order Excel writes
/// them: name, value, default.
fn field_flags(field: &PivotField) -> [(&'static str, bool, bool); 6] {
    [
        ("compact", field.compact, true),
        ("outline", field.outline, true),
        ("subtotalTop", field.subtotal_top, true),
        ("showAll", field.show_all, true),
        ("insertBlankRow", field.blank_row, false),
        ("defaultSubtotal", field.subtotal, true),
    ]
}

/// The extension of a `pivotField` that repeats its labels, or not.
fn fill_down_ext(on: bool) -> String {
    format!(
        r#"<ext uri="{FIELD_EXT}" xmlns:x14="{X14_NS}"><x14:pivotField fillDownLabels="{}"/></ext>"#,
        u8::from(on)
    )
}

/// A flag of `tag` as written, `default` when it is not.
fn tag_flag(tag: &Tag, key: &str, default: bool) -> bool {
    tag.get(key)
        .map_or(default, |v| !matches!(v.as_str(), "0" | "false"))
}

/// Sets a flag of `tag` to `want`, touching nothing when it already is.
fn set_flag(tag: &mut Tag, key: &str, want: bool, default: bool) {
    if tag_flag(tag, key, default) == want {
        return;
    }
    if want == default {
        tag.remove(key);
    } else {
        tag.set(key, if want { "1" } else { "0" });
    }
}

/// A `pivotField` as written, with the layout of `field`: its flags, the
/// subtotal item that showing subtotals takes, and whether it repeats its
/// labels. What it says that zcel does not model stays as written.
fn patched_field(xml: &str, field: &PivotField) -> Option<String> {
    let (mut tag, inner) = split_element(xml)?;
    let had_subtotal = tag_flag(&tag, "defaultSubtotal", true);
    for (key, value, default) in field_flags(field) {
        set_flag(&mut tag, key, value, default);
    }
    let had_fill = Node::parse(xml)
        .as_ref()
        .and_then(|doc| fill_down(doc.child("pivotField")?))
        .unwrap_or(false);
    if had_subtotal == field.subtotal && had_fill == field.repeat_labels {
        return Some(tag.to_xml(inner));
    }
    let mut parts: Vec<String> = children(xml).into_iter().map(|c| c.xml).collect();
    if had_subtotal != field.subtotal {
        for part in &mut parts {
            if Tag::parse(part).is_none_or(|t| local(&t.name) != "items") {
                continue;
            }
            let (mut items_tag, _) = split_element(part)?;
            let mut items: Vec<String> = children(part).into_iter().map(|c| c.xml).collect();
            let is_default = |x: &String| {
                Tag::parse(x).is_some_and(|t| t.get("t").as_deref() == Some("default"))
            };
            if field.subtotal {
                if !items.iter().any(is_default) {
                    items.push(r#"<item t="default"/>"#.to_owned());
                }
            } else {
                items.retain(|x| !is_default(x));
            }
            items_tag.set("count", items.len().to_string());
            *part = items_tag.to_xml(&items.concat());
        }
    }
    if had_fill != field.repeat_labels {
        let at = parts
            .iter()
            .position(|p| Tag::parse(p).is_some_and(|t| local(&t.name) == "extLst"));
        match at {
            Some(at) => {
                let (list_tag, _) = split_element(&parts[at])?;
                let mut exts: Vec<String> =
                    children(&parts[at]).into_iter().map(|c| c.xml).collect();
                let ours = exts.iter().position(|e| {
                    Tag::parse(e).and_then(|t| t.get("uri")).as_deref() == Some(FIELD_EXT)
                });
                match ours {
                    Some(i) => {
                        let (ext_tag, _) = split_element(&exts[i])?;
                        let inner: Vec<String> = children(&exts[i])
                            .into_iter()
                            .map(|c| {
                                if local(&c.name) != "pivotField" {
                                    return Some(c.xml);
                                }
                                let (mut t, rest) = split_element(&c.xml)?;
                                set_flag(&mut t, "fillDownLabels", field.repeat_labels, false);
                                Some(t.to_xml(rest))
                            })
                            .collect::<Option<_>>()?;
                        exts[i] = ext_tag.to_xml(&inner.concat());
                    }
                    None => exts.push(fill_down_ext(field.repeat_labels)),
                }
                parts[at] = list_tag.to_xml(&exts.concat());
            }
            None => parts.push(format!(
                "<extLst>{}</extLst>",
                fill_down_ext(field.repeat_labels)
            )),
        }
    }
    Some(tag.to_xml(&parts.concat()))
}

/// A `pivotField` whose items take in the cache's value `x`, added before
/// its subtotal when it has none for it, and where that item is among
/// them.
fn with_item(xml: &str, x: usize) -> Option<(String, usize)> {
    let (tag, _) = split_element(xml)?;
    let mut parts: Vec<String> = children(xml).into_iter().map(|c| c.xml).collect();
    let names_x = |item: &String| {
        Tag::parse(item).is_some_and(|t| {
            t.get("t").is_none() && t.get("x").and_then(|v| v.parse().ok()) == Some(x)
        })
    };
    let new_item = format!(r#"<item x="{x}"/>"#);
    let at = match parts
        .iter()
        .position(|p| Tag::parse(p).is_some_and(|t| local(&t.name) == "items"))
    {
        Some(list) => {
            let (mut items_tag, _) = split_element(&parts[list])?;
            let mut items: Vec<String> =
                children(&parts[list]).into_iter().map(|c| c.xml).collect();
            match items.iter().position(names_x) {
                Some(at) => at,
                None => {
                    // Before the subtotal, which comes last.
                    let at = items
                        .iter()
                        .position(|i| Tag::parse(i).is_some_and(|t| t.get("t").is_some()))
                        .unwrap_or(items.len());
                    items.insert(at, new_item);
                    items_tag.set("count", items.len().to_string());
                    parts[list] = items_tag.to_xml(&items.concat());
                    at
                }
            }
        }
        None => {
            parts.insert(0, format!(r#"<items count="1">{new_item}</items>"#));
            0
        }
    };
    Some((tag.to_xml(&parts.concat()), at))
}

/// The order the schema gives a table definition's children.
const TABLE_ORDER: &[&str] = &[
    "location",
    "pivotFields",
    "rowFields",
    "rowItems",
    "colFields",
    "colItems",
    "pageFields",
    "dataFields",
    "formats",
    "conditionalFormats",
    "chartFormats",
    "pivotHierarchies",
    "pivotTableStyleInfo",
    "filters",
    "rowHierarchiesUsage",
    "colHierarchiesUsage",
    "extLst",
];

/// A `rowItems` or `colItems` (`name`) listing `lines`, the lines or
/// columns of the body as zcel last laid them out, along the levels
/// `dims` of that axis (fields, and perhaps the values).
///
/// Each `i` says, as Excel writes it, how many levels it shares with the
/// one before (`r`), what kind of line it is, the item it starts at each
/// new level (`x`) and, with the values a level of the axis, which value
/// field it shows (`i`), so that it reads back as `lines`. zcel keeps the
/// kinds of the lines but not which items they are, so each new item is
/// taken to be the next one its field shows under its parent: right
/// where every group has every item, and in any case a count and shape
/// that agree with the table's location until Excel refreshes it.
fn items_xml(name: &str, lines: &[PivotLine], pivot: &PivotTable, dims: &[PivotDim]) -> String {
    let depth = dims.len().max(1);
    let values = dims.iter().position(|d| *d == PivotDim::Values);
    // Which of its field's items the `n`th shown at `level` is.
    let item = |level: usize, n: usize| -> usize {
        let field = match dims.get(level) {
            Some(PivotDim::Values) => return n.min(pivot.data.len().saturating_sub(1)),
            Some(PivotDim::Field(f)) => pivot.fields.get(*f),
            None => None,
        };
        let Some(field) = field else {
            return 0;
        };
        field
            .items
            .iter()
            .enumerate()
            .filter(|(_, i)| !field.hidden.contains(i))
            .nth(n)
            .map_or(field.items.len().saturating_sub(1), |(at, _)| at)
    };
    // How many items show at `level` under each item above it.
    let count = |level: usize| -> usize {
        match dims.get(level) {
            Some(PivotDim::Values) => pivot.data.len(),
            Some(PivotDim::Field(f)) => pivot.fields.get(*f).map_or(0, |f| {
                f.items.iter().filter(|i| !f.hidden.contains(i)).count()
            }),
            None => 0,
        }
    };
    let x = |v: usize| {
        if v == 0 {
            "<x/>".to_owned()
        } else {
            format!(r#"<x v="{v}"/>"#)
        }
    };
    let r = |shared: usize| {
        if shared == 0 {
            String::new()
        } else {
            format!(r#" r="{shared}""#)
        }
    };
    let data = |d: usize| {
        if d == 0 {
            String::new()
        } else {
            format!(r#" i="{d}""#)
        }
    };
    // The next item to show at each level, and the one each shows now.
    let mut next = vec![0usize; depth];
    let mut open = vec![0usize; depth];
    // How many levels of the line before are still open.
    let mut shared = 0usize;
    // The totals in a row of the same kind and level: one for each value
    // field, where the values are a level below them.
    let mut run: Option<(PivotLine, usize)> = None;
    let mut out = String::new();
    for line in lines {
        let nth = match run {
            Some((kind, n)) if kind == *line => n + 1,
            _ => 0,
        };
        run = Some((*line, nth));
        // The value field of a line at `level`, the values being at
        // `values`: the one open above it, or, for a total that has one
        // for each, its place among them.
        let value_of = |open: &[usize], level: usize, total: bool| match values {
            Some(v) if v <= level && !(total && v == level) => open[v],
            Some(_) if total => nth.min(pivot.data.len().saturating_sub(1)),
            _ => 0,
        };
        match *line {
            PivotLine::Item { .. } if dims.is_empty() => out.push_str("<i/>"),
            PivotLine::Item { level } => {
                let level = usize::from(level).min(depth - 1);
                // A level whose items have all been shown moves the one
                // above it on (where no subtotal line said so).
                let mut from = shared.min(level);
                while from > 0 && next[from] >= count(from) {
                    from -= 1;
                }
                let mut xs = String::new();
                for l in from..=level {
                    open[l] = item(l, next[l]);
                    next[l] += 1;
                    next[l + 1..].iter_mut().for_each(|n| *n = 0);
                    xs.push_str(&x(open[l]));
                }
                let d = if values.is_some_and(|v| v <= level) {
                    value_of(&open, level, false)
                } else {
                    0
                };
                out.push_str(&format!("<i{}{}>{xs}</i>", r(from), data(d)));
                shared = level + 1;
            }
            PivotLine::Subtotal { level } | PivotLine::Blank { level } => {
                let kind = if matches!(line, PivotLine::Blank { .. }) {
                    "blank"
                } else {
                    "default"
                };
                let level = usize::from(level).min(depth - 1);
                let d = if kind == "blank" {
                    0
                } else {
                    value_of(&open, level, values.is_some_and(|v| v > level))
                };
                out.push_str(&format!(
                    r#"<i t="{kind}"{}{}>{}</i>"#,
                    r(level),
                    data(d),
                    x(open[level])
                ));
                shared = level;
            }
            PivotLine::Grand => {
                let d = if values.is_some() {
                    nth.min(pivot.data.len().saturating_sub(1))
                } else {
                    0
                };
                out.push_str(&format!(r#"<i t="grand"{}><x/></i>"#, data(d)));
                shared = 0;
            }
        }
    }
    format!(r#"<{name} count="{}">{out}</{name}>"#, lines.len())
}

/// An existing table definition with what zcel may have changed of it
/// written in: where its cells are, its form, subtotals, grand totals,
/// repeated labels and blank lines, and the lines and columns that come
/// to, so that its items agree with its location (and with what zcel
/// styles) even before Excel refreshes it on opening the file. The rest
/// stays as written.
fn patched_table(xml: &str, pivot: &PivotTable) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    // Where the item each filter lets through is among its field's items.
    let mut page_at: HashMap<usize, usize> = HashMap::new();
    for (key, value, default) in table_flags(pivot) {
        set_flag(&mut doc.root, key, value, default);
    }
    set_flag(
        &mut doc.root,
        "rowGrandTotals",
        pivot.row_grand_totals,
        true,
    );
    set_flag(
        &mut doc.root,
        "colGrandTotals",
        pivot.col_grand_totals,
        true,
    );
    for child in &mut doc.children {
        match local(&child.name) {
            "location" => {
                let (mut tag, inner) = split_element(&child.xml)?;
                tag.set("ref", pivot.range.to_string());
                for (key, value) in [
                    ("firstDataRow", pivot.header_rows),
                    ("firstDataCol", pivot.label_cols),
                ] {
                    if tag.get(key).and_then(|v| v.parse::<u32>().ok()) != Some(value) {
                        tag.set(key, value.to_string());
                    }
                }
                child.xml = tag.to_xml(inner);
            }
            "pivotFields" => {
                let (tag, _) = split_element(&child.xml)?;
                let fields: Vec<String> = children(&child.xml)
                    .into_iter()
                    .enumerate()
                    .map(|(i, f)| {
                        let Some(field) = pivot.fields.get(i) else {
                            return Some(f.xml);
                        };
                        let mut xml = patched_field(&f.xml, field)?;
                        // A filter set to an item names it by where it is
                        // among the field's items, added if it is not.
                        if let Some(item) = page_item(pivot, i)
                            && let Some(x) =
                                cache_list(pivot, i, false).iter().position(|v| v == item)
                        {
                            let (patched, at) = with_item(&xml, x)?;
                            xml = patched;
                            page_at.insert(i, at);
                        }
                        Some(xml)
                    })
                    .collect::<Option<_>>()?;
                if !fields.is_empty() {
                    child.xml = tag.to_xml(&fields.concat());
                }
            }
            "pageFields" => {
                let (tag, _) = split_element(&child.xml)?;
                let pages: Vec<String> = children(&child.xml)
                    .into_iter()
                    .map(|page| {
                        let (mut t, inner) = split_element(&page.xml)?;
                        let Some(field) = t.get("fld").and_then(|f| f.parse::<usize>().ok()) else {
                            return Some(page.xml);
                        };
                        let want = page_at.get(&field).map(ToString::to_string);
                        if t.get("item") != want {
                            match want {
                                Some(at) => t.set("item", at),
                                None => t.remove("item"),
                            }
                        }
                        Some(t.to_xml(inner))
                    })
                    .collect::<Option<_>>()?;
                child.xml = tag.to_xml(&pages.concat());
            }
            _ => {}
        }
    }
    // The lines and columns as zcel laid them out, where they are not
    // what the file says: after a refresh, or a new form, subtotals or
    // blank lines.
    let mut replace = std::collections::BTreeMap::new();
    for (name, lines, dims) in [
        ("rowItems", &pivot.lines, pivot.row_dims()),
        ("colItems", &pivot.columns, pivot.col_dims()),
    ] {
        let written = doc
            .children
            .iter()
            .find(|c| local(&c.name) == name)
            .and_then(|c| Node::parse(&c.xml));
        let written = line_kinds(written.as_ref().and_then(|n| n.child(name)));
        if !lines.is_empty() && written != *lines {
            replace.insert(name, vec![items_xml(name, lines, pivot, &dims)]);
        }
    }
    if !replace.is_empty() {
        doc.children = merge_children(&doc.children, &replace, TABLE_ORDER)
            .into_iter()
            .map(|xml| Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            })
            .collect();
    }
    Some(doc.to_xml())
}

/// `package` with the book's pivot tables as zcel left them. A book whose
/// pivot tables are all as the file has them, and that has lost none, is
/// returned as it is.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let in_file: Vec<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .filter(|n| n.starts_with("xl/pivotTables/") && n.ends_with(".xml") && !n.contains("_rels"))
        .collect();
    let pivots = book.pivot_tables();
    let kept: HashSet<&str> = pivots.iter().filter_map(|p| p.part.as_deref()).collect();
    let untouched = pivots.iter().all(|p| {
        !p.refreshed
            && p.part
                .as_deref()
                .is_some_and(|part| in_file.iter().any(|n| n == part))
    });
    if untouched && in_file.iter().all(|n| kept.contains(n.as_str())) {
        return Ok(package);
    }
    let mut workbook =
        Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut workbook_rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut taken: HashSet<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .collect();
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut removed: HashSet<String> = HashSet::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    let sheets = book.sheet_ids();
    let entries = sheet_entries(&workbook, &workbook_rels);
    // The caches the workbook lists: id, relationship and part.
    let mut caches: Vec<(u32, String, String)> = workbook
        .child("pivotCaches")
        .map(|c| children(&c.xml))
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            let tag = Tag::parse(&c.xml)?;
            let rid = tag
                .attrs
                .iter()
                .find(|(k, _)| k.ends_with(":id"))
                .map(|(_, v)| v.clone())?;
            let part = workbook_rels.by_id(&rid)?.part("xl");
            Some((tag.get("cacheId")?.parse().ok()?, rid, part))
        })
        .collect();
    let caches_before = caches.clone();
    let fresh = |taken: &mut HashSet<String>, stem: &str| -> String {
        let name = (1..)
            .map(|n| format!("{stem}{n}.xml"))
            .find(|name| !taken.contains(name))
            .expect("some number is free");
        taken.insert(name.clone());
        name
    };

    for (entry, &sheet) in entries.iter().zip(&sheets) {
        let rels_name = rels_part(&entry.part);
        let rels_xml = text(&mut zip, &rels_name);
        let mut sheet_rels = match &rels_xml {
            Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&rels_name))?,
            None => Rels::empty(),
        };
        let mut changed = false;
        // Tables the sheet's file has that the book no longer does.
        for rel in sheet_rels.all() {
            if !rel.kind.ends_with("/pivotTable") {
                continue;
            }
            let part = rel.part(dir_of(&entry.part));
            if pivots
                .iter()
                .any(|p| p.sheet == sheet && p.part.as_deref() == Some(part.as_str()))
            {
                continue;
            }
            sheet_rels.remove(|r| r.id == rel.id);
            types.remove_part(&part);
            removed.insert(rels_part(&part));
            removed.insert(part);
            changed = true;
        }
        for pivot in pivots.iter().filter(|p| p.sheet == sheet) {
            let existing = pivot
                .part
                .as_ref()
                .filter(|part| in_file.contains(part) && !removed.contains(*part));
            match existing {
                Some(_) if !pivot.refreshed => {}
                Some(part) => {
                    let old = required(&mut zip, part)?;
                    let cache_id = Tag::parse(&old)
                        .and_then(|_| Doc::parse(&old))
                        .and_then(|d| d.root.get("cacheId")?.parse::<u32>().ok())
                        .unwrap_or(0);
                    let new = if pivot.rearranged {
                        Some(table_xml(pivot, cache_id, false))
                    } else {
                        patched_table(&old, pivot)
                    };
                    if let Some(new) = new {
                        replaced.insert(part.clone(), new.into_bytes());
                    }
                    if let Some(cache_part) = &pivot.cache_part
                        && let Some(xml) = text(&mut zip, cache_part)
                        && let Some(new) = refreshed_cache(&xml, pivot)
                    {
                        replaced.insert(cache_part.clone(), new.into_bytes());
                    }
                }
                None => {
                    // A table made in zcel: a cache and a definition of
                    // its own, bound to the workbook and the sheet.
                    let cache_part = fresh(&mut taken, "xl/pivotCache/pivotCacheDefinition");
                    let part = fresh(&mut taken, "xl/pivotTables/pivotTable");
                    let cache_id = caches.iter().map(|c| c.0).max().unwrap_or(0) + 1;
                    let rid = workbook_rels.fresh_id();
                    workbook_rels.add(
                        &rid,
                        CACHE_REL,
                        cache_part.strip_prefix("xl/").unwrap_or(&cache_part),
                    );
                    caches.push((cache_id, rid, cache_part.clone()));
                    types.add_override(&cache_part, CACHE_TYPE);
                    types.add_override(&part, TABLE_TYPE);
                    added.push((cache_part.clone(), cache_xml(pivot).into_bytes()));
                    added.push((part.clone(), table_xml(pivot, cache_id, true).into_bytes()));
                    let file = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
                    let mut table_rels = Rels::empty();
                    table_rels.add(
                        "rId1",
                        CACHE_REL,
                        &format!("../pivotCache/{}", file(&cache_part)),
                    );
                    added.push((rels_part(&part), table_rels.to_xml().into_bytes()));
                    let rid = sheet_rels.fresh_id();
                    sheet_rels.add(&rid, TABLE_REL, &format!("../pivotTables/{}", file(&part)));
                    changed = true;
                }
            }
        }
        if changed {
            let xml = sheet_rels.to_xml().into_bytes();
            if rels_xml.is_some() {
                replaced.insert(rels_name, xml);
            } else {
                added.push((rels_name, xml));
            }
        }
    }
    // A cache no table reads any more goes with its records.
    let still_read: HashSet<String> = pivots
        .iter()
        .filter(|p| p.part.as_ref().is_some_and(|part| !removed.contains(part)))
        .filter_map(|p| p.cache_part.clone())
        .collect();
    caches.retain(|(id, rid, part)| {
        let was_in_file = caches_before.iter().any(|c| c.0 == *id);
        if !was_in_file || still_read.contains(part) || in_file.is_empty() {
            return true;
        }
        // Only drop a cache when the tables that read it were all ours
        // to drop: another reader (a slicer, a table zcel could not read)
        // may still want it.
        let read_by_removed = removed.iter().any(|r| {
            r.ends_with(".rels")
                && text(&mut zip, r)
                    .is_some_and(|x| x.contains(part.rsplit('/').next().unwrap_or(part)))
        });
        if !read_by_removed {
            return true;
        }
        let other_reader = in_file.iter().any(|table| {
            !removed.contains(table)
                && text(&mut zip, &rels_part(table))
                    .is_some_and(|x| x.contains(part.rsplit('/').next().unwrap_or(part)))
        });
        if other_reader {
            return true;
        }
        workbook_rels.remove(|r| r.id == *rid);
        if let Some(cache_rels) = text(&mut zip, &rels_part(part)).and_then(|x| Rels::parse(&x)) {
            for rel in cache_rels.all() {
                let records = rel.part(dir_of(part));
                types.remove_part(&records);
                removed.insert(records);
            }
            removed.insert(rels_part(part));
        }
        types.remove_part(part);
        removed.insert(part.clone());
        false
    });
    if caches != caches_before {
        let prefix = workbook
            .root
            .attrs
            .iter()
            .find(|(k, v)| k.starts_with("xmlns:") && v == R_NS)
            .map(|(k, _)| k["xmlns:".len()..].to_owned());
        let list: String = caches
            .iter()
            .map(|(id, rid, _)| match &prefix {
                Some(prefix) => format!(r#"<pivotCache cacheId="{id}" {prefix}:id="{rid}"/>"#),
                None => format!(r#"<pivotCache cacheId="{id}" xmlns:r="{R_NS}" r:id="{rid}"/>"#),
            })
            .collect();
        let mut replace = std::collections::BTreeMap::new();
        replace.insert(
            "pivotCaches",
            if caches.is_empty() {
                Vec::new()
            } else {
                vec![format!("<pivotCaches>{list}</pivotCaches>")]
            },
        );
        let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
        workbook.children = body
            .into_iter()
            .map(|xml| Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            })
            .collect();
        replaced.insert(WORKBOOK.to_owned(), workbook.to_xml().into_bytes());
        replaced.insert(
            WORKBOOK_RELS.to_owned(),
            workbook_rels.to_xml().into_bytes(),
        );
    }
    if replaced.is_empty() && added.is_empty() && removed.is_empty() {
        return Ok(package);
    }
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    replaced.retain(|name, _| !removed.contains(name));
    rewrite_zip(&mut zip, replaced, &removed, added)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet() -> SheetId {
        Book::new().first_sheet()
    }

    const TABLE: &str = r#"<pivotTableDefinition xmlns="m" name="Sales" cacheId="13" dataCaption="Values" colGrandTotals="0"><location ref="A3:D17" firstHeaderRow="1" firstDataRow="2" firstDataCol="1" rowPageCount="1" colPageCount="1"/><pivotFields count="5"><pivotField axis="axisRow" showAll="0"><items count="4"><item x="2"/><item x="0"/><item h="1" x="1"/><item t="default"/></items></pivotField><pivotField axis="axisPage" showAll="0"><items count="4"><item x="0"/><item x="1"/><item x="2"/><item t="default"/></items></pivotField><pivotField axis="axisCol" showAll="0" defaultSubtotal="0"><items count="2"><item x="0"/><item x="1"/></items></pivotField><pivotField dataField="1" showAll="0"/><pivotField showAll="0"/></pivotFields><rowFields count="1"><field x="0"/></rowFields><colFields count="1"><field x="2"/></colFields><pageFields count="1"><pageField fld="1" item="1" hier="-1"/></pageFields><dataFields count="2"><dataField name="Sum of Amount" fld="3" baseField="0" baseItem="0"/><dataField name="Largest &amp; best" fld="4" subtotal="max"/></dataFields><pivotTableStyleInfo name="PivotStyleMedium9" showRowHeaders="1" showColHeaders="1" showRowStripes="1" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#;

    const CACHE: &str = r#"<pivotCacheDefinition xmlns="m" xmlns:r="r" r:id="rId1" recordCount="12"><cacheSource type="worksheet"><worksheetSource ref="A1:E13" sheet="Q1 &amp; Q2"/></cacheSource><cacheFields count="5"><cacheField name="Region" numFmtId="0"><sharedItems count="3"><s v="North"/><s v="South"/><s v="East"/></sharedItems></cacheField><cacheField name="Product" numFmtId="0"><sharedItems count="3"><s v="Apples"/><s v="Pears"/><m/></sharedItems></cacheField><cacheField name="Year" numFmtId="0"><sharedItems containsNumber="1" count="2"><n v="2025"/><n v="2026"/></sharedItems></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsNumber="1" minValue="25" maxValue="150"/></cacheField><cacheField name="Units" numFmtId="0"><sharedItems/></cacheField></cacheFields></pivotCacheDefinition>"#;

    #[test]
    fn a_table_is_read_with_its_layout_its_items_and_its_source() {
        let pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        assert_eq!(pivot.name, "Sales");
        assert_eq!(pivot.range.to_string(), "A3:D17");
        assert_eq!((pivot.header_rows, pivot.label_cols), (2, 1));
        assert!(pivot.row_grand_totals && !pivot.col_grand_totals && pivot.compact);
        assert_eq!(pivot.source.sheet.as_deref(), Some("Q1 & Q2"));
        assert_eq!(
            pivot.source.range.map(|r| r.to_string()).as_deref(),
            Some("A1:E13")
        );
        let names: Vec<&str> = pivot.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Region", "Product", "Year", "Amount", "Units"]);
        // Items in the table's order, the hidden one noted.
        assert_eq!(pivot.fields[0].items, ["East", "North", "South"]);
        assert_eq!(pivot.fields[0].hidden, ["South"]);
        assert_eq!(pivot.fields[1].items, ["Apples", "Pears", "(blank)"]);
        assert_eq!(pivot.fields[2].items, ["2025", "2026"]);
        assert!(pivot.fields[0].subtotal && !pivot.fields[2].subtotal);
        assert_eq!((pivot.rows.clone(), pivot.cols.clone()), (vec![0], vec![2]));
        assert_eq!(pivot.filters, [(1, Some("Pears".to_owned()))]);
        assert_eq!(pivot.data.len(), 2);
        assert_eq!(pivot.data[1].name, "Largest & best");
        assert_eq!(pivot.data[1].function, Aggregate::Max);
        assert_eq!(pivot.style.name.as_deref(), Some("PivotStyleMedium9"));
        assert!(pivot.style.row_stripes && !pivot.style.col_stripes);
        assert_eq!(pivot.unsupported, None);
    }

    #[test]
    fn lines_and_columns_are_told_apart_for_the_style() {
        let items = TABLE.replace(
            "<colFields",
            r#"<rowItems count="4"><i><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i><i t="grand"><x/></i></rowItems><colItems count="2"><i><x/></i><i t="grand"><x/></i></colItems><colFields"#,
        );
        let pivot = read_table(&items, Some(CACHE), sheet()).unwrap();
        assert_eq!(
            pivot.lines,
            [
                PivotLine::Item { level: 0 },
                PivotLine::Item { level: 1 },
                PivotLine::Subtotal { level: 0 },
                PivotLine::Grand
            ]
        );
        assert_eq!(
            pivot.columns,
            [PivotLine::Item { level: 0 }, PivotLine::Grand]
        );
    }

    #[test]
    fn lines_are_written_as_excel_writes_them() {
        // Excel's items for the table: East, North, South hidden.
        let rows =
            r#"<rowItems count="3"><i><x/></i><i><x v="1"/></i><i t="grand"><x/></i></rowItems>"#;
        let cols =
            r#"<colItems count="3"><i><x/></i><i><x v="1"/></i><i t="grand"><x/></i></colItems>"#;
        let xml = TABLE
            .replace("<colFields", &format!("{rows}<colFields"))
            .replace("<pageFields", &format!("{cols}<pageFields"));
        let pivot = read_table(&xml, Some(CACHE), sheet()).unwrap();
        assert_eq!(
            items_xml("rowItems", &pivot.lines, &pivot, &pivot.row_dims()),
            rows
        );
        assert_eq!(
            items_xml("colItems", &pivot.columns, &pivot, &pivot.col_dims()),
            cols
        );
        // Items that agree are left as they are.
        assert_eq!(patched_table(&xml, &pivot).unwrap().len(), xml.len());

        // A table laid out anew has its lines written over the file's,
        // and one that had none gets them in their place.
        let mut tabular = pivot.clone();
        tabular.lines = vec![
            PivotLine::Item { level: 1 },
            PivotLine::Item { level: 1 },
            PivotLine::Subtotal { level: 0 },
            PivotLine::Blank { level: 0 },
            PivotLine::Item { level: 1 },
            PivotLine::Subtotal { level: 0 },
            PivotLine::Grand,
        ];
        tabular.rows = vec![0, 2];
        for from in [xml.as_str(), TABLE] {
            let table = patched_table(from, &tabular).unwrap();
            assert!(table.contains(r#"<rowItems count="7"><i><x/><x/></i><i r="1"><x v="1"/></i><i t="default"><x/></i><i t="blank"><x/></i><i><x v="1"/><x/></i><i t="default"><x v="1"/></i><i t="grand"><x/></i></rowItems><colFields"#), "{table}");
            let again = read_table(&table, Some(CACHE), sheet()).unwrap();
            assert_eq!(again.lines, tabular.lines);
        }
    }

    /// A part of one of the files Excel made in `tests/fixtures/excel-oracle`.
    fn excel_part(file: &str, part: &str) -> String {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/excel-oracle")
            .join(file);
        let mut zip = ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name(part).unwrap(), &mut text).unwrap();
        text
    }

    /// The child `name` of a table definition, as written.
    fn element(xml: &str, name: &str) -> Option<String> {
        Doc::parse(xml)?
            .children
            .into_iter()
            .find(|c| local(&c.name) == name)
            .map(|c| c.xml)
    }

    /// Excel's own tables, the values down the rows or across the top at
    /// each place, read and written again: the fields on each axis, where
    /// the values go and what each line and column is come out as Excel
    /// wrote them. (These are tables in which every group has every item,
    /// as the lines zcel writes take them to.)
    #[test]
    fn excels_layouts_are_written_as_excel_writes_them() {
        for name in [
            "compact",
            "tabular-blank",
            "outline-bottom",
            "filter-item",
            "values-rows",
            "values-rows-middle",
            "values-rows-outline",
            "values-rows-tabular",
            "values-rows-nocols",
            "values-cols",
            "values-cols-outer",
            "values-cols-tabular",
            "values-cols-two",
            "field-cols",
            "field-showall",
        ] {
            let file = format!("pivot-{name}.xlsx");
            let table = excel_part(&file, "xl/pivotTables/pivotTable1.xml");
            let cache = excel_part(&file, "xl/pivotCache/pivotCacheDefinition1.xml");
            let pivot = read_table(&table, Some(&cache), sheet()).unwrap();
            assert_eq!(pivot.unsupported, None, "{name}");
            for (part, lines, dims) in [
                ("rowItems", &pivot.lines, pivot.row_dims()),
                ("colItems", &pivot.columns, pivot.col_dims()),
            ] {
                assert_eq!(
                    Some(items_xml(part, lines, &pivot, &dims)),
                    element(&table, part),
                    "{name}: {part}"
                );
            }
            let ours = table_xml(&pivot, 1, false);
            for part in ["rowFields", "colFields", "pageFields"] {
                assert_eq!(
                    element(&ours, part),
                    element(&table, part),
                    "{name}: {part}"
                );
            }
            let root = |xml: &str| Doc::parse(xml).unwrap().root;
            for key in ["dataOnRows", "dataPosition"] {
                assert_eq!(root(&ours).get(key), root(&table).get(key), "{name}: {key}");
            }
            let again = read_table(&ours, Some(&cache), sheet()).unwrap();
            assert_eq!(
                (again.row_dims(), again.col_dims(), again.filters),
                (pivot.row_dims(), pivot.col_dims(), pivot.filters.clone()),
                "{name}"
            );
        }
    }

    /// Each field's settings, as Excel's Field Settings dialog left them
    /// (form, subtotals and where, blank lines, repeated labels, items with
    /// no data), are written as Excel wrote them, attribute for attribute,
    /// both into a definition written afresh and into Excel's own.
    #[test]
    fn each_fields_settings_are_written_as_excel_writes_them() {
        type Fields = Vec<(Vec<(String, String)>, Option<bool>)>;
        let fields_of = |xml: &str| -> Fields {
            let pivot_fields = element(xml, "pivotFields").unwrap();
            children(&pivot_fields)
                .iter()
                .map(|f| {
                    let mut attrs = Tag::parse(&f.xml).unwrap().attrs;
                    attrs.sort();
                    let node = Node::parse(&f.xml).unwrap();
                    (attrs, fill_down(node.child("pivotField").unwrap()))
                })
                .collect()
        };
        for name in [
            "field-mixed",
            "field-subtotals",
            "field-cols",
            "field-showall",
            "tabular-repeat",
            "outline-none",
        ] {
            let file = format!("pivot-{name}.xlsx");
            let table = excel_part(&file, "xl/pivotTables/pivotTable1.xml");
            let cache = excel_part(&file, "xl/pivotCache/pivotCacheDefinition1.xml");
            let pivot = read_table(&table, Some(&cache), sheet()).unwrap();
            let excel = fields_of(&table);
            assert_eq!(fields_of(&table_xml(&pivot, 1, false)), excel, "{name}");
            // Into Excel's own definition laid out otherwise, and back.
            let mut other = pivot.clone();
            other.set_layout(zcel_core::PivotLayout::Compact);
            other.set_subtotals(zcel_core::PivotSubtotals::Top);
            other.set_blank_rows(false);
            other.set_repeat_labels(false);
            let patched = patched_table(&table, &other).unwrap();
            let back = patched_table(&patched, &pivot).unwrap();
            let attrs = |fields: Fields| {
                fields
                    .into_iter()
                    .map(|(a, fill)| (a, fill.unwrap_or(false)))
                    .collect::<Vec<_>>()
            };
            assert_eq!(attrs(fields_of(&back)), attrs(excel), "{name}");
        }
    }

    #[test]
    fn layouts_zcel_does_not_work_out_are_noted_and_values_are_placed() {
        let on_rows = TABLE.replace(
            r#"<rowFields count="1"><field x="0"/></rowFields>"#,
            r#"<rowFields count="2"><field x="0"/><field x="-2"/></rowFields>"#,
        );
        // Values down the rows are a level of them now, at their place.
        let read = read_table(&on_rows, Some(CACHE), sheet()).unwrap();
        assert!(read.unsupported.is_none() && read.data_on_rows);
        assert_eq!(read.data_position, None);
        assert_eq!(read.row_dims(), [PivotDim::Field(0), PivotDim::Values]);
        let outer = on_rows.replace(
            r#"<field x="0"/><field x="-2"/>"#,
            r#"<field x="-2"/><field x="0"/>"#,
        );
        let read = read_table(&outer, Some(CACHE), sheet()).unwrap();
        assert_eq!(read.data_position, Some(0));
        assert_eq!(read.row_dims(), [PivotDim::Values, PivotDim::Field(0)]);
        assert_eq!(read.col_dims(), [PivotDim::Field(2)]);
        let classic = TABLE.replace(r#"dataCaption="Values""#, r#"gridDropZones="1""#);
        assert!(
            read_table(&classic, Some(CACHE), sheet())
                .unwrap()
                .unsupported
                .is_some()
        );
        let grouped = CACHE.replace(
            r#"<cacheField name="Units" numFmtId="0"><sharedItems/>"#,
            r#"<cacheField name="Units" numFmtId="0"><sharedItems/><fieldGroup base="4"/>"#,
        );
        assert!(
            read_table(TABLE, Some(&grouped), sheet())
                .unwrap()
                .unsupported
                .is_some()
        );
        assert!(read_table("<nothing/>", None, sheet()).is_none());
        // With no cache to read, the layout is still known.
        let alone = read_table(TABLE, None, sheet()).unwrap();
        assert_eq!(alone.fields.len(), 5);
        assert_eq!(alone.source, PivotSource::default());
    }

    /// What a table's layout comes to, field by field.
    fn layout_of(p: &PivotTable) -> Vec<(bool, bool, bool, bool, bool, bool)> {
        p.fields
            .iter()
            .map(|f| {
                (
                    f.subtotal,
                    f.outline,
                    f.compact,
                    f.subtotal_top,
                    f.blank_row,
                    f.repeat_labels,
                )
            })
            .collect()
    }

    #[test]
    fn each_fields_form_subtotals_and_labels_are_read() {
        // As Excel writes a table in the tabular form with labels
        // repeated and blank lines after each item.
        let tabular = TABLE
            .replace(
                r#"dataCaption="Values""#,
                r#"dataCaption="Values" compact="0" compactData="0""#,
            )
            .replace(
                r#"<pivotField axis="axisRow" showAll="0"><items count="4"><item x="2"/><item x="0"/><item h="1" x="1"/><item t="default"/></items></pivotField>"#,
                &format!(
                    r#"<pivotField axis="axisRow" compact="0" outline="0" subtotalTop="0" insertBlankRow="1" showAll="0"><items count="4"><item x="2"/><item x="0"/><item h="1" x="1"/><item t="default"/></items><extLst><ext uri="{FIELD_EXT}" xmlns:x14="{X14_NS}"><x14:pivotField fillDownLabels="1"/></ext></extLst></pivotField>"#
                ),
            );
        let pivot = read_table(&tabular, Some(CACHE), sheet()).unwrap();
        assert_eq!(pivot.layout(), Some(zcel_core::PivotLayout::Tabular));
        let f = &pivot.fields[0];
        assert!(!f.outline && !f.compact && !f.subtotal_top && f.blank_row && f.repeat_labels);
        assert!(!pivot.compact && !pivot.compact_data && !pivot.outline && !pivot.outline_data);
        assert!(pivot.fields[1].outline && !pivot.fields[1].repeat_labels);
        // The book's own Excel table: compact throughout.
        let compact = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        assert_eq!(compact.layout(), Some(zcel_core::PivotLayout::Compact));
        assert_eq!(compact.label_place(0), Some((0, 0)));
    }

    #[test]
    fn a_new_layout_is_written_into_the_files_definition() {
        let mut pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        pivot.set_layout(zcel_core::PivotLayout::Tabular);
        pivot.set_subtotals(zcel_core::PivotSubtotals::Hidden);
        pivot.set_repeat_labels(true);
        pivot.set_blank_rows(true);
        pivot.row_grand_totals = false;
        pivot.col_grand_totals = true;
        pivot.label_cols = 2;
        let table = patched_table(TABLE, &pivot).unwrap();
        let again = read_table(&table, Some(CACHE), sheet()).unwrap();
        assert_eq!(layout_of(&again), layout_of(&pivot));
        assert!(!again.row_grand_totals && again.col_grand_totals);
        assert!(!again.compact && !again.outline && !again.compact_data);
        assert_eq!(again.label_cols, 2);
        // What the layout does not touch stays as written: the hidden
        // item, the filter's choice, the style. Hiding the subtotals takes
        // their item out of the field.
        assert!(
            table.contains(
                r#"<items count="3"><item x="2"/><item x="0"/><item h="1" x="1"/></items>"#
            )
        );
        assert!(table.contains(r#"<pageField fld="1" item="1" hier="-1"/>"#));
        assert!(table.contains(r#"name="PivotStyleMedium9""#));
        assert!(table.contains("fillDownLabels=\"1\""));
        assert_eq!(again.fields[0].hidden, ["South"]);

        // And back: the subtotal item returns, the extension says no.
        let mut back = again.clone();
        back.set_layout(zcel_core::PivotLayout::Compact);
        back.set_subtotals(zcel_core::PivotSubtotals::Top);
        back.set_repeat_labels(false);
        back.set_blank_rows(false);
        let table = patched_table(&table, &back).unwrap();
        let read = read_table(&table, Some(CACHE), sheet()).unwrap();
        assert_eq!(layout_of(&read), layout_of(&back));
        assert!(table.contains(r#"<item h="1" x="1"/><item t="default"/></items>"#));
        assert!(!table.contains("fillDownLabels=\"1\""));
        assert_eq!(read.layout(), Some(zcel_core::PivotLayout::Compact));

        // A definition written afresh says the same.
        let mut made = pivot.clone();
        made.set_subtotals(zcel_core::PivotSubtotals::Bottom);
        let xml = table_xml(&made, 3, true);
        let read = read_table(&xml, Some(&cache_xml(&made)), sheet()).unwrap();
        assert_eq!(layout_of(&read), layout_of(&made));
        assert_eq!(read.layout(), Some(zcel_core::PivotLayout::Tabular));
        assert!(!read.compact_data && !read.outline_data);
    }

    #[test]
    fn a_written_definition_reads_back_as_the_layout_it_was_given() {
        let mut pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        pivot.range = super::super::parse_range("B5:F20").unwrap();
        let xml = table_xml(&pivot, 7, true);
        let cache = cache_xml(&pivot);
        let again = read_table(&xml, Some(&cache), sheet()).unwrap();
        assert_eq!(again.range, pivot.range);
        assert_eq!(
            (again.rows, again.cols),
            (pivot.rows.clone(), pivot.cols.clone())
        );
        // The filter's item is named by where it is among its field's
        // items, which the cache lists.
        assert_eq!(again.filters, [(1, Some("Pears".to_owned()))]);
        assert!(
            xml.contains(r#"<pageField fld="1" item="1" hier="-1"/>"#),
            "{xml}"
        );
        assert!(xml.contains(r#"rowPageCount="1" colPageCount="1""#));
        assert!(cache.contains(r#"<sharedItems containsBlank="1" count="3"><s v="Apples"/><s v="Pears"/><m/></sharedItems>"#), "{cache}");
        assert_eq!(again.data, pivot.data);
        assert_eq!(again.style, pivot.style);
        assert_eq!(again.source, pivot.source);
        assert!(!again.col_grand_totals && again.row_grand_totals);
        assert!(!again.fields[2].subtotal);
        assert!(xml.contains(r#"cacheId="7""#));
        assert!(cache.contains(r#"refreshOnLoad="1""#));
        assert!(cache.contains(r#"sheet="Q1 &amp; Q2""#));
    }

    #[test]
    fn a_refreshed_table_keeps_its_parts_but_for_where_and_what_it_reads() {
        let mut pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        pivot.range = super::super::parse_range("A3:E19").unwrap();
        pivot.source.range = super::super::parse_range("A1:E14");
        pivot.source.sheet = Some("Data".to_owned());
        let table = patched_table(TABLE, &pivot).unwrap();
        assert!(table.contains(r#"<location ref="A3:E19" firstHeaderRow="1""#));
        assert!(table.contains(r#"rowPageCount="1""#));
        assert_eq!(table.len(), TABLE.len());
        let cache = refreshed_cache(CACHE, &pivot).unwrap();
        assert!(cache.contains(r#"<worksheetSource ref="A1:E14" sheet="Data"/>"#));
        assert!(cache.contains(r#"refreshOnLoad="1""#));
        assert!(cache.contains(r#"r:id="rId1""#));
        assert!(cache.contains(r#"<s v="North"/>"#));
    }
}
