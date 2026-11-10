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
    Aggregate, Book, DataField, PivotField, PivotLine, PivotSource, PivotStyleInfo, PivotTable,
    SheetId,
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
    pivot.row_grand_totals = flag(def, "rowGrandTotals", true);
    pivot.col_grand_totals = flag(def, "colGrandTotals", true);
    pivot.compact = flag(def, "compact", true);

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
        let on_axis = field.attr("axis").is_some();
        if on_axis && !flag(field, "compact", true) {
            pivot.compact = false;
        }
        let target = &mut pivot.fields[index];
        target.subtotal = flag(field, "defaultSubtotal", true);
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
    let kinds = |name: &str| -> Vec<PivotLine> {
        def.child(name)
            .into_iter()
            .flat_map(|items| items.all("i"))
            .map(|i| {
                let from = i.attr("r").and_then(|r| r.parse::<u8>().ok()).unwrap_or(0);
                match i.attr("t") {
                    Some("grand") => PivotLine::Grand,
                    Some("default" | "sum" | "count" | "avg" | "max" | "min") => {
                        PivotLine::Subtotal { level: from }
                    }
                    _ => PivotLine::Item {
                        level: from + (i.all("x").count() as u8).saturating_sub(1),
                    },
                }
            })
            .collect()
    };
    pivot.lines = kinds("rowItems");
    pivot.columns = kinds("colItems");
    let (rows, cols) = (on_axis("rowFields"), on_axis("colFields"));
    // The values as a field of their own belong across the top; down the
    // side is a layout zcel does not work out.
    if rows.contains(&-2) {
        pivot.unsupported = Some("its values are listed down the rows");
    }
    pivot.rows = fields(&rows);
    pivot.cols = fields(&cols);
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

/// The definition of a pivot table with just its layout, for Excel to
/// fill in when it refreshes on opening the file.
fn table_xml(pivot: &PivotTable, cache_id: u32) -> String {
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
        if !pivot.fields[index].subtotal {
            attrs.push_str(r#" defaultSubtotal="0""#);
        }
        if axis.is_some() {
            fields.push_str(&format!(
                r#"<pivotField{attrs} showAll="0"><items count="1"><item t="default"/></items></pivotField>"#
            ));
        } else {
            fields.push_str(&format!(r#"<pivotField{attrs} showAll="0"/>"#));
        }
    }
    let axis = |name: &str, list: &[usize], values: bool| -> String {
        let mut inner: String = list
            .iter()
            .map(|f| format!(r#"<field x="{f}"/>"#))
            .collect();
        let mut count = list.len();
        if values {
            inner.push_str(r#"<field x="-2"/>"#);
            count += 1;
        }
        if count == 0 {
            String::new()
        } else {
            format!(r#"<{name} count="{count}">{inner}</{name}>"#)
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
                .map(|(f, _)| format!(r#"<pageField fld="{f}" hier="-1"/>"#))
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
<pivotTableDefinition xmlns="{MAIN_NS}" name="{name}" cacheId="{cache_id}" applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="6" minRefreshableVersion="3" useAutoFormatting="1"{row_grand}{col_grand} itemPrintTitles="1" createdVersion="6" indent="0" outline="1" outlineData="1" multipleFieldFilters="0"><location ref="{range}" firstHeaderRow="1" firstDataRow="{first_data_row}" firstDataCol="{first_data_col}"/><pivotFields count="{count}">{fields}</pivotFields>{rows}{row_items}{cols}{col_items}{pages}<dataFields count="{data_count}">{data}</dataFields>{style}</pivotTableDefinition>"#,
        name = escape(&pivot.name),
        row_grand = grand("rowGrandTotals", pivot.row_grand_totals),
        col_grand = grand("colGrandTotals", pivot.col_grand_totals),
        range = pivot.range,
        first_data_row = pivot.header_rows.max(1),
        first_data_col = pivot.label_cols.max(1),
        count = pivot.fields.len(),
        rows = axis("rowFields", &pivot.rows, false),
        row_items = items("rowItems"),
        cols = axis(
            "colFields",
            &pivot.cols,
            pivot.cols.is_empty() && pivot.data.len() > 1
        ),
        col_items = items("colItems"),
        data_count = pivot.data.len(),
    )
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
        .map(|f| {
            format!(
                r#"<cacheField name="{}" numFmtId="0"><sharedItems/></cacheField>"#,
                escape(&f.name)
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

/// An existing cache definition, marked to refresh when the file opens
/// and reading from `source`.
fn refreshed_cache(xml: &str, source: &PivotSource) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    doc.root.set("refreshOnLoad", "1");
    for child in &mut doc.children {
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

/// An existing table definition with its cells at `range`.
fn moved_table(xml: &str, pivot: &PivotTable) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    for child in &mut doc.children {
        if local(&child.name) == "location" {
            let (mut tag, inner) = split_element(&child.xml)?;
            tag.set("ref", pivot.range.to_string());
            child.xml = tag.to_xml(inner);
        }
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
                        Some(table_xml(pivot, cache_id))
                    } else {
                        moved_table(&old, pivot)
                    };
                    if let Some(new) = new {
                        replaced.insert(part.clone(), new.into_bytes());
                    }
                    if let Some(cache_part) = &pivot.cache_part
                        && let Some(xml) = text(&mut zip, cache_part)
                        && let Some(new) = refreshed_cache(&xml, &pivot.source)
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
                    added.push((part.clone(), table_xml(pivot, cache_id).into_bytes()));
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
    fn layouts_zcel_does_not_work_out_are_noted() {
        let on_rows = TABLE.replace(
            r#"<rowFields count="1"><field x="0"/></rowFields>"#,
            r#"<rowFields count="2"><field x="0"/><field x="-2"/></rowFields>"#,
        );
        assert!(
            read_table(&on_rows, Some(CACHE), sheet())
                .unwrap()
                .unsupported
                .is_some()
        );
        let tabular = TABLE.replace(
            r#"<pivotField axis="axisRow" showAll="0">"#,
            r#"<pivotField axis="axisRow" compact="0" outline="0" showAll="0">"#,
        );
        assert!(!read_table(&tabular, Some(CACHE), sheet()).unwrap().compact);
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

    #[test]
    fn a_written_definition_reads_back_as_the_layout_it_was_given() {
        let mut pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        pivot.range = super::super::parse_range("B5:F20").unwrap();
        let xml = table_xml(&pivot, 7);
        let cache = cache_xml(&pivot);
        let again = read_table(&xml, Some(&cache), sheet()).unwrap();
        assert_eq!(again.range, pivot.range);
        assert_eq!(
            (again.rows, again.cols),
            (pivot.rows.clone(), pivot.cols.clone())
        );
        assert_eq!(
            again.filters,
            [(1, None)],
            "which item is for Excel to match"
        );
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
        let table = moved_table(TABLE, &pivot).unwrap();
        assert!(table.contains(r#"<location ref="A3:E19" firstHeaderRow="1""#));
        assert!(table.contains(r#"rowPageCount="1""#));
        assert_eq!(table.len(), TABLE.len());
        let cache = refreshed_cache(CACHE, &pivot.source).unwrap();
        assert!(cache.contains(r#"<worksheetSource ref="A1:E14" sheet="Data"/>"#));
        assert!(cache.contains(r#"refreshOnLoad="1""#));
        assert!(cache.contains(r#"r:id="rId1""#));
        assert!(cache.contains(r#"<s v="North"/>"#));
    }
}
