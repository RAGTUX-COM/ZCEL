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
    Aggregate, BaseItem, Book, DataField, DateUnit, FieldGroup, GroupBy, PIVOT_ANY, PIVOT_FOLDED,
    PivotDim, PivotField, PivotFormatKind, PivotLine, PivotNumFmt, PivotSource, PivotStyleInfo,
    PivotTable, SheetId, ShowAs,
};

use super::{
    CONTENT_TYPES, Child, Doc, Rels, STYLES, STYLES_ORDER, Tag, Types, WORKBOOK, WORKBOOK_ORDER,
    WORKBOOK_RELS, Zip, children, local, malformed, merge_children, rels_part, required,
    rewrite_zip, sheet_entries, split_element, text, zip_error,
};
use super::{pivot_filters, pivot_formats, pivot_options};
use crate::Error;
use crate::archive::Archive;
use crate::charts::Node;

const TABLE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotTable";
pub(super) const CACHE_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition";
const TABLE_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
const CACHE_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotCacheDefinition+xml";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub(super) const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub(super) const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const ZCEL_NS: &str = "https://zcel.org/2026/spreadsheet";
/// zcel's extension of a `pivotCacheDefinition`.
const REFRESH_EXT: &str = "{B7C6E3A4-5D0E-4F0B-9E57-2A1C8D94F6E1}";
/// The extension of a `pivotField` holding Excel 2010's settings.
const FIELD_EXT: &str = "{2946ED86-A175-432a-8AC1-64E0C546D7DE}";
/// The extension of a `dataField` holding the calculations Excel 2010
/// added to "Show Values As".
const DATA_EXT: &str = "{E15A36E0-9728-4e99-A89B-3F7291B0FE68}";

fn dir_of(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Every pivot table in the package on a sheet `sheet_named` knows.
/// `None` if the package cannot be read.
pub(crate) fn read(
    archive: &Archive,
    path: Option<&std::path::Path>,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<Vec<PivotTable>> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let styles = archive.read_entry(STYLES).unwrap_or_default();
    let formats = NumFmts::parse(&styles).codes;
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let dxfs = crate::styles::dxf_styles(
        &styles,
        &crate::styles::Palette::new(&styles, theme.as_deref()),
    );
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
                .and_then(|xml| read_table_in(&xml, cache.as_deref(), id, &formats, &dxfs))
            {
                pivot.source.book = cache.as_deref().and_then(source_id).and_then(|id| {
                    let rels = archive.read_entry(&rels_part(cache_part.as_ref()?))?;
                    super::links::source_book(&Rels::parse(&rels)?, &id, path)
                });
                pivot.part = Some(part);
                pivot.cache_part = cache_part;
                out.push(pivot);
            }
        }
    }
    Some(out)
}

/// The relationship by which a cache's definition names the workbook its
/// data is in, when that is another.
fn source_id(cache: &str) -> Option<String> {
    let start = cache.find("worksheetSource")?;
    let tag = &cache[start..start + cache[start..].find('>')?];
    let id = tag.split(":id=\"").nth(1)?;
    Some(id.split('"').next()?.to_owned())
}

pub(super) fn flag(node: &Node, key: &str, default: bool) -> bool {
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

/// The function of a subtotal a file marks `t`.
fn subtotal_function(t: &str) -> Option<Aggregate> {
    Aggregate::ALL.into_iter().find(|f| f.subtotal_name() == t)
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
            let level = from + (i.all("x").count() as u8).saturating_sub(1);
            match i.attr("t") {
                Some("grand") => PivotLine::Grand,
                Some("blank") => PivotLine::Blank { level: from },
                Some(t) if t == "default" || subtotal_function(t).is_some() => {
                    PivotLine::Subtotal {
                        level,
                        function: subtotal_function(t),
                    }
                }
                _ => PivotLine::Item { level },
            }
        })
        .collect()
}

/// `text` for an attribute, a line break and the like in Excel's escapes
/// (`_x000A_`), which an attribute would make a space of.
pub(super) fn escape(text: &str) -> String {
    super::escape(&crate::rich::escape_excel(text, &[]))
}

/// The text an attribute holds, Excel's escapes decoded.
fn plain(text: &str) -> String {
    crate::cells::unescape_excel(text).into_owned()
}

/// A part's elements with the text of every attribute as it reads.
pub(super) fn parsed(xml: &str) -> Option<Node> {
    fn decode(node: &mut Node) {
        for (_, value) in &mut node.attrs {
            if value.contains("_x") {
                *value = plain(value);
            }
        }
        node.children.iter_mut().for_each(decode);
    }
    let mut root = Node::parse(xml)?;
    decode(&mut root);
    Some(root)
}

/// The text a cache gives a value it lists or records (`<s v="North"/>`,
/// `<n v="5"/>`, `<m/>`), as zcel names items.
pub(super) fn cache_value_text(node: &Node) -> String {
    match (node.name.as_str(), node.attr("v")) {
        ("m", _) | (_, None) => "(blank)".to_owned(),
        // A date as the serial its records' cells hold.
        ("d", Some(v)) => cache_date(v).map_or_else(|| v.to_owned(), zcel_core::format_general),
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
    }
}

/// A pivot table on `sheet` from its part and its cache's definition.
#[cfg(test)]
fn read_table(xml: &str, cache: Option<&str>, sheet: SheetId) -> Option<PivotTable> {
    read_table_in(xml, cache, sheet, &HashMap::new(), &[])
}

/// The part of the cache the pivot table `part` reads.
pub(super) fn pivot_cache_of(zip: &mut Zip<'_>, part: &str) -> Option<String> {
    let rels = Rels::parse(&text(zip, &rels_part(part))?)?;
    let all = rels.all();
    let cache = all
        .iter()
        .find(|r| r.kind.ends_with("/pivotCacheDefinition"));
    cache.map(|r| r.part(dir_of(part)))
}

/// A pivot table on `sheet` from its part and its cache's definition, in
/// a file whose own number formats are `formats` (id and code) and whose
/// differential formats are `dxfs`.
fn read_table_in(
    xml: &str,
    cache: Option<&str>,
    sheet: SheetId,
    formats: &HashMap<u32, String>,
    dxfs: &[zcel_core::StylePatch],
) -> Option<PivotTable> {
    let root = parsed(xml)?;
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
    pivot.page_cols = match pivot.page_rows {
        0 => 0,
        _ => location
            .attr("colPageCount")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1),
    };
    // `rowGrandTotals` is the row of totals at the bottom, which Excel's
    // dialog and object model call the grand totals for columns.
    pivot.col_grand_totals = flag(def, "rowGrandTotals", true);
    pivot.row_grand_totals = flag(def, "colGrandTotals", true);
    pivot.autofit = flag(def, "useAutoFormatting", false);
    pivot.show_buttons = flag(def, "showDrill", true);
    pivot.show_headers = flag(def, "showHeaders", true);
    pivot.compact = flag(def, "compact", true);
    pivot.outline = flag(def, "outline", false);
    pivot.compact_data = flag(def, "compactData", true);
    pivot.outline_data = flag(def, "outlineData", false);
    pivot.grand_total_caption = def.attr("grandTotalCaption").map(str::to_owned);
    pivot.row_header_caption = def.attr("rowHeaderCaption").map(str::to_owned);
    pivot.col_header_caption = def.attr("colHeaderCaption").map(str::to_owned);
    // Drop zones in the grid, which are the classic layout.
    pivot.classic = flag(def, "gridDropZones", false);
    pivot.values_row = !def
        .at(&["extLst"])
        .into_iter()
        .flat_map(|e| e.all("ext"))
        .filter_map(|e| e.child("pivotTableDefinition"))
        .any(|d| flag(d, "hideValuesRow", false));
    // What new fields would repeat, for a field that does not say.
    let fill_down_default = def
        .at(&["extLst"])
        .into_iter()
        .flat_map(|e| e.all("ext"))
        .filter_map(|e| e.child("pivotTableDefinition"))
        .any(|d| flag(d, "fillDownLabelsDefault", false));

    // The cache: where the records come from, and each field's name and
    // the values it has taken.
    let cache = cache.and_then(parsed);
    let cache = cache.as_ref().and_then(|c| c.child("pivotCacheDefinition"));
    let mut shared: Vec<Vec<String>> = Vec::new();
    pivot.options = pivot_options::read(def, cache);
    pivot.labels_merged = pivot.options.merge_labels;
    if let Some(cache) = cache {
        pivot.refresh_on_open = refresh_asked(cache);
        if let Some(source) = cache.at(&["cacheSource", "worksheetSource"]) {
            pivot.source = PivotSource {
                book: None,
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
            let index = pivot.fields.len();
            let group = field.child("fieldGroup");
            pivot.fields.push(PivotField {
                name: field.attr("name").unwrap_or_default().to_owned(),
                subtotal: true,
                // A calculated field's formula, a grouped field's groups.
                formula: field.attr("formula").map(str::to_owned),
                group: group.and_then(|g| field_group(g, index)),
                database: flag(field, "databaseField", true),
                ..PivotField::default()
            });
            // A grouped field's items are its groups, which its table's
            // items name by their place.
            let listed = group
                .and_then(|g| g.child("groupItems"))
                .or_else(|| field.child("sharedItems"));
            shared.push(
                listed
                    .map(|items| items.children.iter().map(cache_value_text).collect())
                    .unwrap_or_default(),
            );
            if let (Some(target), Some(list)) = (pivot.fields.last_mut(), shared.last()) {
                target.cache_items.clone_from(list);
            }
        }
        // Items worked out from others (`Apples+Pears`), each naming its
        // field and its place in the field's list.
        for item in cache
            .child("calculatedItems")
            .into_iter()
            .flat_map(|c| c.all("calculatedItem"))
        {
            let reference = item.at(&["pivotArea", "references", "reference"]);
            let field = item
                .attr("field")
                .or_else(|| reference.and_then(|r| r.attr("field")))
                .and_then(|f| f.parse::<usize>().ok());
            let x = reference
                .and_then(|r| r.child("x"))
                .and_then(|x| x.attr("v"))
                .and_then(|v| v.parse::<usize>().ok());
            let (Some(field), Some(x), Some(formula)) = (field, x, item.attr("formula")) else {
                pivot.unsupported = Some("it has calculated items zcel cannot read");
                continue;
            };
            let Some(name) = shared.get(field).and_then(|l| l.get(x)).cloned() else {
                pivot.unsupported = Some("it has calculated items zcel cannot read");
                continue;
            };
            pivot.fields[field]
                .calculated_items
                .push(zcel_core::CalculatedItem {
                    name,
                    formula: formula.to_owned(),
                });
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
    // hidden ones, whether it shows subtotals and in which form. Each
    // field's `item`s by place, which pivot areas name them by.
    let mut listed: Vec<Vec<Option<String>>> = Vec::new();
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
        listed.push(
            field
                .child("items")
                .into_iter()
                .flat_map(|i| i.all("item"))
                .map(|item| {
                    let x = item.attr("x")?.parse::<usize>().ok()?;
                    shared[index].get(x).cloned()
                })
                .collect(),
        );
        target.functions =
            Aggregate::ALL.map(|f| flag(field, &format!("{}Subtotal", f.subtotal_name()), false));
        target.subtotal = flag(field, "defaultSubtotal", true) || target.functions.contains(&true);
        target.page_break = flag(field, "insertPageBreak", false);
        target.new_items = flag(field, "includeNewItemsInFilter", false);
        target.outline = flag(field, "outline", true);
        target.compact = flag(field, "compact", true);
        target.subtotal_top = flag(field, "subtotalTop", true);
        target.blank_row = flag(field, "insertBlankRow", false);
        target.repeat_labels = fill_down(field).unwrap_or(fill_down_default);
        target.show_all = flag(field, "showAll", true);
        target.multiple = flag(field, "multipleItemSelectionAllowed", false);
        // A caption of its own; the name it reads by stays the cache's.
        target.caption = field.attr("name").map(str::to_owned);
        if target.name.is_empty()
            && let Some(caption) = target.caption.take()
        {
            target.name = caption;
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
            if !flag(item, "sd", true) {
                target.collapsed.push(text.clone());
            }
            if let Some(name) = item.attr("n") {
                target.item_names.push((text.clone(), name.to_owned()));
            }
        }
        // A field not on an axis still knows its values.
        if target.items.is_empty() {
            target.items = shared[index].clone();
        }
    }
    // How each is sorted, by a line of the table perhaps, whose items are
    // now known; and filtered.
    let item_at = |field: usize, at: usize| {
        let item = listed.get(field)?.get(at)?.clone()?;
        Some((pivot.fields.get(field)?.name.clone(), item))
    };
    let sorts: Vec<_> = def
        .child("pivotFields")
        .into_iter()
        .flat_map(|f| f.all("pivotField"))
        .map(|field| pivot_filters::read_sort(field, &item_at))
        .collect();
    for (field, sort) in pivot.fields.iter_mut().zip(sorts) {
        field.sort = sort;
    }
    pivot.several_filters = flag(def, "multipleFieldFilters", true);
    if !pivot_filters::read_filters(def, &mut pivot) {
        pivot.unsupported = Some("it is filtered in a way zcel does not know");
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
    // A file may say anything: the filters take no more lines and columns
    // than there are filters, and the headings and labels no more than a
    // sheet has, so that the sums on them stay in range.
    let filters = pivot.filters.len() as u32;
    pivot.page_rows = pivot.page_rows.min(filters);
    pivot.page_cols = pivot.page_cols.min(filters);
    pivot.header_rows = pivot.header_rows.min(zcel_core::MAX_ROWS);
    pivot.label_cols = pivot.label_cols.min(zcel_core::MAX_COLS);
    for data in def
        .child("dataFields")
        .into_iter()
        .flat_map(|f| f.all("dataField"))
    {
        let Some(field) = data.attr("fld").and_then(|f| f.parse::<usize>().ok()) else {
            continue;
        };
        // How it is shown: `showDataAs`, or for the calculations Excel
        // 2010 added, its extension's `pivotShowAs`.
        let extended = data
            .at(&["extLst"])
            .into_iter()
            .flat_map(|e| e.all("ext"))
            .filter_map(|e| e.child("dataField"))
            .find_map(|d| d.attr("pivotShowAs"));
        let show_as = match extended.or_else(|| data.attr("showDataAs")) {
            None => Some(ShowAs::Normal),
            Some(name) => ShowAs::from_file(name),
        };
        let Some(show_as) = show_as else {
            pivot.unsupported = Some("a value is shown in a way zcel does not know");
            continue;
        };
        let number = |key: &str| data.attr(key).and_then(|v| v.parse::<u32>().ok());
        let function = data
            .attr("subtotal")
            .map_or(Some(Aggregate::Sum), Aggregate::from_file)?;
        let num_fmt = data
            .attr("numFmtId")
            .and_then(|id| id.parse::<u32>().ok())
            .map(|id| PivotNumFmt {
                id,
                code: formats
                    .get(&id)
                    .cloned()
                    .or_else(|| crate::layout::builtin_format(id).map(str::to_owned)),
            });
        pivot.data.push(DataField {
            field,
            name: data.attr("name").unwrap_or_default().to_owned(),
            function,
            num_fmt,
            show_as,
            base_field: number("baseField").unwrap_or(0) as usize,
            base_item: BaseItem::from_file(number("baseItem").unwrap_or(0)),
        });
    }
    pivot.value_formats_shown = pivot.data.iter().any(|d| d.num_fmt.is_some());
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
    pivot.formats = super::pivot_formats::read(def, &listed, dxfs);
    Some(pivot)
}

/// A serial from a cache's date (`2024-01-15T00:00:00`).
pub(crate) fn cache_date(text: &str) -> Option<f64> {
    let (date, time) = text.split_once('T').unwrap_or((text, "00:00:00"));
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    if !(0..=9999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&day) {
        return None;
    }
    let mut t = time.split(':').map(|p| p.parse::<f64>().ok());
    let (h, min, s) = (
        t.next().flatten().unwrap_or(0.),
        t.next().flatten().unwrap_or(0.),
        t.next().flatten().unwrap_or(0.),
    );
    let days = zcel_core::format::date_serial(y, m, day);
    // Files count these days without the 29th of February 1900 there never
    // was: their December 31, 1899 is Excel's January 1, 1900.
    let days = if days < 60. { days + 1. } else { days };
    Some(days + (h * 3600. + min * 60. + s) / 86_400.)
}

/// How field `index` of a cache groups values (its `fieldGroup`), when it
/// does: a field that only says another groups it (`par`) does not.
fn field_group(group: &Node, index: usize) -> Option<FieldGroup> {
    let base = group
        .attr("base")
        .and_then(|b| b.parse::<usize>().ok())
        .unwrap_or(index);
    let by = if let Some(range) = group.child("rangePr") {
        let number = |key: &str| range.attr(key).and_then(|v| v.parse::<f64>().ok());
        let (auto_start, auto_end) = (flag(range, "autoStart", true), flag(range, "autoEnd", true));
        let interval = number("groupInterval").unwrap_or(1.);
        match range.attr("groupBy").unwrap_or("range") {
            "range" => GroupBy::Numbers {
                start: number("startNum").unwrap_or(0.),
                end: number("endNum").unwrap_or(0.),
                interval,
                auto_start,
                auto_end,
            },
            unit => GroupBy::Dates {
                unit: DateUnit::from_file(unit)?,
                start: range.attr("startDate").and_then(cache_date)?,
                end: range.attr("endDate").and_then(cache_date)?,
                interval,
                auto_start,
                auto_end,
            },
        }
    } else {
        let discrete = group.child("discretePr")?;
        GroupBy::Items(
            discrete
                .all("x")
                .map(|x| x.attr("v").and_then(|v| v.parse().ok()).unwrap_or(0))
                .collect(),
        )
    };
    Some(FieldGroup { base, by })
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

/// Whether field `index` is on one of the table's axes: the rows, the
/// columns or the filters; or a slicer or a timeline filters by it, for which the file
/// lists its items the same way.
fn on_an_axis(pivot: &PivotTable, index: usize) -> bool {
    pivot.fields[index].sliced
        || pivot.rows.contains(&index)
        || pivot.cols.contains(&index)
        || pivot.filters.iter().any(|(f, _)| *f == index)
}

/// The values the cache lists for field `index`, as the save will have
/// them: the file's own, then those the field's items on an axis (and a
/// filter set to an item) need that they lack. A field the file's cache
/// lists no values for (a column of numbers no table has used as a field)
/// gets none unless the save lists its records' values first
/// ([`listed_in_records`]): its records hold their values, not where they
/// are in a list. `fresh` for a cache zcel writes whole.
fn cache_list(pivot: &PivotTable, index: usize, fresh: bool) -> Vec<String> {
    let field = &pivot.fields[index];
    let mut list = field.cache_items.clone();
    let mut add = |value: &str| {
        if !list.iter().any(|l| l == value) {
            list.push(value.to_owned());
        }
    };
    if on_an_axis(pivot, index) && (fresh || !field.cache_items.is_empty()) {
        let item = page_item(pivot, index);
        for value in field.items.iter().map(String::as_str).chain(item) {
            add(value);
        }
    }
    // Calculated items are listed wherever the field is.
    for item in &field.calculated_items {
        add(&item.name);
    }
    list
}

/// `pivot` with every value its hand-made groups' base field will list in
/// one of the groups: a value new in the data is in a group of its own
/// name, as Excel puts it. A cache whose groups leave out a value is one
/// Excel refuses to open.
fn with_whole_groups(mut pivot: PivotTable) -> PivotTable {
    if !pivot.refreshed {
        return pivot;
    }
    for index in 0..pivot.fields.len() {
        let Some(FieldGroup {
            base,
            by: GroupBy::Items(_),
        }) = pivot.fields[index].group
        else {
            continue;
        };
        let values = cache_list(&pivot, base, true);
        let field = &mut pivot.fields[index];
        let Some(FieldGroup {
            by: GroupBy::Items(of),
            ..
        }) = &mut field.group
        else {
            continue;
        };
        for value in values.into_iter().skip(of.len()) {
            let place = field.cache_items.iter().position(|i| *i == value);
            of.push(place.unwrap_or(field.cache_items.len()));
            if place.is_none() {
                field.cache_items.push(value);
            }
        }
    }
    pivot
}

/// The items a `pivotField` written afresh lists, in order: the field's
/// own (or, when it has none yet, the cache's), and the item a filter is
/// set to.
fn field_items(pivot: &PivotTable, index: usize, list: &[String]) -> Vec<String> {
    let field = &pivot.fields[index];
    let mut items = if field.items.is_empty() {
        list.to_vec()
    } else {
        field.items.clone()
    };
    if let Some(item) = page_item(pivot, index)
        && !items.iter().any(|i| i == item)
    {
        items.push(item.to_owned());
    }
    items
}

/// An `item` of a `pivotField`: the value at `x` in the cache's list, with
/// the name it is shown under, whether it is hidden, collapsed (`sd`) and a
/// calculated item (`f`), as Excel writes them.
fn item_xml(field: &PivotField, item: &str, x: usize) -> String {
    let mut attrs = String::new();
    if let Some((_, name)) = field.item_names.iter().find(|(i, _)| i == item) {
        attrs.push_str(&format!(r#" n="{}""#, escape(name)));
    }
    if field.hidden.iter().any(|h| h == item) {
        attrs.push_str(r#" h="1""#);
    }
    if field.collapsed.iter().any(|c| c == item) {
        attrs.push_str(r#" sd="0""#);
    }
    if field.calculated_items.iter().any(|c| c.name == item) {
        attrs.push_str(r#" f="1""#);
    }
    format!(r#"<item{attrs} x="{x}"/>"#)
}

/// The items of a field's subtotals, one or one for each function they go
/// by, collapsed where all its items are.
fn subtotal_items_xml(field: &PivotField) -> Vec<String> {
    let shut = if all_collapsed(field) {
        r#" sd="0""#
    } else {
        ""
    };
    let functions = field.subtotal_functions();
    let mut names: Vec<&str> = functions.iter().map(|f| f.subtotal_name()).collect();
    if names.is_empty() {
        names.push("default");
    }
    let item = |t: &&str| format!(r#"<item t="{t}"{shut}/>"#);
    names.iter().map(item).collect()
}

/// Whether the whole of `field` is collapsed.
fn all_collapsed(field: &PivotField) -> bool {
    !field.items.is_empty() && field.items.iter().all(|i| field.collapsed.contains(i))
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
    // The table with each field's items as its `pivotField` lists them,
    // which its lines and columns name them by.
    let mut listed = pivot.clone();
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
        if let Some(caption) = &pivot.fields[index].caption {
            attrs.push_str(&format!(r#" name="{}""#, escape(caption)));
        }
        if let Some(axis) = axis {
            attrs.push_str(&format!(r#" axis="{axis}""#));
        }
        if data {
            attrs.push_str(r#" dataField="1""#);
        }
        let field = &pivot.fields[index];
        // A calculated field goes only in the values.
        if field.formula.is_some() {
            attrs.push_str(r#" dragToRow="0" dragToCol="0" dragToPage="0""#);
        }
        for (key, value, default) in field_flags(field) {
            if value != default {
                attrs.push_str(&format!(r#" {key}="{}""#, u8::from(value)));
            }
        }
        for function in field.subtotal_functions() {
            attrs.push_str(&format!(r#" {}Subtotal="1""#, function.subtotal_name()));
        }
        let mut inner = String::new();
        // A field on an axis lists its items, by where each is in the
        // cache's list, when the cache can name them all (a filter's item
        // is named by its place among them); and a field's subtotal is an
        // item of its own.
        let mut items: Vec<String> = Vec::new();
        // A field that groups another's values, or whose values another
        // groups, or with calculated items, lists its items off the axes
        // too, as Excel writes it.
        // So does one a slicer filters by.
        let grouping = pivot.fields[index].group.is_some()
            || pivot.fields[index].sliced
            || !pivot.fields[index].calculated_items.is_empty()
            || pivot
                .fields
                .iter()
                .any(|f| f.group.as_ref().is_some_and(|g| g.base == index));
        if axis.is_some() || grouping {
            let list = cache_list(pivot, index, fresh);
            let order = field_items(pivot, index, &list);
            let xs: Option<Vec<usize>> = order
                .iter()
                .map(|i| list.iter().position(|l| l == i))
                .collect();
            if let Some(xs) = xs {
                if let Some(at) =
                    page_item(pivot, index).and_then(|item| order.iter().position(|i| i == item))
                {
                    page_at.insert(index, at);
                }
                items = order
                    .iter()
                    .zip(&xs)
                    .map(|(item, x)| item_xml(field, item, *x))
                    .collect();
                // A value the data has no more is listed as missing:
                // Excel falls over a field that leaves one out.
                let gone = (0..list.len()).filter(|x| !xs.contains(x));
                items.extend(gone.map(|x| format!(r#"<item m="1" x="{x}"/>"#)));
                listed.fields[index].items = order;
            } else {
                // Its lines cannot name items it does not list.
                listed.fields[index].items.clear();
            }
        }
        if (axis.is_some() || grouping) && field.subtotal {
            items.extend(subtotal_items_xml(field));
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
    // Nothing down the side, across the top or summed: Excel writes such
    // a table with no items and no value fields, its body starting where
    // its range does (and with no header row under filters alone).
    let bare = pivot.rows.is_empty() && pivot.cols.is_empty() && pivot.data.is_empty();
    // The lines and columns as zcel laid them out, when it has and the
    // fields on that axis list their items; else just a grand total, for
    // Excel to fill in when it refreshes the table on opening the file.
    let items = |name: &str, lines: &[PivotLine], keys: &[Vec<String>], dims: &[PivotDim]| {
        let named = dims.iter().all(|d| match d {
            PivotDim::Field(f) => !listed.fields[*f].items.is_empty(),
            PivotDim::Values => true,
        });
        if bare {
            // A table with no fields on it has no lines or columns.
            String::new()
        } else if lines.is_empty() && dims.is_empty() {
            // An axis with no fields is one line of no item.
            format!(r#"<{name} count="1"><i/></{name}>"#)
        } else if lines.is_empty() || !named {
            format!(r#"<{name} count="1"><i t="grand"><x/></i></{name}>"#)
        } else {
            items_xml(name, lines, keys, &listed, dims)
        }
    };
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
            let format = d
                .num_fmt
                .as_ref()
                .map_or_else(String::new, |f| format!(r#" numFmtId="{}""#, f.id));
            let shown = if d.show_as == ShowAs::Normal || d.show_as.is_extended() {
                String::new()
            } else {
                format!(r#" showDataAs="{}""#, d.show_as.file_name())
            };
            let tag = format!(
                r#"<dataField name="{}" fld="{}"{function}{shown} baseField="{}" baseItem="{}"{format}"#,
                escape(&d.name),
                d.field,
                d.base_field,
                d.base_item.file_value()
            );
            if d.show_as.is_extended() {
                format!(
                    r#"{tag}><extLst><ext uri="{DATA_EXT}" xmlns:x14="{X14_NS}"><x14:dataField pivotShowAs="{}"/></ext></extLst></dataField>"#,
                    d.show_as.file_name()
                )
            } else {
                format!("{tag}/>")
            }
        })
        .collect();
    let style = style_xml(&pivot.style);
    let grand = |key: &str, on: bool| {
        if on {
            String::new()
        } else {
            format!(r#" {key}="0""#)
        }
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotTableDefinition xmlns="{MAIN_NS}" name="{name}" cacheId="{cache_id}"{data_place} applyNumberFormats="0" applyBorderFormats="0" applyFontFormats="0" applyPatternFormats="0" applyAlignmentFormats="0" applyWidthHeightFormats="1" dataCaption="Values" updatedVersion="6" minRefreshableVersion="3"{buttons}{autofit}{row_grand}{col_grand} createdVersion="6"{headers}{forms} multipleFieldFilters="0"><location ref="{range}" firstHeaderRow="{first_header_row}" firstDataRow="{first_data_row}" firstDataCol="{first_data_col}"{page_counts}/><pivotFields count="{count}">{fields}</pivotFields>{rows}{row_items}{cols}{col_items}{pages}{data}{style}</pivotTableDefinition>"#,
        name = escape(&pivot.name),
        forms = table_flags(pivot)
            .into_iter()
            .filter(|(_, value, default)| value != default)
            .map(|(key, value, _)| format!(r#" {key}="{}""#, u8::from(value)))
            .collect::<String>(),
        autofit = if pivot.autofit {
            r#" useAutoFormatting="1""#
        } else {
            ""
        },
        buttons = grand("showDrill", pivot.show_buttons),
        headers = grand("showHeaders", pivot.show_headers),
        row_grand = grand("rowGrandTotals", pivot.col_grand_totals),
        col_grand = grand("colGrandTotals", pivot.row_grand_totals),
        range = pivot.range,
        first_header_row = first_header_row(pivot),
        first_data_row = if bare && !pivot.filters.is_empty() && !pivot.classic {
            0
        } else {
            pivot.header_rows.max(1)
        },
        // Nothing down the side has no column of labels, but for the name
        // of the one value field beside its columns.
        first_data_col = if pivot.row_dims().is_empty() {
            pivot.label_cols.min(1)
        } else {
            pivot.label_cols.max(1)
        },
        count = pivot.fields.len(),
        data_place = data_place(pivot),
        page_counts = if pivot.filters.is_empty() {
            String::new()
        } else {
            let (rows, cols) = page_counts(pivot);
            format!(r#" rowPageCount="{rows}" colPageCount="{cols}""#)
        },
        rows = axis("rowFields", &pivot.row_dims()),
        row_items = items(
            "rowItems",
            &pivot.lines,
            &pivot.line_keys,
            &pivot.row_dims()
        ),
        cols = axis("colFields", &pivot.col_dims()),
        col_items = items(
            "colItems",
            &pivot.columns,
            &pivot.column_keys,
            &pivot.col_dims()
        ),
        data = if pivot.data.is_empty() {
            String::new()
        } else {
            format!(
                r#"<dataFields count="{}">{data}</dataFields>"#,
                pivot.data.len()
            )
        },
    )
}

/// How many lines the filters above a table take, and how many of them
/// are side by side.
fn page_counts(pivot: &PivotTable) -> (u32, u32) {
    match (pivot.page_rows, pivot.page_cols) {
        (0, _) => (pivot.filters.len() as u32, 1),
        (rows, cols) => (rows, cols.max(1)),
    }
}

/// The row of a table its headings start on (`firstHeaderRow`), counted
/// from its first: 1 under the row with the value field's name and "Column
/// Labels", 0 where a table has none, or nothing but filters.
fn first_header_row(pivot: &PivotTable) -> u32 {
    let bare = pivot.rows.is_empty() && pivot.cols.is_empty() && pivot.data.is_empty();
    // Several value fields alone, without the row over them.
    let spread = pivot.cols.is_empty() && pivot.values_shown() && !pivot.data_on_rows;
    if bare && !pivot.filters.is_empty() && !pivot.classic {
        0
    } else if pivot.classic && pivot.header_rows == 2 && pivot.col_dims().is_empty() {
        // Under the value field's name, which is on a row of its own.
        2
    } else if spread && pivot.header_rows == 1 {
        0
    } else if bare || pivot.show_headers || pivot.header_rows > pivot.col_dims().len() as u32 {
        1
    } else {
        0
    }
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
/// `dates` are the values of each field others group as dates, from the
/// data, which Excel needs listed to group them.
fn cache_xml(pivot: &PivotTable, dates: &HashMap<usize, Vec<f64>>) -> String {
    let fields: String = (0..pivot.fields.len())
        .map(|i| cache_field_xml(pivot, i, dates))
        .collect();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<pivotCacheDefinition xmlns="{MAIN_NS}" xmlns:r="{R_NS}" refreshOnLoad="1" refreshedBy="zcel" createdVersion="6" refreshedVersion="6" minRefreshableVersion="3" recordCount="0"><cacheSource type="worksheet"><worksheetSource{}/></cacheSource><cacheFields count="{}">{fields}</cacheFields>{}</pivotCacheDefinition>"#,
        source_attrs(&pivot.source),
        pivot.fields.len(),
        calculated_items_xml(pivot, true).unwrap_or_default()
    );
    let xml = Doc::parse(&xml).map_or(xml, |mut doc| {
        pivot_options::put_in_cache(&mut doc.root, &pivot.options);
        doc.to_xml()
    });
    with_refresh_asked(&xml, pivot.refresh_on_open)
}

/// A cache definition zcel wrote, which Excel is to refresh on opening the
/// file for its records are behind (`refreshOnLoad`), saying in an
/// extension of zcel's whether that is also what the tables ask for
/// (`asked`: Refresh data when opening the file). Excel passes the
/// extension over.
fn with_refresh_asked(xml: &str, asked: bool) -> String {
    let Some(mut doc) = Doc::parse(xml) else {
        return xml.to_owned();
    };
    let list = doc.children.iter().position(|c| local(&c.name) == "extLst");
    let mut exts: Vec<String> = Vec::new();
    if let Some(at) = list {
        let old = doc.children.remove(at);
        let kept = children(&old.xml).into_iter().map(|c| c.xml);
        exts.extend(kept.filter(|e| !e.contains(REFRESH_EXT)));
    }
    if !asked {
        exts.push(format!(
            r#"<ext uri="{REFRESH_EXT}" xmlns:zcel="{ZCEL_NS}"><zcel:pivotCacheDefinition refreshOnLoad="0"/></ext>"#
        ));
    }
    if !exts.is_empty() {
        doc.children.push(Child {
            name: "extLst".to_owned(),
            xml: format!("<extLst>{}</extLst>", exts.concat()),
        });
    }
    doc.to_xml()
}

/// A cache definition with the extension `ext` before its others.
pub(super) fn with_ext(xml: &str, ext: &str) -> String {
    match xml.contains("<extLst>") {
        true => xml.replacen("<extLst>", &format!("<extLst>{ext}"), 1),
        false => xml.replace(
            "</pivotCacheDefinition>",
            &format!("<extLst>{ext}</extLst></pivotCacheDefinition>"),
        ),
    }
}

/// Whether the tables of a cache are refreshed when the file opens.
fn refresh_asked(cache: &Node) -> bool {
    let own = cache.child("extLst").into_iter().flat_map(|e| e.all("ext"));
    let denied = own
        .filter_map(|e| e.child("pivotCacheDefinition"))
        .any(|d| !flag(d, "refreshOnLoad", true));
    flag(cache, "refreshOnLoad", false) && !denied
}

/// The order of a cache definition's children.
const CACHE_ORDER: &[&str] = &[
    "cacheSource",
    "cacheFields",
    "cacheHierarchies",
    "kpis",
    "tupleCache",
    "calculatedItems",
    "calculatedMembers",
    "dimensions",
    "measureGroups",
    "maps",
    "extLst",
];

/// Each calculated item of `pivot` as a cache names it: the field, the
/// item's place in the field's list, and its formula.
fn calculated_list(pivot: &PivotTable, fresh: bool) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for (f, field) in pivot.fields.iter().enumerate() {
        let list = cache_list(pivot, f, fresh);
        for item in &field.calculated_items {
            if let Some(x) = list.iter().position(|i| *i == item.name) {
                out.push((f, x, item.formula.clone()));
            }
        }
    }
    out
}

/// The calculated items a cache's `calculatedItems` lists, as
/// [`calculated_list`] gives them.
fn calculated_list_in(xml: &str) -> Vec<(usize, usize, String)> {
    let Some(node) = parsed(xml) else {
        return Vec::new();
    };
    node.child("calculatedItems")
        .into_iter()
        .flat_map(|c| c.all("calculatedItem"))
        .filter_map(|item| {
            let reference = item.at(&["pivotArea", "references", "reference"]);
            let field = item
                .attr("field")
                .or_else(|| reference.and_then(|r| r.attr("field")))?
                .parse()
                .ok()?;
            let x = reference?.child("x")?.attr("v")?.parse().ok()?;
            Some((field, x, item.attr("formula")?.to_owned()))
        })
        .collect()
}

/// A cache's `calculatedItems`, as Excel writes them: each item's formula
/// and the field and place in its list it is; `None` when there are none.
fn calculated_items_xml(pivot: &PivotTable, fresh: bool) -> Option<String> {
    let list = calculated_list(pivot, fresh);
    if list.is_empty() {
        return None;
    }
    let items: String = list
        .iter()
        .map(|(f, x, formula)| {
            format!(
                r#"<calculatedItem formula="{}"><pivotArea cacheIndex="1" outline="0" fieldPosition="0"><references count="1"><reference field="{f}" count="1"><x v="{x}"/></reference></references></pivotArea></calculatedItem>"#,
                escape(formula)
            )
        })
        .collect();
    Some(format!(
        r#"<calculatedItems count="{}">{items}</calculatedItems>"#,
        list.len()
    ))
}

/// A cache's date from a serial, as Excel writes one.
pub(crate) fn cache_date_text(serial: f64) -> String {
    // The day after the last there is, which ends a run of days, is the last.
    let serial = if serial >= 2_958_466. {
        2_958_465.
    } else {
        serial
    };
    let Some(d) = zcel_core::format::serial_to_datetime(serial) else {
        return "1899-12-30T00:00:00".to_owned();
    };
    // The first days as the calendar has them (see `cache_date`).
    let (year, month, day) = match (serial + 0.5 / 86_400.).floor() as u32 {
        n @ 0..=1 => (1899, 12, 30 + n),
        n @ 2..=32 => (1900, 1, n - 1),
        n @ 33..=60 => (1900, 2, n - 32),
        _ => (d.year, d.month, d.day),
    };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        d.hour, d.minute, d.second
    )
}

/// The field grouping field `index`'s items (the `par` of its
/// `fieldGroup`): the next field up of those grouping them by hand, or
/// the last field grouping its values by dates.
fn group_parent(pivot: &PivotTable, index: usize) -> Option<usize> {
    pivot.hand_parent(index).or_else(|| {
        (0..pivot.fields.len()).rev().find(|f| {
            *f != index
                && pivot.fields[*f]
                    .group
                    .as_ref()
                    .is_some_and(|g| g.base == index && !matches!(g.by, GroupBy::Items(_)))
        })
    })
}

/// The `fieldGroup` of cache field `index`, as Excel writes it: how it
/// groups values (`base`, `rangePr` or `discretePr`, `groupItems`) and
/// which field groups its own (`par`); `None` when it has neither.
fn field_group_xml(pivot: &PivotTable, index: usize) -> Option<String> {
    let field = &pivot.fields[index];
    let par = group_parent(pivot, index).map_or_else(String::new, |p| format!(r#" par="{p}""#));
    let Some(group) = &field.group else {
        return (!par.is_empty()).then(|| format!("<fieldGroup{par}/>"));
    };
    let flag = |key: &str, on: bool| {
        if on {
            String::new()
        } else {
            format!(r#" {key}="0""#)
        }
    };
    let how = match &group.by {
        GroupBy::Numbers {
            start,
            end,
            interval,
            auto_start,
            auto_end,
        } => format!(
            r#"<rangePr{}{} startNum="{start}" endNum="{end}" groupInterval="{interval}"/>"#,
            flag("autoStart", *auto_start),
            flag("autoEnd", *auto_end)
        ),
        GroupBy::Dates {
            unit,
            start,
            end,
            interval,
            auto_start,
            auto_end,
        } => format!(
            r#"<rangePr{}{} groupBy="{}" startDate="{}" endDate="{}"{}/>"#,
            flag("autoStart", *auto_start),
            flag("autoEnd", *auto_end),
            unit.file_name(),
            cache_date_text(*start),
            cache_date_text(*end),
            if *interval == 1. {
                String::new()
            } else {
                format!(r#" groupInterval="{interval}""#)
            }
        ),
        GroupBy::Items(of) => format!(
            r#"<discretePr count="{}">{}</discretePr>"#,
            of.len(),
            of.iter()
                .map(|x| format!(r#"<x v="{x}"/>"#))
                .collect::<String>()
        ),
    };
    let names: String = field
        .cache_items
        .iter()
        .map(|n| format!(r#"<s v="{}"/>"#, escape(n)))
        .collect();
    Some(format!(
        r#"<fieldGroup{par} base="{}">{how}<groupItems count="{}">{names}</groupItems></fieldGroup>"#,
        group.base,
        field.cache_items.len()
    ))
}

/// A cache field written afresh for field `index`: a column of the data
/// with the values it lists, a calculated field with its formula, or a
/// field grouping another's values. Dates others group are listed from
/// `dates`.
fn cache_field_xml(pivot: &PivotTable, index: usize, dates: &HashMap<usize, Vec<f64>>) -> String {
    let field = &pivot.fields[index];
    let name = escape(&field.name);
    if let Some(formula) = &field.formula {
        return format!(
            r#"<cacheField name="{name}" numFmtId="0" formula="{}" databaseField="0"/>"#,
            escape(formula)
        );
    }
    let group = field_group_xml(pivot, index).unwrap_or_default();
    if !field.database {
        return format!(
            r#"<cacheField name="{name}" numFmtId="0" databaseField="0">{group}</cacheField>"#
        );
    }
    // Numbers grouped in place list no values of their own here: Excel
    // lists them when it refreshes the cache on opening the file. Dates
    // others group are listed, as Excel lists them (it opens no file
    // whose grouped dates it cannot see), the last a day on.
    let shared = if let Some(values) = dates.get(&index).filter(|v| !v.is_empty()) {
        let least = values.iter().copied().fold(f64::INFINITY, f64::min);
        let most = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let listed: String = values
            .iter()
            .map(|d| format!(r#"<d v="{}"/>"#, cache_date_text(*d)))
            .collect();
        format!(
            r#"<sharedItems containsSemiMixedTypes="0" containsNonDate="0" containsDate="1" containsString="0" minDate="{}" maxDate="{}" count="{}">{listed}</sharedItems>"#,
            cache_date_text(least),
            cache_date_text(most.floor() + 1.),
            values.len()
        )
    } else if field.group.as_ref().is_some_and(|g| g.base == index) {
        r#"<sharedItems containsSemiMixedTypes="0" containsString="0" containsNumber="1"/>"#
            .to_owned()
    } else {
        shared_items_xml(&cache_list(pivot, index, true), field)
    };
    format!(r#"<cacheField name="{name}" numFmtId="0">{shared}{group}</cacheField>"#)
}

/// A cache's `cacheFields` with `pivot`'s fields: the file's own for each
/// field it has by name, its `fieldGroup` written afresh where zcel's
/// grouping differs from it, and fields zcel added (groups, calculated
/// fields) written afresh. Fields zcel took away go.
fn with_fields(xml: &str, pivot: &PivotTable) -> Option<String> {
    let (mut tag, _) = split_element(xml)?;
    let theirs = children(xml);
    let name_of = |c: &Child| {
        Tag::parse(&c.xml)
            .and_then(|t| t.get("name"))
            .map(|n| plain(&n))
    };
    let mut out = Vec::new();
    for (i, field) in pivot.fields.iter().enumerate() {
        let Some(kept) = theirs
            .iter()
            .find(|c| name_of(c).as_deref() == Some(field.name.as_str()))
        else {
            out.push(cache_field_xml(pivot, i, &HashMap::new()));
            continue;
        };
        let read = parsed(&kept.xml);
        let node = read.as_ref().and_then(|n| n.child("cacheField"));
        // A calculated field whose formula zcel changed is written afresh.
        if field.formula.is_some()
            && node.and_then(|n| n.attr("formula")) != field.formula.as_deref()
        {
            out.push(cache_field_xml(pivot, i, &HashMap::new()));
            continue;
        }
        let their_group = node.and_then(|n| n.child("fieldGroup"));
        let same = their_group.and_then(|g| field_group(g, i)) == field.group
            && their_group
                .and_then(|g| g.attr("par"))
                .and_then(|p| p.parse::<usize>().ok())
                == group_parent(pivot, i);
        if same {
            out.push(kept.xml.clone());
            continue;
        }
        let (field_tag, _) = split_element(&kept.xml)?;
        let mut parts: Vec<String> = children(&kept.xml)
            .into_iter()
            .filter(|c| local(&c.name) != "fieldGroup")
            .map(|c| c.xml)
            .collect();
        let at = parts
            .iter()
            .position(|p| p.starts_with("<mpMap") || p.starts_with("<extLst"))
            .unwrap_or(parts.len());
        if let Some(group) = field_group_xml(pivot, i) {
            parts.insert(at, group);
        }
        out.push(field_tag.to_xml(&parts.concat()));
    }
    tag.set("count", out.len().to_string());
    Some(tag.to_xml(&out.concat()))
}

/// A value as a cache lists it among a field's shared items: a
/// calculated item of `field` marked so (`f`).
fn shared_item(value: &str, field: &PivotField) -> String {
    if field.calculated_items.iter().any(|c| c.name == value) {
        format!(r#"<s v="{}" f="1"/>"#, escape(value))
    } else if value == "(blank)" {
        "<m/>".to_owned()
    } else if value.parse::<f64>().is_ok_and(f64::is_finite) {
        format!(r#"<n v="{value}"/>"#)
    } else {
        format!(r#"<s v="{}"/>"#, escape(value))
    }
}

/// A cache field's `sharedItems` listing `list`, the values of `field`,
/// saying what kinds of value they are as Excel does.
fn shared_items_xml(list: &[String], field: &PivotField) -> String {
    if list.is_empty() {
        return "<sharedItems/>".to_owned();
    }
    let number = |v: &String| v.parse::<f64>().is_ok_and(f64::is_finite);
    let numbers = list.iter().filter(|v| number(v)).count();
    let blanks = list.iter().filter(|v| *v == "(blank)").count();
    let strings = list.len() - numbers - blanks;
    let mut attrs = String::new();
    if strings == 0 {
        if blanks == 0 {
            attrs.push_str(r#" containsSemiMixedTypes="0""#);
        }
        attrs.push_str(r#" containsString="0""#);
    }
    if numbers > 0 {
        attrs.push_str(if strings > 0 {
            r#" containsMixedTypes="1" containsNumber="1""#
        } else {
            r#" containsNumber="1""#
        });
    }
    if numbers > 0 && list.iter().filter(|v| number(v)).all(|v| whole_number(v)) {
        attrs.push_str(r#" containsInteger="1""#);
    }
    if blanks > 0 {
        attrs.push_str(r#" containsBlank="1""#);
    }
    let items: String = list.iter().map(|v| shared_item(v, field)).collect();
    format!(
        r#"<sharedItems{attrs} count="{}">{items}</sharedItems>"#,
        list.len()
    )
}

/// Whether the number `text` is a whole one.
fn whole_number(text: &str) -> bool {
    text.parse::<f64>().is_ok_and(|n| n.fract() == 0.)
}

/// Says in a `sharedItems` tag what kinds of value `added` brings to
/// those it lists: Excel opens no file whose cache lists a blank or a
/// number its tag does not speak of.
fn say_kinds(tag: &mut Tag, added: &[String]) {
    let any = |start: &str| added.iter().any(|v| v.starts_with(start));
    let (texts, blanks) = (any("<s "), any("<m"));
    let (numbers, dates) = (any("<n "), any("<d "));
    let had_text = tag_flag(tag, "containsString", true);
    let had_number = tag_flag(tag, "containsNumber", false);
    let had_date = tag_flag(tag, "containsDate", false);
    set_flag(
        tag,
        "containsBlank",
        blanks || tag_flag(tag, "containsBlank", false),
        false,
    );
    if texts || blanks {
        tag.remove("containsSemiMixedTypes");
    }
    if texts {
        tag.remove("containsString");
    }
    if texts || numbers {
        tag.remove("containsNonDate");
    }
    set_flag(tag, "containsNumber", numbers || had_number, false);
    set_flag(tag, "containsDate", dates || had_date, false);
    let kinds = [texts || had_text, numbers || had_number, dates || had_date];
    if kinds.iter().filter(|on| **on).count() > 1 {
        tag.set("containsMixedTypes", "1");
    }
    // That all are whole is said if they are, and only then.
    if numbers {
        let all = (added.iter())
            .filter_map(|v| v.strip_prefix(r#"<n v=""#)?.strip_suffix(r#""/>"#))
            .all(whole_number);
        let had = !had_number || tag_flag(tag, "containsInteger", false);
        set_flag(tag, "containsInteger", all && had, false);
        for key in ["minValue", "maxValue"] {
            tag.remove(key);
        }
    }
    if dates || numbers {
        for key in ["minDate", "maxDate"] {
            tag.remove(key);
        }
    }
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
                    let field = &pivot.fields[i];
                    // Among dates a number is one.
                    let dates = tag_flag(&items_tag, "containsDate", false);
                    let added: Vec<String> = (list[had..].iter())
                        .map(|v| match v.parse::<f64>() {
                            Ok(n) if dates && n.is_finite() => {
                                format!(r#"<d v="{}"/>"#, cache_date_text(n))
                            }
                            _ => shared_item(v, field),
                        })
                        .collect();
                    say_kinds(&mut items_tag, &added);
                    Some(items_tag.to_xml(&format!("{inner}{}", added.concat())))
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
    pivot_options::put_in_cache(&mut doc.root, &pivot.options);
    for child in &mut doc.children {
        if local(&child.name) == "cacheFields" {
            child.xml = with_page_values(&child.xml, pivot)?;
            child.xml = with_fields(&child.xml, pivot)?;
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
    // The calculated items as the table has them, the file's own kept
    // where they are the same.
    let theirs = doc.child("calculatedItems").map(|c| c.xml.clone());
    let same = theirs.as_deref().map_or_else(Vec::new, calculated_list_in)
        == calculated_list(pivot, false);
    if !same {
        let ours: Vec<String> = calculated_items_xml(pivot, false).into_iter().collect();
        let replace = std::collections::BTreeMap::from([("calculatedItems", ours)]);
        doc.children = merge_children(&doc.children, &replace, CACHE_ORDER)
            .into_iter()
            .map(|xml| Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            })
            .collect();
    }
    Some(with_refresh_asked(&doc.to_xml(), pivot.refresh_on_open))
}

/// The layout attributes of a table definition: name, value, default.
fn table_flags(pivot: &PivotTable) -> [(&'static str, bool, bool); 5] {
    [
        ("compact", pivot.compact, true),
        ("compactData", pivot.compact_data, true),
        ("outline", pivot.outline, false),
        ("outlineData", pivot.outline_data, false),
        ("gridDropZones", pivot.classic, false),
    ]
}

/// The layout attributes of a `pivotField`, in the order Excel writes
/// them: name, value, default.
fn field_flags(field: &PivotField) -> [(&'static str, bool, bool); 9] {
    [
        ("compact", field.compact, true),
        ("outline", field.outline, true),
        ("subtotalTop", field.subtotal_top, true),
        ("multipleItemSelectionAllowed", field.multiple, false),
        ("showAll", field.show_all, true),
        ("insertBlankRow", field.blank_row, false),
        ("insertPageBreak", field.page_break, false),
        ("includeNewItemsInFilter", field.new_items, false),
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
pub(super) fn set_flag(tag: &mut Tag, key: &str, want: bool, default: bool) {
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
    // The kinds of subtotal it asks for, before and after.
    let kinds = |tag: &Tag| -> Vec<&'static str> {
        let on = |f: &Aggregate| tag_flag(tag, &format!("{}Subtotal", f.subtotal_name()), false);
        let own: Vec<_> = Aggregate::ALL.into_iter().filter(on).collect();
        match (own.is_empty(), tag_flag(tag, "defaultSubtotal", true)) {
            (true, true) => vec!["default"],
            (true, false) => Vec::new(),
            _ => own.iter().map(|f| f.subtotal_name()).collect(),
        }
    };
    let had = kinds(&tag);
    for (f, on) in Aggregate::ALL.into_iter().zip(field.functions) {
        let on = on && field.subtotal;
        set_flag(
            &mut tag,
            &format!("{}Subtotal", f.subtotal_name()),
            on,
            false,
        );
    }
    for (key, value, default) in field_flags(field) {
        set_flag(&mut tag, key, value, default);
    }
    let same = had == kinds(&tag);
    let had_fill = parsed(xml)
        .as_ref()
        .and_then(|doc| fill_down(doc.child("pivotField")?))
        .unwrap_or(false);
    if same && had_fill == field.repeat_labels {
        return Some(tag.to_xml(inner));
    }
    let mut parts: Vec<String> = children(xml).into_iter().map(|c| c.xml).collect();
    if !same {
        for part in &mut parts {
            if Tag::parse(part).is_none_or(|t| local(&t.name) != "items") {
                continue;
            }
            let (mut items_tag, _) = split_element(part)?;
            let mut items: Vec<String> = children(part).into_iter().map(|c| c.xml).collect();
            items.retain(|x| Tag::parse(x).is_none_or(|t| t.get("t").is_none()));
            if field.subtotal {
                items.extend(subtotal_items_xml(field));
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

/// A `pivotField` with the items `field` has collapsed marked so
/// (`sd="0"`) and no others; `list` is the cache's values its items name.
fn with_collapsed(xml: &str, field: &PivotField, list: &[String]) -> Option<String> {
    let (tag, inner) = split_element(xml)?;
    let mut changed = false;
    let parts: Vec<String> = children(xml)
        .into_iter()
        .map(|part| {
            if local(&part.name) != "items" {
                return Some(part.xml);
            }
            let (items_tag, _) = split_element(&part.xml)?;
            let items: Vec<String> = children(&part.xml)
                .into_iter()
                .map(|item| {
                    let (mut t, rest) = split_element(&item.xml)?;
                    let text = t
                        .get("x")
                        .and_then(|x| x.parse::<usize>().ok())
                        .and_then(|x| list.get(x));
                    let shown = match text {
                        Some(text) => !field.collapsed.contains(text),
                        None => !all_collapsed(field),
                    };
                    if tag_flag(&t, "sd", true) == shown {
                        return Some(item.xml);
                    }
                    changed = true;
                    set_flag(&mut t, "sd", shown, true);
                    Some(t.to_xml(rest))
                })
                .collect::<Option<_>>()?;
            Some(items_tag.to_xml(&items.concat()))
        })
        .collect::<Option<_>>()?;
    Some(if changed {
        tag.to_xml(&parts.concat())
    } else {
        tag.to_xml(inner)
    })
}

/// The attributes of a table definition's root that zcel writes from its
/// layout; a definition written afresh over a file's keeps the rest of
/// the file's (its captions for the grand totals and the row labels, its
/// options).
const TABLE_KEYS: &[&str] = &[
    "name",
    "cacheId",
    "dataOnRows",
    "dataPosition",
    "rowGrandTotals",
    "colGrandTotals",
    "useAutoFormatting",
    "showDrill",
    "showHeaders",
    "compact",
    "compactData",
    "outline",
    "outlineData",
];

/// The attributes of a `pivotField` that zcel writes from its layout.
const FIELD_KEYS: &[&str] = &[
    "name",
    "axis",
    "dataField",
    "compact",
    "outline",
    "subtotalTop",
    "multipleItemSelectionAllowed",
    "showAll",
    "insertBlankRow",
    "insertPageBreak",
    "includeNewItemsInFilter",
    "defaultSubtotal",
    "sumSubtotal",
    "countASubtotal",
    "avgSubtotal",
    "maxSubtotal",
    "minSubtotal",
    "productSubtotal",
    "countSubtotal",
    "stdDevSubtotal",
    "stdDevPSubtotal",
    "varSubtotal",
    "varPSubtotal",
];

/// The attributes of a `pivotField` in the schema's order.
const FIELD_ATTR_ORDER: &[&str] = &[
    "name",
    "axis",
    "dataField",
    "subtotalCaption",
    "showDropDowns",
    "hiddenLevel",
    "uniqueMemberProperty",
    "compact",
    "allDrilled",
    "numFmtId",
    "outline",
    "subtotalTop",
    "dragToRow",
    "dragToCol",
    "multipleItemSelectionAllowed",
    "dragToPage",
    "dragToData",
    "dragOff",
    "showAll",
    "insertBlankRow",
    "serverField",
    "insertPageBreak",
    "autoShow",
    "topAutoShow",
    "hideNewItems",
    "measureFilter",
    "includeNewItemsInFilter",
    "itemPageCount",
    "sortType",
    "dataSourceSort",
    "nonAutoSortDefault",
    "rankBy",
    "defaultSubtotal",
    "sumSubtotal",
    "countASubtotal",
    "avgSubtotal",
    "maxSubtotal",
    "minSubtotal",
    "productSubtotal",
    "countSubtotal",
    "stdDevSubtotal",
    "stdDevPSubtotal",
    "varSubtotal",
    "varPSubtotal",
];

/// The attributes of an `item` in the schema's order.
const ITEM_ATTR_ORDER: &[&str] = &["n", "t", "h", "s", "sd", "f", "m", "c", "x", "d", "e"];

/// The attributes of a field's `item` that zcel writes.
const ITEM_KEYS: &[&str] = &["n", "h", "sd", "x", "t"];

/// `tag` with the attributes of `from` that are not among `keys` added
/// after its own.
fn with_other_attrs(mut tag: Tag, from: &Tag, keys: &[&str]) -> Tag {
    for (key, value) in &from.attrs {
        if !keys.contains(&local(key)) && tag.get(key).is_none() {
            tag.attrs.push((key.clone(), value.clone()));
        }
    }
    tag
}

/// Puts the attributes of a `pivotField` in the schema's order, as Excel
/// writes them.
pub(super) fn in_field_order(tag: &mut Tag) {
    let place = |key: &str| {
        FIELD_ATTR_ORDER
            .iter()
            .position(|k| *k == local(key))
            .unwrap_or(FIELD_ATTR_ORDER.len())
    };
    tag.attrs.sort_by_key(|(key, _)| place(key));
}

/// A `pivotField` written afresh (`ours`) with what the file's own
/// (`theirs`) says that zcel does not model: its other attributes (its
/// sorting, its number format), its items' other attributes (collapsed,
/// say), matched by the value they name, and its other children and
/// extensions.
fn field_kept(ours: &str, theirs: &str) -> Option<String> {
    let (tag, _) = split_element(ours)?;
    let (their_tag, _) = split_element(theirs)?;
    let mut tag = with_other_attrs(tag, &their_tag, FIELD_KEYS);
    in_field_order(&mut tag);
    let their_parts = children(theirs);
    let their_items: Vec<Tag> = their_parts
        .iter()
        .filter(|c| local(&c.name) == "items")
        .flat_map(|c| children(&c.xml))
        .filter_map(|c| Tag::parse(&c.xml))
        .collect();
    let mut parts: Vec<String> = Vec::new();
    for part in children(ours) {
        match local(&part.name) {
            "items" => {
                let (items_tag, _) = split_element(&part.xml)?;
                let items: Vec<String> = children(&part.xml)
                    .into_iter()
                    .map(|item| {
                        let t = Tag::parse(&item.xml)?;
                        let same = their_items
                            .iter()
                            .find(|i| i.get("x") == t.get("x") && i.get("t") == t.get("t"));
                        Some(match same {
                            Some(same) => {
                                let mut t = with_other_attrs(t, same, ITEM_KEYS);
                                t.attrs.sort_by_key(|(key, _)| {
                                    let at = ITEM_ATTR_ORDER.iter().position(|k| *k == local(key));
                                    at.unwrap_or(ITEM_ATTR_ORDER.len())
                                });
                                t.to_xml("")
                            }
                            None => item.xml,
                        })
                    })
                    .collect::<Option<_>>()?;
                parts.push(items_tag.to_xml(&items.concat()));
            }
            "extLst" => {
                let (list_tag, _) = split_element(&part.xml)?;
                let mut exts: Vec<String> =
                    children(&part.xml).into_iter().map(|c| c.xml).collect();
                let theirs = their_parts
                    .iter()
                    .filter(|c| local(&c.name) == "extLst")
                    .flat_map(|c| children(&c.xml))
                    .filter(|e| {
                        Tag::parse(&e.xml).and_then(|t| t.get("uri")).as_deref() != Some(FIELD_EXT)
                    });
                exts.extend(theirs.map(|e| e.xml));
                parts.push(list_tag.to_xml(&exts.concat()));
            }
            _ => parts.push(part.xml),
        }
    }
    // The file's other children, in the schema's place: `autoSortScope`
    // before the extensions, which come last.
    for part in &their_parts {
        match local(&part.name) {
            "items" => {}
            "extLst" => {
                if !parts.iter().any(|p| p.contains("<extLst")) {
                    let exts: Vec<String> = children(&part.xml)
                        .into_iter()
                        .filter(|e| {
                            Tag::parse(&e.xml).and_then(|t| t.get("uri")).as_deref()
                                != Some(FIELD_EXT)
                        })
                        .map(|e| e.xml)
                        .collect();
                    if !exts.is_empty() {
                        let (list_tag, _) = split_element(&part.xml)?;
                        parts.push(list_tag.to_xml(&exts.concat()));
                    }
                }
            }
            _ => {
                let at = parts
                    .iter()
                    .position(|p| p.starts_with("<extLst"))
                    .unwrap_or(parts.len());
                parts.insert(at, part.xml.clone());
            }
        }
    }
    if parts.is_empty() {
        Some(tag.to_xml(""))
    } else {
        Some(tag.to_xml(&parts.concat()))
    }
}

/// A table definition written afresh (`ours`) over the file's (`theirs`),
/// keeping what the file's says that zcel does not model: the root's
/// other attributes and namespaces, each field's own settings
/// ([`field_kept`]) and the table's extensions.
///
/// `places` says where each field is among the file's, where that is not
/// at its own place: a table given other data has other fields.
fn table_kept(ours: &str, theirs: &str, places: Option<&[Option<usize>]>) -> Option<String> {
    let mut doc = Doc::parse(ours)?;
    let their_doc = Doc::parse(theirs)?;
    let mut root = their_doc.root.clone();
    for key in TABLE_KEYS {
        root.remove(key);
    }
    for (key, value) in &doc.root.attrs {
        if key != "xmlns" {
            root.set(key, value.clone());
        }
    }
    doc.root = root;
    let their_fields: Vec<Child> = their_doc
        .child("pivotFields")
        .map(|c| children(&c.xml))
        .unwrap_or_default();
    for child in &mut doc.children {
        if local(&child.name) != "pivotFields" {
            continue;
        }
        let (tag, _) = split_element(&child.xml)?;
        let fields: Vec<String> = children(&child.xml)
            .into_iter()
            .enumerate()
            .map(|(i, field)| {
                match places
                    .map_or(Some(i), |p| p.get(i).copied().flatten())
                    .and_then(|i| their_fields.get(i))
                {
                    Some(theirs) => field_kept(&field.xml, &theirs.xml),
                    None => Some(field.xml),
                }
            })
            .collect::<Option<_>>()?;
        child.xml = tag.to_xml(&fields.concat());
    }
    if let Some(ext) = their_doc.child("extLst") {
        doc.children.push(ext.clone());
    }
    doc.prolog.clone_from(&their_doc.prolog);
    Some(doc.to_xml())
}

/// The `x` of a line for a field inside a collapsed item, where the values
/// are further in.
const FOLDED_X: usize = 1_048_832;

/// The order the schema gives a table definition's children.
pub(super) const TABLE_ORDER: &[&str] = &[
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
/// field it shows (`i`), so that it reads back as `lines`. `keys`, one for
/// each line, say which items each sums, level by level, as zcel laid
/// them out. Where there are none (a table as the file had it), each new
/// item is taken to be the next one its field shows under its parent:
/// right where every group has every item, and in any case a count and
/// shape that agree with the table's location until Excel refreshes it.
fn items_xml(
    name: &str,
    lines: &[PivotLine],
    keys: &[Vec<String>],
    pivot: &PivotTable,
    dims: &[PivotDim],
) -> String {
    let depth = dims.len().max(1);
    let values = dims.iter().position(|d| *d == PivotDim::Values);
    let keys = (keys.len() == lines.len()).then_some(keys);
    // Where the item `text` at `level` is among its field's items (a value
    // field by its index).
    let place = |level: usize, text: &str| -> Option<usize> {
        match dims.get(level)? {
            PivotDim::Values if text == PIVOT_ANY => Some(FOLDED_X),
            PivotDim::Values => text.parse().ok(),
            // A field inside a collapsed item, passed over.
            PivotDim::Field(_) if text == PIVOT_FOLDED || text == PIVOT_ANY => Some(FOLDED_X),
            PivotDim::Field(f) => pivot.fields.get(*f)?.items.iter().position(|i| i == text),
        }
    };
    // The places of the items line `n` sums, from the outermost to
    // `level`, if its key names them all.
    let keyed = |n: usize, level: usize| -> Option<Vec<usize>> {
        let key = keys?.get(n)?;
        (0..=level)
            .map(|l| place(l, key.get(l)?))
            .collect::<Option<Vec<usize>>>()
    };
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
    let same_items = |n: usize| keys.is_none_or(|keys| keys[n] == keys[n - 1]);
    // The totals in a row of the same kind and level: one for each value
    // field, where the values are a level below them.
    let mut run: Option<(PivotLine, usize)> = None;
    let mut out = String::new();
    for (n, line) in lines.iter().enumerate() {
        let nth = match run {
            Some((kind, before)) if kind == *line && (n == 0 || same_items(n)) => before + 1,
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
                let mut xs = String::new();
                if let Some(places) = keyed(n, level) {
                    // It starts at the first level whose item is not the
                    // one the line before has open.
                    let mut from = (0..=level)
                        .find(|l| *l >= shared || open[*l] != places[*l])
                        .unwrap_or(level);
                    while from < level && places[from] == FOLDED_X {
                        open[from] = FOLDED_X;
                        from += 1;
                    }
                    for l in from..=level {
                        open[l] = places[l];
                        xs.push_str(&x(open[l]));
                    }
                    out.push_str(&format!("<i{}", r(from)));
                } else {
                    // A level whose items have all been shown moves the
                    // one above it on (where no subtotal line said so).
                    let mut from = shared.min(level);
                    while from > 0 && next[from] >= count(from) {
                        from -= 1;
                    }
                    for l in from..=level {
                        open[l] = item(l, next[l]);
                        next[l] += 1;
                        next[l + 1..].iter_mut().for_each(|n| *n = 0);
                        xs.push_str(&x(open[l]));
                    }
                    out.push_str(&format!("<i{}", r(from)));
                }
                let d = if values.is_some_and(|v| v <= level) {
                    value_of(&open, level, false)
                } else {
                    0
                };
                out.push_str(&format!("{}>{xs}</i>", data(d)));
                shared = level + 1;
            }
            PivotLine::Subtotal { level, .. } | PivotLine::Blank { level } => {
                let kind = match line {
                    PivotLine::Blank { .. } => "blank",
                    PivotLine::Subtotal {
                        function: Some(f), ..
                    } => f.subtotal_name(),
                    _ => "default",
                };
                let level = usize::from(level).min(depth - 1);
                if let Some(places) = keyed(n, level) {
                    open[..=level].copy_from_slice(&places);
                }
                // The totals of the innermost items over all those around
                // them, which the first names as levels passed over.
                let over_all =
                    |n: usize| keys.is_some_and(|keys| keys[n].iter().any(|i| i == PIVOT_ANY));
                if over_all(n) {
                    let from = if n > 0 && over_all(n - 1) { level } else { 0 };
                    let xs: String = open[from..=level].iter().map(|v| x(*v)).collect();
                    let d = if values.is_some() { nth } else { 0 };
                    out.push_str(&format!(r#"<i t="{kind}"{}{}>{xs}</i>"#, r(from), data(d)));
                    shared = level;
                    continue;
                }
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
        pivot.col_grand_totals,
        true,
    );
    set_flag(
        &mut doc.root,
        "colGrandTotals",
        pivot.row_grand_totals,
        true,
    );
    set_flag(&mut doc.root, "useAutoFormatting", pivot.autofit, false);
    set_flag(&mut doc.root, "showDrill", pivot.show_buttons, true);
    set_flag(&mut doc.root, "showHeaders", pivot.show_headers, true);
    for child in &mut doc.children {
        match local(&child.name) {
            "location" => {
                let (mut tag, inner) = split_element(&child.xml)?;
                tag.set("ref", pivot.range.to_string());
                for (key, value) in [
                    ("firstHeaderRow", first_header_row(pivot)),
                    ("firstDataRow", pivot.header_rows),
                    ("firstDataCol", pivot.label_cols),
                ] {
                    if tag.get(key).and_then(|v| v.parse::<u32>().ok()) != Some(value) {
                        tag.set(key, value.to_string());
                    }
                }
                if !pivot.filters.is_empty() {
                    let (rows, cols) = page_counts(pivot);
                    tag.set("rowPageCount", rows.to_string());
                    tag.set("colPageCount", cols.to_string());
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
                        // Items a refresh met that the file's field lacks
                        // are added, in the field's order, so that its
                        // lines can name them.
                        if on_an_axis(pivot, i) {
                            let list = cache_list(pivot, i, false);
                            for item in &field.items {
                                if let Some(x) = list.iter().position(|v| v == item) {
                                    xml = with_item(&xml, x)?.0;
                                }
                            }
                        }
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
                        with_collapsed(&xml, field, &cache_list(pivot, i, false))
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
    for (name, lines, keys, dims) in [
        ("rowItems", &pivot.lines, &pivot.line_keys, pivot.row_dims()),
        (
            "colItems",
            &pivot.columns,
            &pivot.column_keys,
            pivot.col_dims(),
        ),
    ] {
        let written = doc.children.iter().find(|c| local(&c.name) == name);
        let kinds = written.and_then(|c| parsed(&c.xml));
        let kinds = line_kinds(kinds.as_ref().and_then(|n| n.child(name)));
        if lines.is_empty() {
            continue;
        }
        // Lines of other kinds, or (where zcel knows which items they
        // are) of other items.
        let ours = items_xml(name, lines, keys, pivot, &dims);
        let keyed = keys.len() == lines.len();
        if kinds != *lines || (keyed && written.is_none_or(|w| w.xml != ours)) {
            replace.insert(name, vec![ours]);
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

/// A definition with its fields sorted and filtered as the table has
/// them; `fresh` for a table with no part of its own yet.
fn sorted_table(book: &Book, xml: &str, pivot: &PivotTable, fresh: bool) -> String {
    let lists = |field: usize| match pivot.fields.get(field) {
        Some(_) => cache_list(pivot, field, fresh),
        None => Vec::new(),
    };
    let today = book.today_for_pivots(pivot);
    let timelines: Vec<(usize, String)> = book
        .timelines()
        .filter(|(_, _, t)| pivot.timelines.contains(&t.cache))
        .filter_map(|(_, _, t)| {
            let cache = book.timeline_cache(&t.cache)?;
            let mut fields = pivot.fields.iter();
            let at = fields.position(|f| f.name.eq_ignore_ascii_case(&cache.field))?;
            Some((at, t.name.clone()))
        })
        .collect();
    let xml = pivot_filters::with_sorting(xml, pivot, &lists, today, &timelines)
        .unwrap_or_else(|| xml.to_owned());
    pivot_options::with_options(&xml, pivot).unwrap_or(xml)
}

/// A definition written afresh (`ours`) with the formats the table keeps
/// from the file's own (`theirs`), their areas naming items by where the
/// written fields list them, and its conditional formats the priorities
/// their rules are written with (`written`). `None` when it has none.
fn with_format_lists(
    ours: &str,
    theirs: &str,
    pivot: &PivotTable,
    written: &HashMap<u32, u32>,
    fresh: bool,
) -> Option<String> {
    if pivot.formats.is_empty() {
        return None;
    }
    let their_doc = Doc::parse(theirs)?;
    let items = |f: usize| -> Vec<String> {
        if !on_an_axis(pivot, f) {
            return Vec::new();
        }
        let list = cache_list(pivot, f, fresh);
        let order = field_items(pivot, f, &list);
        if order.iter().all(|i| list.contains(i)) {
            order
        } else {
            Vec::new()
        }
    };
    let lists = pivot_formats::lists(pivot, &their_doc, &items, written);
    if lists.is_empty() {
        return None;
    }
    let mut doc = Doc::parse(ours)?;
    // What its next chart is to be known as.
    if let Some(next) = pivot_formats::next_chart(pivot) {
        let had = doc.root.get("chartFormat").and_then(|n| n.parse().ok());
        let next = next.max(had.unwrap_or(0));
        doc.root.set("chartFormat", next.to_string());
    }
    let replace: std::collections::BTreeMap<&str, Vec<String>> = lists
        .into_iter()
        .map(|(name, xml)| (name, vec![xml]))
        .collect();
    let body = merge_children(&doc.children, &replace, TABLE_ORDER);
    Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat())))
}

/// The number formats a stylesheet defines (`numFmts`), and those a save
/// adds for value fields whose format the written stylesheet lacks.
#[derive(Debug, Default)]
struct NumFmts {
    codes: HashMap<u32, String>,
    added: Vec<(u32, String)>,
}

impl NumFmts {
    fn parse(styles: &str) -> Self {
        let codes = Node::parse(styles)
            .as_ref()
            .and_then(|root| root.at(&["styleSheet", "numFmts"]))
            .into_iter()
            .flat_map(|list| list.all("numFmt"))
            .filter_map(|f| {
                Some((
                    f.attr("numFmtId")?.parse().ok()?,
                    f.attr("formatCode")?.to_owned(),
                ))
            })
            .collect();
        Self {
            codes,
            added: Vec::new(),
        }
    }

    /// The id the stylesheet gives `format`: a built-in one as it is, one
    /// the file defined by its code, added when it is not there.
    fn id_of(&mut self, format: &PivotNumFmt) -> u32 {
        let Some(code) = format.code.as_ref().filter(|_| format.id >= 164) else {
            return format.id;
        };
        let found = self
            .codes
            .iter()
            .filter(|(_, c)| *c == code)
            .map(|(id, _)| *id)
            .min();
        if let Some(id) = found {
            return id;
        }
        let id = super::free_format(self.codes.keys().copied());
        self.codes.insert(id, code.clone());
        self.added.push((id, code.clone()));
        id
    }

    /// `styles` with the formats added here put in its `numFmts`.
    fn write_into(&self, styles: &str) -> Option<String> {
        let mut doc = Doc::parse(styles)?;
        let added: String = self
            .added
            .iter()
            .map(|(id, code)| {
                format!(
                    r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
                    super::escape(code)
                )
            })
            .collect();
        let list = match doc.child("numFmts") {
            Some(list) => {
                let (mut tag, inner) = split_element(&list.xml)?;
                let count = children(&list.xml).len() + self.added.len();
                tag.set("count", count.to_string());
                tag.to_xml(&format!("{inner}{added}"))
            }
            None => format!(r#"<numFmts count="{}">{added}</numFmts>"#, self.added.len()),
        };
        let mut replace = std::collections::BTreeMap::new();
        replace.insert("numFmts", vec![list]);
        doc.children = merge_children(&doc.children, &replace, STYLES_ORDER)
            .into_iter()
            .map(|xml| Child {
                name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
                xml,
            })
            .collect();
        Some(doc.to_xml())
    }
}

/// `pivot` with each value field's number format given the id the saved
/// stylesheet has for it.
fn with_format_ids(pivot: &PivotTable, formats: &mut NumFmts) -> PivotTable {
    let mut out = pivot.clone();
    for data in &mut out.data {
        if let Some(format) = &mut data.num_fmt {
            format.id = formats.id_of(format);
        }
    }
    out
}

/// A table definition with each `dataField`'s `numFmtId` as `pivot`'s
/// value fields have it, in order; `None` when they already are.
fn with_data_formats(xml: &str, pivot: &PivotTable) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let mut changed = false;
    for child in &mut doc.children {
        if local(&child.name) != "dataFields" {
            continue;
        }
        let (tag, _) = split_element(&child.xml)?;
        let fields: Vec<String> = children(&child.xml)
            .into_iter()
            .enumerate()
            .map(|(i, f)| {
                let Some(data) = pivot.data.get(i) else {
                    return Some(f.xml);
                };
                let (mut t, inner) = split_element(&f.xml)?;
                let want = data.num_fmt.as_ref().map(|n| n.id.to_string());
                if t.get("numFmtId") != want {
                    changed = true;
                    match want {
                        Some(id) => t.set("numFmtId", id),
                        None => t.remove("numFmtId"),
                    }
                }
                Some(t.to_xml(inner))
            })
            .collect::<Option<_>>()?;
        child.xml = tag.to_xml(&fields.concat());
    }
    changed.then(|| doc.to_xml())
}

/// A table's style and its options, as Excel writes them: with no name
/// for None. Nothing for a table that says nothing of either.
fn style_xml(style: &PivotStyleInfo) -> String {
    if *style == PivotStyleInfo::default() {
        return String::new();
    }
    let name = style
        .name
        .as_deref()
        .map_or_else(String::new, |name| format!(r#" name="{}""#, escape(name)));
    let b = |v: bool| u8::from(v);
    format!(
        r#"<pivotTableStyleInfo{name} showRowHeaders="{}" showColHeaders="{}" showRowStripes="{}" showColStripes="{}" showLastColumn="{}"/>"#,
        b(style.row_headers),
        b(style.col_headers),
        b(style.row_stripes),
        b(style.col_stripes),
        b(style.last_column)
    )
}

/// A table definition with `pivot`'s style in place of its own.
fn restyled_table(xml: &str, pivot: &PivotTable) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let place = |name: &str| TABLE_ORDER.iter().position(|n| *n == local(name));
    let at = place("pivotTableStyleInfo");
    doc.children.retain(|c| place(&c.name) != at);
    let style = style_xml(&pivot.style);
    let before = doc
        .children
        .iter()
        .position(|c| place(&c.name) > at)
        .unwrap_or(doc.children.len());
    doc.children
        .splice(before..before, children(&format!("<s>{style}</s>")));
    Some(doc.to_xml())
}

/// A table definition whose cells are elsewhere, as they were: its
/// location alone is another.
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

/// The extension of a cache definition that numbers it for the slicers
/// and timelines of its tables, if it has one.
pub(super) fn slicers_id(cache: &Doc) -> Option<String> {
    let list = cache.child("extLst")?;
    let exts = children(&list.xml).into_iter().map(|c| c.xml);
    exts.into_iter().find(|x| x.contains("pivotCacheId"))
}

/// A slicer's or timeline's cache with the tables it filters named as they
/// are now: `renamed` gives each table's sheet id and name in the file and
/// as saved. `None` when nothing changes.
fn slicer_tables(xml: &str, renamed: &[[(u32, String); 2]]) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    let mut changed = false;
    for child in &mut doc.children {
        if local(&child.name) != "pivotTables" {
            continue;
        }
        let (tag, _) = split_element(&child.xml)?;
        let mut tables = String::new();
        for table in children(&child.xml) {
            let (mut t, inner) = split_element(&table.xml)?;
            let is = |was: &(u32, String)| {
                t.get("tabId").and_then(|v| v.parse().ok()) == Some(was.0)
                    && t.get("name").as_deref() == Some(was.1.as_str())
            };
            if let Some([_, (tab, name)]) = renamed.iter().find(|[was, _]| is(was)) {
                t.set("tabId", tab.to_string());
                t.set("name", name.clone());
                changed = true;
            }
            tables.push_str(&t.to_xml(inner));
        }
        child.xml = tag.to_xml(&tables);
    }
    changed.then(|| doc.to_xml())
}

/// Where each field of `pivot` is among those the cache definition
/// `cache` lists, by name.
fn field_places(pivot: &PivotTable, cache: &str) -> Vec<Option<usize>> {
    let names: Vec<String> = parsed(cache)
        .as_ref()
        .and_then(|root| root.at(&["pivotCacheDefinition", "cacheFields"]))
        .into_iter()
        .flat_map(|f| f.all("cacheField"))
        .map(|f| f.attr("name").unwrap_or_default().to_owned())
        .collect();
    let place = |f: &PivotField| names.iter().position(|n| n.eq_ignore_ascii_case(&f.name));
    pivot.fields.iter().map(place).collect()
}

/// The values of each field of pivot table `index` that others group as
/// dates, from the data, each once.
fn grouped_dates(book: &Book, index: usize, pivot: &PivotTable) -> HashMap<usize, Vec<f64>> {
    let mut dates: HashMap<usize, Vec<f64>> = HashMap::new();
    for f in &pivot.fields {
        if let Some(FieldGroup {
            base,
            by: GroupBy::Dates { .. },
        }) = &f.group
        {
            let mut list: Vec<f64> = Vec::new();
            for value in book.pivot_field_values(index, *base) {
                if let zcel_core::CellValue::Number(n) = value
                    && !list.contains(&n)
                {
                    list.push(n);
                }
            }
            dates.insert(*base, list);
        }
    }
    dates
}

/// What [`listed_in_records`] makes of a cache: its definition, its
/// records, and the values it now lists for each field it listed.
type Listed = (String, String, Vec<(usize, Vec<String>)>);

/// A cache definition and its records with the values of `fields` listed
/// among the fields' shared items and each record naming its value by
/// where it is among them, as Excel does when it first puts a column of
/// numbers on an axis: in the order the records first have them. `None`
/// if the records cannot be read so.
fn listed_in_records(cache: &str, records: &str, fields: &[usize]) -> Option<Listed> {
    // For each field, its values as written and as zcel names them.
    let mut lists: Vec<(usize, Vec<String>, Vec<String>)> = fields
        .iter()
        .map(|f| (*f, Vec::new(), Vec::new()))
        .collect();
    let mut doc = Doc::parse(records)?;
    for record in &mut doc.children {
        if local(&record.name) != "r" {
            continue;
        }
        let (tag, _) = split_element(&record.xml)?;
        let mut values: Vec<String> = children(&record.xml).into_iter().map(|c| c.xml).collect();
        for (field, xmls, texts) in &mut lists {
            let value = values.get_mut(*field)?;
            let read = parsed(value)?;
            let node = read.children.first()?;
            // A value already listed is not one of these fields'.
            if node.name == "x" {
                return None;
            }
            let at = match xmls.iter().position(|v| v == value) {
                Some(at) => at,
                None => {
                    xmls.push(value.clone());
                    texts.push(cache_value_text(node));
                    xmls.len() - 1
                }
            };
            *value = format!(r#"<x v="{at}"/>"#);
        }
        record.xml = tag.to_xml(&values.concat());
    }
    let records = doc.to_xml();
    let mut doc = Doc::parse(cache)?;
    for child in &mut doc.children {
        if local(&child.name) != "cacheFields" {
            continue;
        }
        let (tag, _) = split_element(&child.xml)?;
        let cache_fields: Vec<String> = children(&child.xml)
            .into_iter()
            .enumerate()
            .map(|(i, field)| {
                let Some((_, xmls, _)) = lists.iter().find(|(f, _, _)| *f == i) else {
                    return Some(field.xml);
                };
                let (field_tag, _) = split_element(&field.xml)?;
                let parts: Vec<String> = children(&field.xml)
                    .into_iter()
                    .map(|c| {
                        if local(&c.name) != "sharedItems" {
                            return Some(c.xml);
                        }
                        let (mut items_tag, _) = split_element(&c.xml)?;
                        items_tag.set("count", xmls.len().to_string());
                        Some(items_tag.to_xml(&xmls.concat()))
                    })
                    .collect::<Option<_>>()?;
                Some(field_tag.to_xml(&parts.concat()))
            })
            .collect::<Option<_>>()?;
        child.xml = tag.to_xml(&cache_fields.concat());
    }
    let lists = lists.into_iter().map(|(f, _, texts)| (f, texts)).collect();
    Some((doc.to_xml(), records, lists))
}

/// The fields of `pivot` on an axis whose values the cache at
/// `cache_part` (`cache` as the save has it) does not list but its records
/// hold, listed by [`listed_in_records`], with the records' part; `None`
/// when there are none or the records cannot be read so.
fn records_listed(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    replaced: &HashMap<String, Vec<u8>>,
    cache_part: &str,
    cache: &str,
    pivot: &PivotTable,
) -> Option<(String, Listed)> {
    if pivot.unsupported.is_some() {
        return None;
    }
    let fields: Vec<usize> = (0..pivot.fields.len())
        .filter(|i| on_an_axis(pivot, *i) && pivot.fields[*i].cache_items.is_empty())
        .collect();
    if fields.is_empty() {
        return None;
    }
    let rels = Rels::parse(&text(zip, &rels_part(cache_part))?)?;
    let records_part = rels
        .all()
        .into_iter()
        .find(|r| r.kind.ends_with("/pivotCacheRecords"))?
        .part(dir_of(cache_part));
    let records = match replaced.get(&records_part) {
        Some(bytes) => String::from_utf8(bytes.clone()).ok()?,
        None => text(zip, &records_part)?,
    };
    let listed = listed_in_records(cache, &records, &fields)?;
    Some((records_part, listed))
}

/// Which table's cache each table made in zcel is written with: its own,
/// or that of an earlier one when a slicer or a timeline filters both, for which Excel
/// has them read one cache. Tables that share one are given the same
/// values listed for each field.
fn share_new_caches(pivots: &mut [PivotTable]) -> Vec<usize> {
    let mut cache_of: Vec<usize> = (0..pivots.len()).collect();
    for index in 1..pivots.len() {
        let table = &pivots[index];
        if table.part.is_some() || table.cache_part.is_some() {
            continue;
        }
        // Every one it shares with, and those they share with: a third
        // table's slicers can bring two together.
        let with: Vec<usize> = (0..index)
            .filter(|i| {
                pivots[*i].can_share_cache(table)
                    && (pivots[*i].slicers.iter().any(|s| table.slicers.contains(s))
                        || pivots[*i]
                            .timelines
                            .iter()
                            .any(|t| table.timelines.contains(t)))
            })
            .map(|i| cache_of[i])
            .collect();
        if let Some(&first) = with.iter().min() {
            cache_of[index] = first;
            for of in &mut cache_of[..index] {
                if with.contains(of) {
                    *of = first;
                }
            }
        }
    }
    for first in 0..pivots.len() {
        let of = |i: &usize| cache_of[*i] == first;
        let tables: Vec<usize> = (0..pivots.len()).filter(of).collect();
        if tables.len() < 2 {
            continue;
        }
        for field in 0..pivots[first].fields.len() {
            let mut list: Vec<String> = Vec::new();
            let mut met: HashSet<String> = HashSet::new();
            for &table in &tables {
                for value in cache_list(&pivots[table], field, true) {
                    if met.insert(value.clone()) {
                        list.push(value);
                    }
                }
            }
            for &table in &tables {
                pivots[table].fields[field].cache_items.clone_from(&list);
            }
        }
    }
    cache_of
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
    // Each value field's number format by the id the saved stylesheet
    // has for it, which need not be the one the file had.
    let styles = text(&mut zip, STYLES);
    let mut formats = styles.as_deref().map(NumFmts::parse).unwrap_or_default();
    let mut pivots: Vec<PivotTable> = book
        .pivot_tables()
        .iter()
        .map(|p| {
            let mut pivot = with_format_ids(p, &mut formats);
            let timed = p.timed_fields(book.timeline_caches()).into_iter();
            for field in p
                .sliced_fields(book.slicer_caches())
                .into_iter()
                .chain(timed)
            {
                pivot.fields[field].sliced = true;
            }
            with_whole_groups(pivot)
        })
        .collect();
    let cache_of = share_new_caches(&mut pivots);
    // Those zcel cannot read stay: they are not the book's to take out.
    let unread: HashSet<String> = in_file
        .iter()
        .filter(|part| !pivots.iter().any(|p| p.part.as_deref() == Some(part)))
        .filter(|part| {
            let cache = pivot_cache_of(&mut zip, part);
            let cache = cache.and_then(|c| text(&mut zip, &c));
            let formats = HashMap::new();
            let read = |xml: String| {
                read_table_in(&xml, cache.as_deref(), book.first_sheet(), &formats, &[])
            };
            text(&mut zip, part).and_then(read).is_none()
        })
        .cloned()
        .collect();
    // The caches written for tables made in zcel, by the first table of each.
    let mut new_caches: HashMap<usize, (u32, String)> = HashMap::new();
    let formats_moved = |p: &PivotTable| {
        book.pivot_tables()
            .iter()
            .find(|b| b.part == p.part && b.sheet == p.sheet && b.name == p.name)
            .is_some_and(|b| b.data != p.data)
    };
    let kept = pivots.iter().filter_map(|p| p.part.as_deref());
    let kept: HashSet<&str> = kept.chain(unread.iter().map(String::as_str)).collect();
    let mut workbook =
        Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut workbook_rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let sheets = book.sheet_ids();
    let entries = sheet_entries(&workbook, &workbook_rels);
    // The priority each pivot table's rule on a sheet is written with,
    // and the sheets marking those rules as the tables' (`pivot="1"`),
    // without which Excel refuses a table's conditional formats.
    let mut priorities: HashMap<SheetId, HashMap<u32, u32>> = HashMap::new();
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for (entry, &sheet) in entries.iter().zip(&sheets) {
        let (by_id, empty) = pivot_formats::written_priorities(book, sheet);
        let written: Vec<u32> = by_id.values().copied().collect();
        priorities.insert(sheet, by_id);
        if written.is_empty() {
            continue;
        }
        if let Some(xml) = text(&mut zip, &entry.part)
            && let Some(new) = pivot_formats::sheet_with_pivot_rules(&xml, &written, &empty)
        {
            replaced.insert(entry.part.clone(), new.into_bytes());
        }
    }
    let rules_moved = |p: &PivotTable| {
        p.formats.iter().any(|f| match f.kind {
            PivotFormatKind::Conditional(id) => {
                priorities.get(&p.sheet).and_then(|w| w.get(&id)) != Some(&id)
            }
            _ => false,
        })
    };
    let untouched = pivots.iter().all(|p| {
        !p.refreshed
            && !p.moved
            && !p.restyled
            && !formats_moved(p)
            && !rules_moved(p)
            && p.part
                .as_deref()
                .is_some_and(|part| in_file.iter().any(|n| n == part))
    });
    if untouched && replaced.is_empty() && in_file.iter().all(|n| kept.contains(n.as_str())) {
        return Ok(package);
    }
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut taken: HashSet<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .collect();
    let mut removed: HashSet<String> = HashSet::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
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
            .find(|name| !super::is_taken(taken, name))
            .expect("some number is free");
        taken.insert(name.clone());
        name
    };

    // Slicers and timelines name the tables they filter by their sheet
    // and name.
    let mut renamed: Vec<[(u32, String); 2]> = Vec::new();
    for entry in &entries {
        let rels = text(&mut zip, &rels_part(&entry.part)).and_then(|x| Rels::parse(&x));
        for rel in rels.iter().flat_map(Rels::all) {
            if !rel.kind.ends_with("/pivotTable") {
                continue;
            }
            let part = rel.part(dir_of(&entry.part));
            let Some(pivot) = pivots.iter().find(|p| p.part.as_deref() == Some(&*part)) else {
                continue;
            };
            let on = sheets.iter().position(|s| *s == pivot.sheet);
            let name = text(&mut zip, &part)
                .and_then(|x| Doc::parse(&x))
                .and_then(|d| d.root.get("name"));
            if let (Some(now), Some(name)) = (on.and_then(|i| entries.get(i)), name) {
                let (was, now) = ((entry.sheet_id, name), (now.sheet_id, pivot.name.clone()));
                if was != now {
                    renamed.push([was, now]);
                }
            }
        }
    }
    if !renamed.is_empty() {
        let names: Vec<String> = taken
            .iter()
            .filter(|n| {
                (n.starts_with("xl/slicerCaches/") || n.starts_with("xl/timelineCaches/"))
                    && n.ends_with(".xml")
            })
            .cloned()
            .collect();
        for name in names {
            if let Some(new) = text(&mut zip, &name).and_then(|x| slicer_tables(&x, &renamed)) {
                replaced.insert(name, new.into_bytes());
            }
        }
    }
    // The part of a table no longer on any sheet goes; one moved to
    // another sheet is listed there instead.
    // The caches tables given other data read before.
    let mut left: HashSet<String> = HashSet::new();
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
                || unread.contains(&part)
            {
                continue;
            }
            sheet_rels.remove(|r| r.id == rel.id);
            changed = true;
            if kept.contains(part.as_str()) {
                continue;
            }
            types.remove_part(&part);
            removed.insert(rels_part(&part));
            removed.insert(part);
        }
        let written = &priorities[&sheet];
        for (index, pivot) in pivots.iter().enumerate().filter(|(_, p)| p.sheet == sheet) {
            let existing = pivot
                .part
                .as_ref()
                .filter(|part| in_file.contains(part) && !removed.contains(*part));
            if let Some(part) = existing {
                let listed = sheet_rels.all().iter().any(|r| {
                    r.kind.ends_with("/pivotTable") && r.part(dir_of(&entry.part)) == *part
                });
                if !listed {
                    let rid = sheet_rels.fresh_id();
                    let file = part.rsplit('/').next().unwrap_or(part);
                    sheet_rels.add(&rid, TABLE_REL, &format!("../pivotTables/{file}"));
                    changed = true;
                }
            }
            match existing {
                Some(part) if !pivot.refreshed => {
                    // Untouched but for the ids of its formats and the
                    // priorities of its rules.
                    let old = required(&mut zip, part)?;
                    let mut new = None;
                    if pivot.moved {
                        new = moved_table(&old, pivot);
                    }
                    if pivot.restyled {
                        let xml = new.as_deref().unwrap_or(&old);
                        new = restyled_table(xml, pivot).or(new);
                    }
                    if formats_moved(pivot) {
                        let xml = new.as_deref().unwrap_or(&old);
                        new = with_data_formats(xml, pivot).or(new);
                    }
                    if rules_moved(pivot)
                        && let Some(xml) =
                            pivot_formats::with_priorities(new.as_deref().unwrap_or(&old), written)
                    {
                        new = Some(xml);
                    }
                    if let Some(new) = new {
                        replaced.insert(part.clone(), new.into_bytes());
                    }
                }
                Some(part) if pivot.cache_part.is_none() => {
                    // A table given other data: a cache of its own, and
                    // its definition over the file's.
                    let old = required(&mut zip, part)?;
                    let table_rels = rels_part(part);
                    let old_part = text(&mut zip, &table_rels)
                        .and_then(|x| Rels::parse(&x))
                        .and_then(|r| {
                            let all = r.all();
                            let rel = all
                                .iter()
                                .find(|r| r.kind.ends_with("/pivotCacheDefinition"));
                            rel.map(|r| r.part(dir_of(part)))
                        });
                    let old_cache = old_part
                        .as_deref()
                        .and_then(|p| text(&mut zip, p))
                        .unwrap_or_default();
                    // What slicers know the cache by goes with the last
                    // table to read it.
                    let shared = pivots.iter().any(|p| p.cache_part == old_part);
                    let places = field_places(pivot, &old_cache);
                    let cache_part = fresh(&mut taken, "xl/pivotCache/pivotCacheDefinition");
                    let cache_id = zcel_core::free_number(caches.iter().map(|c| c.0));
                    let rid = workbook_rels.fresh_id();
                    let file = cache_part.rsplit('/').next().unwrap_or(&cache_part);
                    workbook_rels.add(&rid, CACHE_REL, &format!("pivotCache/{file}"));
                    let mut rels = Rels::empty();
                    rels.add("rId1", CACHE_REL, &format!("../pivotCache/{file}"));
                    replaced.insert(table_rels, rels.to_xml().into_bytes());
                    types.add_override(&cache_part, CACHE_TYPE);
                    let dates = grouped_dates(book, index, pivot);
                    let mut xml = cache_xml(pivot, &dates);
                    if !shared
                        && let Some(ext) = Doc::parse(&old_cache).and_then(|d| slicers_id(&d))
                    {
                        xml = with_ext(&xml, &ext);
                    }
                    added.push((cache_part.clone(), xml.into_bytes()));
                    caches.push((cache_id, rid, cache_part));
                    let ours = table_xml(pivot, cache_id, true);
                    let ours = table_kept(&ours, &old, Some(&places)).unwrap_or(ours);
                    let new = with_format_lists(&ours, &old, pivot, written, true).unwrap_or(ours);
                    let new = sorted_table(book, &new, pivot, true);
                    replaced.insert(part.clone(), new.into_bytes());
                    left.extend(old_part);
                }
                Some(part) => {
                    let old = required(&mut zip, part)?;
                    let cache_id = Tag::parse(&old)
                        .and_then(|_| Doc::parse(&old))
                        .and_then(|d| d.root.get("cacheId")?.parse::<u32>().ok())
                        .unwrap_or(0);
                    let mut pivot = pivot.clone();
                    // The cache as this save has it so far (another table
                    // may read it too).
                    let cache = pivot.cache_part.clone().and_then(|cache_part| {
                        let xml = match replaced.get(&cache_part) {
                            Some(bytes) => String::from_utf8(bytes.clone()).ok(),
                            None => text(&mut zip, &cache_part),
                        }?;
                        Some((cache_part, xml))
                    });
                    let cache = cache.map(|(cache_part, mut xml)| {
                        // A column of numbers put on an axis has its
                        // values listed, as Excel does, so the table can
                        // name its items.
                        if let Some((records_part, (listed, records, lists))) =
                            records_listed(&mut zip, &replaced, &cache_part, &xml, &pivot)
                        {
                            xml = listed;
                            replaced.insert(records_part, records.into_bytes());
                            for (field, list) in lists {
                                pivot.fields[field].cache_items = list;
                            }
                        }
                        (cache_part, xml)
                    });
                    let new = if pivot.rearranged {
                        let ours = table_xml(&pivot, cache_id, false);
                        let ours = table_kept(&ours, &old, None).unwrap_or(ours);
                        Some(with_format_lists(&ours, &old, &pivot, written, false).unwrap_or(ours))
                    } else {
                        let old = if pivot.restyled {
                            restyled_table(&old, &pivot).unwrap_or(old)
                        } else {
                            old
                        };
                        patched_table(&old, &pivot)
                            .map(|new| with_data_formats(&new, &pivot).unwrap_or(new))
                            .map(|new| pivot_formats::with_priorities(&new, written).unwrap_or(new))
                    };
                    if let Some(new) = new {
                        let new = sorted_table(book, &new, &pivot, false);
                        replaced.insert(part.clone(), new.into_bytes());
                    }
                    if let Some((cache_part, xml)) = cache
                        && let Some(mut new) = refreshed_cache(&xml, &pivot)
                    {
                        if pivot_options::leaves_records_out(&new) {
                            // The records it had go.
                            let rels_name = rels_part(&cache_part);
                            let rels = text(&mut zip, &rels_name).and_then(|x| Rels::parse(&x));
                            for rel in rels.iter().flat_map(Rels::all) {
                                let part = rel.part(dir_of(&cache_part));
                                types.remove_part(&part);
                                removed.insert(part);
                                removed.insert(rels_name.clone());
                            }
                            new = pivot_options::without_records(&new).unwrap_or(new);
                        }
                        replaced.insert(cache_part, new.into_bytes());
                    }
                }
                None => {
                    // A table made in zcel: a cache and a definition of
                    // its own, bound to the workbook and the sheet.
                    let part = fresh(&mut taken, "xl/pivotTables/pivotTable");
                    types.add_override(&part, TABLE_TYPE);
                    let (cache_id, cache_part) = match new_caches.get(&cache_of[index]) {
                        Some(cache) => cache.clone(),
                        None => {
                            let cache_part =
                                fresh(&mut taken, "xl/pivotCache/pivotCacheDefinition");
                            let cache_id = zcel_core::free_number(caches.iter().map(|c| c.0));
                            let rid = workbook_rels.fresh_id();
                            workbook_rels.add(
                                &rid,
                                CACHE_REL,
                                cache_part.strip_prefix("xl/").unwrap_or(&cache_part),
                            );
                            caches.push((cache_id, rid, cache_part.clone()));
                            types.add_override(&cache_part, CACHE_TYPE);
                            let dates = grouped_dates(book, index, pivot);
                            let xml = cache_xml(pivot, &dates);
                            added.push((cache_part.clone(), xml.into_bytes()));
                            let cache = (cache_id, cache_part);
                            new_caches.insert(cache_of[index], cache.clone());
                            cache
                        }
                    };
                    let table = table_xml(pivot, cache_id, true);
                    let none = r#"<pivotTableDefinition/>"#;
                    let table =
                        with_format_lists(&table, none, pivot, written, true).unwrap_or(table);
                    let table = sorted_table(book, &table, pivot, true);
                    added.push((part.clone(), table.into_bytes()));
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
    let parts: Vec<&str> = caches_before.iter().map(|c| c.2.as_str()).collect();
    let sliced = super::slicers::wanted_pivot_caches(&mut zip, book, &parts);
    caches.retain(|(id, rid, part)| {
        let was_in_file = caches_before.iter().any(|c| c.0 == *id);
        if !was_in_file || sliced.contains(part) || still_read.contains(part) || in_file.is_empty()
        {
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
        if !read_by_removed && !left.contains(part) {
            return true;
        }
        let other_reader = in_file.iter().any(|table| {
            !removed.contains(table)
                && !replaced.contains_key(&rels_part(table))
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
    if !formats.added.is_empty()
        && let Some(new) = styles.as_deref().and_then(|xml| formats.write_into(xml))
    {
        replaced.insert(STYLES.to_owned(), new.into_bytes());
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

    const TABLE: &str = r#"<pivotTableDefinition xmlns="m" name="Sales" cacheId="13" dataCaption="Values" rowGrandTotals="0"><location ref="A3:D17" firstHeaderRow="1" firstDataRow="2" firstDataCol="1" rowPageCount="1" colPageCount="1"/><pivotFields count="5"><pivotField axis="axisRow" showAll="0"><items count="4"><item x="2"/><item x="0"/><item h="1" x="1"/><item t="default"/></items></pivotField><pivotField axis="axisPage" showAll="0"><items count="4"><item x="0"/><item x="1"/><item x="2"/><item t="default"/></items></pivotField><pivotField axis="axisCol" showAll="0" defaultSubtotal="0"><items count="2"><item x="0"/><item x="1"/></items></pivotField><pivotField dataField="1" showAll="0"/><pivotField showAll="0"/></pivotFields><rowFields count="1"><field x="0"/></rowFields><colFields count="1"><field x="2"/></colFields><pageFields count="1"><pageField fld="1" item="1" hier="-1"/></pageFields><dataFields count="2"><dataField name="Sum of Amount" fld="3" baseField="0" baseItem="0"/><dataField name="Largest &amp; best" fld="4" subtotal="max"/></dataFields><pivotTableStyleInfo name="PivotStyleMedium9" showRowHeaders="1" showColHeaders="1" showRowStripes="1" showColStripes="0" showLastColumn="1"/></pivotTableDefinition>"#;

    const CACHE: &str = r#"<pivotCacheDefinition xmlns="m" xmlns:r="r" r:id="rId1" recordCount="12"><cacheSource type="worksheet"><worksheetSource ref="A1:E13" sheet="Q1 &amp; Q2"/></cacheSource><cacheFields count="5"><cacheField name="Region" numFmtId="0"><sharedItems count="3"><s v="North"/><s v="South"/><s v="East"/></sharedItems></cacheField><cacheField name="Product" numFmtId="0"><sharedItems count="3"><s v="Apples"/><s v="Pears"/><m/></sharedItems></cacheField><cacheField name="Year" numFmtId="0"><sharedItems containsNumber="1" count="2"><n v="2025"/><n v="2026"/></sharedItems></cacheField><cacheField name="Amount" numFmtId="0"><sharedItems containsNumber="1" minValue="25" maxValue="150"/></cacheField><cacheField name="Units" numFmtId="0"><sharedItems/></cacheField></cacheFields></pivotCacheDefinition>"#;

    /// A file that says its one filter takes four thousand million lines,
    /// and its headings as many rows, is read as having the one, and the
    /// sums on those counts stay on the sheet.
    #[test]
    fn counts_no_table_can_have_are_bounded() {
        let most = u32::MAX.to_string();
        let mut table = TABLE.to_owned();
        for key in [
            "firstDataRow",
            "firstDataCol",
            "rowPageCount",
            "colPageCount",
        ] {
            let at = table.find(&format!(r#"{key}=""#)).unwrap() + key.len() + 2;
            let end = at + table[at..].find('"').unwrap();
            table.replace_range(at..end, &most);
        }
        let pivot = read_table(&table, Some(CACHE), sheet()).unwrap();
        assert_eq!((pivot.page_rows, pivot.page_cols), (1, 1));
        assert_eq!(pivot.header_rows, zcel_core::MAX_ROWS);
        assert_eq!(pivot.label_cols, zcel_core::MAX_COLS);
        assert_eq!(pivot.filter_area().unwrap().to_string(), "A1:B1");
        let (rows, cols) = pivot.title_lines();
        assert!(rows.is_some() && cols.is_some());
        assert_eq!(pivot.filter_cells().len(), 1);
    }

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
                PivotLine::Subtotal {
                    level: 0,
                    function: None
                },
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
            items_xml("rowItems", &pivot.lines, &[], &pivot, &pivot.row_dims()),
            rows
        );
        assert_eq!(
            items_xml("colItems", &pivot.columns, &[], &pivot, &pivot.col_dims()),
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
            PivotLine::Subtotal {
                level: 0,
                function: None,
            },
            PivotLine::Blank { level: 0 },
            PivotLine::Item { level: 1 },
            PivotLine::Subtotal {
                level: 0,
                function: None,
            },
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
                    Some(items_xml(part, lines, &[], &pivot, &dims)),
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
        let read = read_table(&classic, Some(CACHE), sheet()).unwrap();
        assert!(read.classic && read.unsupported.is_none());
        // The row "Values" is hidden by an extension alone.
        let mut hidden = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        assert!(hidden.values_row && !hidden.classic);
        let of = |xml: &str, table: &PivotTable| pivot_options::with_options(xml, table);
        assert_eq!(of(TABLE, &hidden), None);
        let shown = hidden.clone();
        hidden.values_row = false;
        let xml = of(TABLE, &hidden).unwrap();
        assert_eq!(read_table(&xml, Some(CACHE), sheet()).unwrap(), hidden);
        assert_eq!(of(&xml, &hidden), None);
        let shown = of(&xml, &shown).unwrap();
        assert!(read_table(&shown, Some(CACHE), sheet()).unwrap().values_row);
        // Grouped fields are read, with their groups as their items.
        let grouped = CACHE.replace(
            r#"<cacheField name="Units" numFmtId="0"><sharedItems/>"#,
            r#"<cacheField name="Units" numFmtId="0"><sharedItems/><fieldGroup base="4"><rangePr autoStart="0" startNum="1" endNum="12" groupInterval="4"/><groupItems count="5"><s v="&lt;1"/><s v="1-4"/><s v="5-8"/><s v="9-12"/><s v="&gt;13"/></groupItems></fieldGroup>"#,
        );
        let read = read_table(TABLE, Some(&grouped), sheet()).unwrap();
        assert!(read.unsupported.is_none());
        assert_eq!(
            read.fields[4].group,
            Some(FieldGroup {
                base: 4,
                by: GroupBy::Numbers {
                    start: 1.,
                    end: 12.,
                    interval: 4.,
                    auto_start: false,
                    auto_end: true
                }
            })
        );
        assert_eq!(
            read.fields[4].cache_items,
            ["<1", "1-4", "5-8", "9-12", ">13"]
        );
        // A calculated item naming no field nor place in it is not worked
        // out.
        let calculated = CACHE.replace(
            "</cacheFields>",
            r#"</cacheFields><calculatedItems count="1"><calculatedItem formula="1"/></calculatedItems>"#,
        );
        assert!(
            read_table(TABLE, Some(&calculated), sheet())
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
    fn autofit_on_update_is_read_and_written() {
        let pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        assert_eq!(pivot.autofit, TABLE.contains(r#"useAutoFormatting="1""#));
        for on in [false, true, false] {
            let mut pivot = pivot.clone();
            pivot.autofit = on;
            let table = patched_table(TABLE, &pivot).unwrap();
            assert_eq!(table.contains("useAutoFormatting"), on);
            let again = read_table(&table, Some(CACHE), sheet()).unwrap();
            assert_eq!(again.autofit, on);
        }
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
        let read = read_table(&xml, Some(&cache_xml(&made, &HashMap::new())), sheet()).unwrap();
        assert_eq!(layout_of(&read), layout_of(&made));
        assert_eq!(read.layout(), Some(zcel_core::PivotLayout::Tabular));
        assert!(!read.compact_data && !read.outline_data);
    }

    #[test]
    fn a_written_definition_reads_back_as_the_layout_it_was_given() {
        let mut pivot = read_table(TABLE, Some(CACHE), sheet()).unwrap();
        pivot.range = super::super::parse_range("B5:F20").unwrap();
        let xml = table_xml(&pivot, 7, true);
        let cache = cache_xml(&pivot, &HashMap::new());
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

    /// Excel's table with captions and number formats: a field's caption
    /// leaves the name it reads by, items keep their own names, and each
    /// value field its format, a built-in one by its id and the file's own
    /// by its code.
    #[test]
    fn captions_item_names_and_value_formats_are_read() {
        let file = "pivot-captions.xlsx";
        let table = excel_part(file, "xl/pivotTables/pivotTable1.xml");
        let cache = excel_part(file, "xl/pivotCache/pivotCacheDefinition1.xml");
        let styles = NumFmts::parse(&excel_part(file, "xl/styles.xml"));
        let pivot = read_table_in(&table, Some(&cache), sheet(), &styles.codes, &[]).unwrap();
        let region = &pivot.fields[0];
        assert_eq!(
            (region.name.as_str(), region.shown_name()),
            ("Region", "Area")
        );
        assert_eq!(region.item_caption("North"), "Northern");
        assert_eq!(pivot.fields[2].item_caption("Q2"), "Second");
        let formats: Vec<_> = pivot.data.iter().map(|d| d.num_fmt.clone()).collect();
        assert_eq!(
            formats,
            [
                Some(PivotNumFmt {
                    id: 4,
                    code: Some("#,##0.00".to_owned())
                }),
                Some(PivotNumFmt {
                    id: 164,
                    code: Some("0.0".to_owned())
                }),
            ]
        );
        // A stylesheet that numbers "0.0" otherwise, or lacks it, gives it
        // its own id or a new one; a built-in id stays.
        let mut other = NumFmts::parse(
            r#"<styleSheet><numFmts count="2"><numFmt numFmtId="164" formatCode="0%"/><numFmt numFmtId="165" formatCode="0.0"/></numFmts></styleSheet>"#,
        );
        assert_eq!(other.id_of(formats[1].as_ref().unwrap()), 165);
        assert_eq!(other.id_of(formats[0].as_ref().unwrap()), 4);
        let mut none = NumFmts::parse("<styleSheet/>");
        assert_eq!(none.id_of(formats[1].as_ref().unwrap()), 164);
        let written = none
            .write_into("<styleSheet><fonts/></styleSheet>")
            .unwrap();
        assert!(
            written.contains(
                r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="0.0"/></numFmts><fonts/>"#
            ),
            "{written}"
        );
    }

    /// A column of numbers whose records hold their values is listed in the
    /// order the records first have them, each record then naming its
    /// value by its place, as Excel does.
    #[test]
    fn a_column_of_numbers_is_listed_from_its_records() {
        let records = r#"<pivotCacheRecords count="3"><r><x v="0"/><n v="7"/></r><r><x v="1"/><n v="3"/></r><r><x v="0"/><n v="7"/></r></pivotCacheRecords>"#;
        let cache = r#"<pivotCacheDefinition><cacheFields count="2"><cacheField name="A"><sharedItems count="2"><s v="a"/><s v="b"/></sharedItems></cacheField><cacheField name="N"><sharedItems containsNumber="1" minValue="3" maxValue="7"/></cacheField></cacheFields></pivotCacheDefinition>"#;
        let (cache, records, lists) = listed_in_records(cache, records, &[1]).unwrap();
        assert!(cache.contains(r#"<sharedItems containsNumber="1" minValue="3" maxValue="7" count="2"><n v="7"/><n v="3"/></sharedItems>"#), "{cache}");
        assert!(
            records.contains(r#"<r><x v="1"/><x v="1"/></r><r><x v="0"/><x v="0"/></r>"#),
            "{records}"
        );
        assert_eq!(lists, [(1, vec!["7".to_owned(), "3".to_owned()])]);
        // A field already listed is not listed again.
        assert!(listed_in_records(&cache, &records, &[0]).is_none());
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
