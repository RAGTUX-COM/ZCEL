//! Slicers in the package: the cache of each (`slicerCacheDefinition`),
//! which says what it filters and what its buttons are, and how each
//! slicer on a sheet looks (`slicers`), read into the book and written
//! back. Their frames are drawings (`drawings.rs`).
//!
//! A part whose slicers and cache are as the file has them stays byte for
//! byte as it was; one that changed is changed in place, keeping what zcel
//! does not know of it. A cache zcel cannot read (of a data model, or of
//! tables it does not have) stays as it is, with its slicers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zip::ZipArchive;

use zcel_core::{
    Book, DrawingKind, MAX_SLICER_COLUMNS, SLICER_BUTTON_HEIGHT, SheetId, Slicer, SlicerCache,
    SlicerCross, SlicerItem, SlicerSource,
};

use super::pivots::{cache_value_text, escape, parsed, set_flag, slicers_id, with_ext};
use super::{
    CONTENT_TYPES, Child, Doc, Rels, SheetEntry, Tag, Types, WORKBOOK, WORKBOOK_ORDER,
    WORKBOOK_RELS, WORKSHEET_ORDER, children, local, malformed, merge_children, rels_part,
    required, rewrite_zip, sheet_entries, split_element, text, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::charts::Node;

const CACHE_REL: &str = "http://schemas.microsoft.com/office/2007/relationships/slicerCache";
const CACHE_TYPE: &str = "application/vnd.ms-excel.slicerCache+xml";
const SLICERS_REL: &str = "http://schemas.microsoft.com/office/2007/relationships/slicer";
const SLICERS_TYPE: &str = "application/vnd.ms-excel.slicer+xml";
const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The extensions of the workbook listing the caches: of slicers on
/// tables, and on PivotTables.
const BOOK_EXTS: [&str; 2] = [
    "{46BE6895-7355-4a93-B00E-2C351335B9C9}",
    "{BBE1A952-AA13-448e-AADC-164F8A28A991}",
];
/// The extensions of a worksheet listing its slicers parts, the same way.
const SHEET_EXTS: [&str; 2] = [
    "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}",
    "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
];
/// The order Excel writes its extensions of the workbook and of a sheet in,
/// as far as they are about slicers: read in another, it leaves out the
/// slicers of tables that come before those of PivotTables.
const EXT_ORDER: [&str; 6] = [
    BOOK_EXTS[1],
    BOOK_EXTS[0],
    "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}",
    SHEET_EXTS[1],
    SHEET_EXTS[0],
    "{7E03D99C-DC04-49d9-9315-930204A7B6E9}",
];
/// The extension of a cache naming the table it filters.
const TABLE_CACHE_EXT: &str = "{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}";
/// The extension of a cache whose items with no data are hidden.
const HIDE_EXT: &str = "{470722E0-AACD-4C17-9CDC-17EF765DBC7E}";
/// The extension of a pivot cache with the id slicers know it by.
const PIVOT_CACHE_EXT: &str = "{725AE2AE-9491-48be-B2B4-4EB974FC3084}";

/// What a cache part says.
#[derive(Debug, Clone, PartialEq)]
struct FileCache {
    name: String,
    field: String,
    /// The ids of a table and of its column.
    table: Option<(u32, u32)>,
    /// The PivotTables it filters: each one's sheet id and name.
    tabs: Vec<(u32, String)>,
    pivot_cache: Option<u32>,
    descending: bool,
    custom_lists: bool,
    cross: SlicerCross,
    show_missing: bool,
    hide_no_data: bool,
    items: Vec<FileItem>,
}

/// An `i` of a cache: the value's place among those the pivot cache lists,
/// whether it is selected, and whether it has no data (`nd`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct FileItem {
    x: usize,
    selected: bool,
    no_data: bool,
}

pub(super) fn on(node: &Node, key: &str, default: bool) -> bool {
    node.attr(key)
        .map_or(default, |v| matches!(v, "1" | "true"))
}

impl FileCache {
    /// `None` for a cache of a kind zcel does not know.
    fn parse(xml: &str) -> Option<Self> {
        let root = parsed(xml)?;
        let def = root.child("slicerCacheDefinition")?;
        let exts = || def.child("extLst").into_iter().flat_map(|e| e.all("ext"));
        let table = exts().find_map(|e| e.child("tableSlicerCache"));
        let tabular = def.at(&["data", "tabular"]);
        let settings = table.or(tabular)?;
        let number = |node: &Node, key: &str| node.attr(key)?.parse::<u32>().ok();
        let table = match table {
            Some(t) => Some((number(t, "tableId")?, number(t, "column")?)),
            None => None,
        };
        let tabs = def.child("pivotTables").into_iter();
        let tabs = tabs
            .flat_map(|t| t.all("pivotTable"))
            .filter_map(|t| Some((number(t, "tabId")?, t.attr("name")?.to_owned())))
            .collect();
        let items = tabular.and_then(|t| t.child("items")).into_iter();
        let items = items
            .flat_map(|i| i.all("i"))
            .filter_map(|i| {
                Some(FileItem {
                    x: i.attr("x")?.parse().ok()?,
                    selected: on(i, "s", false),
                    no_data: on(i, "nd", false),
                })
            })
            .collect();
        Some(Self {
            name: def.attr("name")?.to_owned(),
            field: def.attr("sourceName").unwrap_or_default().to_owned(),
            table,
            tabs,
            pivot_cache: tabular.and_then(|t| number(t, "pivotCacheId")),
            descending: settings.attr("sortOrder") == Some("descending"),
            custom_lists: on(settings, "customListSort", true),
            cross: match settings.attr("crossFilter") {
                Some("none") => SlicerCross::None,
                Some("showItemsWithNoData") => SlicerCross::InPlace,
                _ => SlicerCross::DataFirst,
            },
            show_missing: on(settings, "showMissing", true),
            hide_no_data: exts().any(|e| e.child("slicerCacheHideItemsWithNoData").is_some()),
            items,
        })
    }

    /// The settings that say which items stand where.
    fn settings(&self) -> (bool, bool, SlicerCross) {
        (self.descending, self.custom_lists, self.cross)
    }

    /// The attributes its `tableSlicerCache` or `tabular` has by its
    /// settings.
    fn set_settings(&self, tag: &mut Tag) {
        match self.descending {
            true => tag.set("sortOrder", "descending"),
            false => tag.remove("sortOrder"),
        }
        set_flag(tag, "customListSort", self.custom_lists, true);
        if self.table.is_none() {
            set_flag(tag, "showMissing", self.show_missing, true);
        }
        match self.cross {
            SlicerCross::None => tag.set("crossFilter", "none"),
            SlicerCross::InPlace => tag.set("crossFilter", "showItemsWithNoData"),
            SlicerCross::DataFirst => tag.remove("crossFilter"),
        }
    }

    /// The part saying this, over the file's `old` where there is one.
    fn write(&self, old: Option<&str>) -> Option<String> {
        let mut doc = match old {
            Some(old) => Doc::parse(old)?,
            None => Doc {
                prolog: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
                    .to_owned(),
                root: Tag {
                    name: "slicerCacheDefinition".to_owned(),
                    attrs: vec![
                        ("xmlns".to_owned(), X14_NS.to_owned()),
                        (
                            "xmlns:mc".to_owned(),
                            "http://schemas.openxmlformats.org/markup-compatibility/2006"
                                .to_owned(),
                        ),
                        ("mc:Ignorable".to_owned(), "x".to_owned()),
                        ("xmlns:x".to_owned(), MAIN_NS.to_owned()),
                    ],
                },
                children: Vec::new(),
            },
        };
        doc.root.set("name", escape(&self.name));
        doc.root.set("sourceName", escape(&self.field));
        let mut out: Vec<String> = Vec::new();
        if !self.tabs.is_empty() {
            let tabs: String = self
                .tabs
                .iter()
                .map(|(tab, name)| {
                    format!(r#"<pivotTable tabId="{tab}" name="{}"/>"#, escape(name))
                })
                .collect();
            out.push(format!("<pivotTables>{tabs}</pivotTables>"));
        }
        if let Some(id) = self.pivot_cache.filter(|_| self.table.is_none()) {
            // What else the file's list has stays.
            let old = doc
                .child("data")
                .and_then(|d| children(&d.xml).into_iter().next());
            let mut tag = Tag {
                name: "tabular".to_owned(),
                attrs: Vec::new(),
            };
            let mut rest = String::new();
            if let Some(old) = old {
                tag = split_element(&old.xml)?.0;
                let others = children(&old.xml).into_iter();
                rest = others
                    .filter(|c| local(&c.name) != "items")
                    .map(|c| c.xml)
                    .collect();
            }
            tag.set("pivotCacheId", id.to_string());
            self.set_settings(&mut tag);
            let items: String = self
                .items
                .iter()
                .map(|i| {
                    let s = if i.selected { r#" s="1""# } else { "" };
                    let nd = if i.no_data { r#" nd="1""# } else { "" };
                    format!(r#"<i x="{}"{s}{nd}/>"#, i.x)
                })
                .collect();
            let items = format!(
                r#"<items count="{}">{items}</items>{rest}"#,
                self.items.len()
            );
            out.push(format!("<data>{}</data>", tag.to_xml(&items)));
        }
        // Its own extensions in place of the file's, the others kept.
        let mut exts: Vec<String> = Vec::new();
        let mut table_tag = Tag {
            name: "x15:tableSlicerCache".to_owned(),
            attrs: Vec::new(),
        };
        for ext in doc
            .child("extLst")
            .map(|e| children(&e.xml))
            .iter()
            .flatten()
        {
            let uri = Tag::parse(&ext.xml).and_then(|t| t.get("uri"));
            match uri.as_deref() {
                Some(TABLE_CACHE_EXT) => {
                    if let Some(inner) = children(&ext.xml).first() {
                        table_tag = Tag::parse(&inner.xml)?;
                    }
                }
                Some(HIDE_EXT) => {}
                _ => exts.push(ext.xml.clone()),
            }
        }
        // The prefix the root has for the main namespace, which the list's
        // elements are in.
        let prefix = doc.root.attrs.iter().find(|(_, v)| v == MAIN_NS);
        let prefix = prefix
            .and_then(|(k, _)| k.strip_prefix("xmlns:"))
            .map(str::to_owned);
        let ext = |uri: &str, inner: &str| match &prefix {
            Some(p) => {
                format!(r#"<{p}:ext uri="{uri}" xmlns:x15="{X15_NS}">{inner}</{p}:ext>"#)
            }
            None => format!(
                r#"<x:ext xmlns:x="{MAIN_NS}" uri="{uri}" xmlns:x15="{X15_NS}">{inner}</x:ext>"#
            ),
        };
        let mut ours = Vec::new();
        if let Some((table, column)) = self.table {
            table_tag.set("tableId", table.to_string());
            table_tag.set("column", column.to_string());
            self.set_settings(&mut table_tag);
            if !table_tag.name.starts_with("x15:") {
                table_tag.name = "x15:tableSlicerCache".to_owned();
            }
            ours.push(ext(TABLE_CACHE_EXT, &table_tag.to_xml("")));
        }
        if self.hide_no_data {
            ours.push(ext(HIDE_EXT, "<x15:slicerCacheHideItemsWithNoData/>"));
        }
        ours.extend(exts);
        if !ours.is_empty() {
            out.push(format!("<extLst>{}</extLst>", ours.concat()));
        }
        doc.children = as_children(out);
        Some(doc.to_xml())
    }
}

pub(super) fn as_children(xmls: Vec<String>) -> Vec<Child> {
    xmls.into_iter()
        .map(|xml| Child {
            name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
            xml,
        })
        .collect()
}

/// A slicer as the slicers part of its sheet has it.
fn read_slicer(node: &Node) -> Option<Slicer> {
    let name = node.attr("name")?;
    let number = |key: &str| node.attr(key).and_then(|v| v.parse::<i64>().ok());
    let mut slicer = Slicer::new(
        name,
        node.attr("cache")?,
        node.attr("caption").unwrap_or(name),
    );
    slicer.show_header = on(node, "showCaption", true);
    slicer.columns = number("columnCount")
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(1)
        .clamp(1, MAX_SLICER_COLUMNS);
    slicer.button_height = number("rowHeight")
        .filter(|h| *h > 0)
        .unwrap_or(SLICER_BUTTON_HEIGHT);
    slicer.style = node.attr("style").map(str::to_owned);
    slicer.locked = on(node, "lockedPosition", false);
    slicer.start_item = number("startItem")
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    slicer.file_name = Some(name.to_owned());
    Some(slicer)
}

/// A slicer's element, over the file's `old` where there is one: that one
/// as it is when it says the same.
fn slicer_xml(slicer: &Slicer, old: Option<&str>) -> Option<String> {
    let (mut tag, inner) = match old {
        Some(old) => {
            let was = parsed(old)?.children.first().and_then(read_slicer);
            let now = Slicer {
                file_name: Some(slicer.name.clone()),
                ..slicer.clone()
            };
            if was.is_some_and(|was| was == now) {
                return Some(old.to_owned());
            }
            split_element(old)?
        }
        None => (
            Tag {
                name: "slicer".to_owned(),
                attrs: Vec::new(),
            },
            "",
        ),
    };
    let mut set = |key: &str, value: Option<String>| match value {
        Some(value) => tag.set(key, value),
        None => tag.remove(key),
    };
    set("name", Some(escape(&slicer.name)));
    set("cache", Some(escape(&slicer.cache)));
    set("caption", Some(escape(&slicer.caption)));
    let start = slicer.start_item;
    set("startItem", (start > 0).then(|| start.to_string()));
    let columns = slicer.columns;
    set("columnCount", (columns != 1).then(|| columns.to_string()));
    set("showCaption", (!slicer.show_header).then(|| "0".to_owned()));
    set("style", slicer.style.as_deref().map(escape));
    set("lockedPosition", slicer.locked.then(|| "1".to_owned()));
    set("rowHeight", Some(slicer.button_height.to_string()));
    Some(tag.to_xml(inner))
}

/// The name of the slicer a drawing element shows, if it shows one: a
/// frame of its own, not a group with one inside.
pub(super) fn shown_in(xml: &str) -> Option<String> {
    named_by("slicer", xml)
}

/// The name the `element` of a drawing element gives, if it has one.
pub(super) fn named_by(element: &str, xml: &str) -> Option<String> {
    let tag = tag_of(element, xml)?;
    Tag::parse(&xml[tag])?.get("name")
}

/// Where the tag naming a slicer (or, being the `element`, a timeline) is in
/// a drawing element.
fn tag_of(element: &str, xml: &str) -> Option<std::ops::Range<usize>> {
    let at = xml.find(&format!(":{element} "))?;
    let start = xml[..at].rfind('<')?;
    Some(start..at + xml[at..].find('>')? + 1)
}

/// The drawing element of a slicer or a timeline as the file has it, naming
/// it `name`; `element` is the one in it that says which it shows.
pub(super) fn renamed(element: &str, xml: &str, name: &str) -> String {
    let Some(was) = named_by(element, xml).filter(|was| was != name) else {
        return xml.to_owned();
    };
    let mut out = xml.to_owned();
    let mut from = 0;
    // The frame's own name (`cNvPr`) and the slicer's, which are the same.
    while let Some(start) = out[from..].find('<').map(|s| from + s) {
        let Some(end) = out[start..].find('>').map(|e| start + e + 1) else {
            break;
        };
        from = end;
        let named = ["cNvPr", element].iter().any(|n| {
            let tag = &out[start + 1..end];
            let tag = tag.split_once(':').map_or(tag, |(_, t)| t);
            tag.strip_prefix(n)
                .is_some_and(|rest| rest.starts_with(' '))
        });
        if named
            && let Some(mut tag) = Tag::parse(&out[start..end])
            && tag.get("name").as_deref() == Some(&*was)
        {
            tag.set("name", super::drawings::attribute(name));
            let mut new = tag.to_xml("");
            // An element with children (a link) is opened, not closed.
            if !out[start..end].ends_with("/>") {
                new.replace_range(new.len() - 2.., ">");
            }
            out.replace_range(start..end, &new);
            from = start + new.len();
        }
    }
    out
}

/// Whether a slicer can be written: one whose PivotTables are all gone
/// and whose cache no file has yet has no items to name.
pub(super) fn is_writable(book: &Book, slicer: &Slicer) -> bool {
    book.slicer_cache(&slicer.cache)
        .is_some_and(|c| cache_is_writable(book, c))
}

fn cache_is_writable(book: &Book, cache: &SlicerCache) -> bool {
    match cache.source {
        SlicerSource::Table { .. } => book.slicer_column(cache).is_some(),
        SlicerSource::Pivot => cache.part.is_some() || !book.slicer_pivots(&cache.name).is_empty(),
        SlicerSource::Unknown => true,
    }
}

/// The id slicers know a pivot cache by.
pub(super) fn pivot_cache_id(definition: &str) -> Option<u32> {
    let ext = slicers_id(&Doc::parse(definition)?)?;
    children(&ext)
        .iter()
        .find_map(|c| Tag::parse(&c.xml)?.get("pivotCacheId")?.parse().ok())
}

/// The values a pivot cache's definition lists for `field`.
fn listed_values(definition: &str, field: &str) -> Option<Vec<String>> {
    let root = parsed(definition)?;
    let field = root
        .at(&["pivotCacheDefinition", "cacheFields"])?
        .all("cacheField")
        .find(|f| {
            f.attr("name")
                .is_some_and(|n| n.eq_ignore_ascii_case(field))
        })?;
    let listed = field
        .at(&["fieldGroup", "groupItems"])
        .or_else(|| field.child("sharedItems"))?;
    Some(listed.children.iter().map(cache_value_text).collect())
}

/// The pivot caches that slicers and timelines connected to no PivotTable still name:
/// they stay though no table reads them.
pub(super) fn wanted_pivot_caches(zip: &mut Zip<'_>, book: &Book, parts: &[&str]) -> Vec<String> {
    let mut ids: Vec<u32> = book
        .slicer_caches()
        .iter()
        .filter(|c| c.source == SlicerSource::Pivot && book.slicer_pivots(&c.name).is_empty())
        .filter_map(|c| FileCache::parse(&text(zip, c.part.as_deref()?)?)?.pivot_cache)
        .collect();
    ids.extend(super::timelines::wanted_numbers(zip, book));
    if ids.is_empty() {
        return Vec::new();
    }
    let named = parts.iter().filter(|part| {
        text(zip, part)
            .and_then(|x| pivot_cache_id(&x))
            .is_some_and(|id| ids.contains(&id))
    });
    named.map(|p| (*p).to_owned()).collect()
}

pub(super) type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

pub(super) fn dir_of(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

// ---- Reading -----------------------------------------------------------

/// Puts the package's slicers in the book, whose tables, PivotTables and
/// drawings are already in it. `None` if the package cannot be read.
pub(crate) fn read(
    archive: &Archive,
    book: &mut Book,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) -> Option<()> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let parts: Vec<String> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind == CACHE_REL && !r.external)
        .map(|r| r.part("xl"))
        .collect();
    if parts.is_empty() {
        return Some(());
    }
    let sheets = sheet_entries(&workbook, &rels);
    let sheet_of = |tab: u32| {
        let entry = sheets.iter().find(|s| s.sheet_id == tab)?;
        sheet_named(&entry.name)
    };
    let mut pivots = book.pivot_tables().to_vec();
    let mut caches: Vec<SlicerCache> = Vec::new();
    for part in parts {
        let Some(xml) = archive.read_entry(&part) else {
            continue;
        };
        let known = FileCache::parse(&xml).and_then(|file| {
            let source = match file.table {
                Some((table, column)) => SlicerSource::Table { table, column },
                None => SlicerSource::Pivot,
            };
            let mut cache = SlicerCache::new(&file.name, &file.field, source);
            cache.descending = file.descending;
            cache.custom_lists = file.custom_lists;
            cache.cross = file.cross;
            cache.hide_no_data = file.hide_no_data;
            cache.show_missing = file.show_missing;
            if file.table.is_some() {
                book.slicer_column(&cache)?;
                return Some(cache);
            }
            // Every table it names, by its place among the book's.
            let connected: Vec<usize> = file
                .tabs
                .iter()
                .map(|(tab, name)| {
                    let sheet = sheet_of(*tab)?;
                    pivots.iter().position(|p| {
                        p.sheet == sheet
                            && p.name == *name
                            && p.fields
                                .iter()
                                .any(|f| f.name.eq_ignore_ascii_case(&file.field))
                    })
                })
                .collect::<Option<_>>()?;
            if connected.is_empty() {
                let id = file.pivot_cache?;
                let values = rels
                    .all()
                    .iter()
                    .filter(|r| r.kind.ends_with("/pivotCacheDefinition"))
                    .filter_map(|r| archive.read_entry(&r.part("xl")))
                    .find(|x| pivot_cache_id(x) == Some(id))
                    .and_then(|x| listed_values(&x, &file.field))?;
                let items = file.items.iter().filter_map(|i| {
                    let value = values.get(i.x)?;
                    Some(SlicerItem {
                        item: value.clone(),
                        label: value.clone(),
                        selected: i.selected,
                        has_data: !i.no_data,
                    })
                });
                cache.kept = items.collect();
            }
            for index in connected {
                pivots[index].slicers.push(file.name.clone());
            }
            Some(cache)
        });
        let mut cache = match known {
            Some(cache) => cache,
            None => {
                let name = Doc::parse(&xml).and_then(|d| d.root.get("name"));
                let Some(name) = name else {
                    continue;
                };
                SlicerCache::new(&name, "", SlicerSource::Unknown)
            }
        };
        cache.part = Some(part);
        cache.bare = true;
        caches.push(cache);
    }
    book.set_pivot_tables(pivots);

    for entry in &sheets {
        let Some(sheet) = sheet_named(&entry.name) else {
            continue;
        };
        let rels = archive
            .read_entry(&rels_part(&entry.part))
            .and_then(|x| Rels::parse(&x));
        let mut looks: HashMap<String, Slicer> = HashMap::new();
        for rel in rels.iter().flat_map(Rels::all) {
            if rel.kind != SLICERS_REL || rel.external {
                continue;
            }
            let node = archive
                .read_entry(&rel.part(dir_of(&entry.part)))
                .and_then(|x| parsed(&x));
            let node = node.as_ref().and_then(|n| n.child("slicers"));
            for slicer in node.into_iter().flat_map(|n| n.all("slicer")) {
                if let Some(slicer) = read_slicer(slicer) {
                    looks.insert(slicer.name.clone(), slicer);
                }
            }
        }
        let shown: Vec<_> = book
            .drawings(sheet)
            .filter(|d| matches!(&d.kind, DrawingKind::Other(kind) if &**kind == "graphicFrame"))
            .filter_map(|d| Some((d.id, shown_in(&d.source.as_ref()?.0)?)))
            .collect();
        for (id, name) in shown {
            let Some(slicer) = looks.get(&name).cloned() else {
                continue;
            };
            let cache = caches
                .iter_mut()
                .find(|c| c.name == slicer.cache && c.source != SlicerSource::Unknown);
            if let Some(cache) = cache {
                cache.bare = false;
                looks.remove(&name);
                book.set_drawing_kind(sheet, id, DrawingKind::Slicer(Arc::new(slicer)));
            }
        }
        // Those of a data model and those in groups.
        book.keep_slicer_names(looks.into_keys());
    }
    // Excel gives each cache a name in the workbook, which it shows nobody
    // and which stands for nothing; the writer gives them again.
    for cache in &caches {
        let stands_for_nothing = book
            .names()
            .iter()
            .any(|n| n.scope().is_none() && n.name() == cache.name && is_na(n.formula()));
        if stands_for_nothing {
            book.remove_name(&cache.name, None);
        }
    }
    book.set_slicer_caches(caches);
    Some(())
}

pub(super) fn is_na(formula: &str) -> bool {
    formula.trim_start_matches('=') == "#N/A"
}

// ---- Writing -----------------------------------------------------------

/// The parts a save has changed, removed and added so far, over a
/// package.
pub(super) struct Package<'a> {
    zip: Zip<'a>,
    names: HashSet<String>,
    types: Types,
    changed: HashMap<String, String>,
    removed: HashSet<String>,
}

impl<'a> Package<'a> {
    pub(super) fn over(mut zip: Zip<'a>) -> Result<Self, Error> {
        let types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
            .ok_or_else(|| malformed(CONTENT_TYPES))?;
        let names = (0..zip.len())
            .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
            .collect();
        Ok(Self {
            zip,
            names,
            types,
            changed: HashMap::new(),
            removed: HashSet::new(),
        })
    }

    /// The package with the changes made; `None` when there are none.
    pub(super) fn finish(mut self) -> Result<Option<Vec<u8>>, Error> {
        if self.changed.is_empty() && self.removed.is_empty() {
            return Ok(None);
        }
        let types = self.types.to_xml();
        self.write(CONTENT_TYPES, types);
        let changed = self.changed.into_iter();
        let changed = changed.map(|(name, xml)| (name, xml.into_bytes()));
        rewrite_zip(&mut self.zip, changed.collect(), &self.removed, Vec::new()).map(Some)
    }

    pub(super) fn read(&mut self, part: &str) -> Option<String> {
        match self.changed.get(part) {
            Some(xml) => Some(xml.clone()),
            None => text(&mut self.zip, part),
        }
    }

    pub(super) fn write(&mut self, part: &str, xml: String) {
        if self.read(part).as_ref() != Some(&xml) {
            self.changed.insert(part.to_owned(), xml);
        }
    }

    /// A new part `{stem}N.xml` of this type.
    pub(super) fn add(&mut self, stem: &str, content_type: &str, xml: String) -> String {
        let part = (1..)
            .map(|n| format!("{stem}{n}.xml"))
            .find(|n| !self.names.contains(n))
            .expect("some number is free");
        self.names.insert(part.clone());
        self.types.add_override(&part, content_type);
        self.changed.insert(part.clone(), xml);
        part
    }

    pub(super) fn remove(&mut self, part: &str) {
        self.types.remove_part(part);
        self.changed.remove(part);
        self.removed.insert(part.to_owned());
    }
}

/// `package`, which holds the book's tables, PivotTables and drawings,
/// with its slicers as the book has them.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let mut workbook =
        Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    if book.slicer_caches().is_empty() && !rels.all().iter().any(|r| r.kind == CACHE_REL) {
        return Ok(package);
    }
    let mut out = Package::over(zip)?;
    let entries = sheet_entries(&workbook, &rels);
    let sheets = book.sheet_ids();

    // What the written tables and PivotTables are known by.
    let mut tables: HashMap<String, (u32, Vec<u32>)> = HashMap::new();
    for entry in &entries {
        let sheet_rels = out
            .read(&rels_part(&entry.part))
            .and_then(|x| Rels::parse(&x));
        for rel in sheet_rels.iter().flat_map(Rels::all) {
            let part = rel.part(dir_of(&entry.part));
            if rel.kind.ends_with("/table")
                && let Some(table) = out.read(&part).and_then(|x| written_table(&x))
            {
                tables.insert(table.0, table.1);
            }
        }
    }
    let pivot_caches = written_pivot_caches(&mut out, &entries);

    // The caches: the file's that the book has no more go, the others are
    // written over, and new ones added.
    let mut in_file: Vec<(String, String, Option<String>)> = Vec::new();
    for rel in rels.all().into_iter().filter(|r| r.kind == CACHE_REL) {
        let part = rel.part("xl");
        let name = out
            .read(&part)
            .and_then(|x| Doc::parse(&x)?.root.get("name"));
        in_file.push((rel.id, part, name));
    }
    let mut listed: Vec<(String, usize)> = Vec::new();
    let mut written: Vec<&SlicerCache> = Vec::new();
    for cache in book.slicer_caches() {
        if !cache_is_writable(book, cache) {
            continue;
        }
        let had = in_file
            .iter()
            .position(|(_, _, name)| name.as_deref() == Some(&*cache.name));
        let old = had.and_then(|at| out.read(&in_file[at].1));
        if cache.source == SlicerSource::Unknown {
            if let Some(at) = had {
                let (rid, _, _) = in_file.remove(at);
                listed.push((rid, usize::MAX));
                written.push(cache);
            }
            continue;
        }
        let was = old.as_deref().and_then(FileCache::parse);
        let Some(now) = file_cache(
            &mut out,
            book,
            cache,
            was.as_ref(),
            &entries.iter().map(|e| e.sheet_id).collect::<Vec<_>>(),
            &tables,
            &pivot_caches,
            &rels,
        ) else {
            continue;
        };
        let kind = usize::from(now.table.is_none());
        let rid = match had {
            Some(at) => {
                let (rid, part, _) = in_file.remove(at);
                if was.as_ref() != Some(&now)
                    && let Some(xml) = now.write(old.as_deref())
                {
                    out.write(&part, xml);
                }
                rid
            }
            None => {
                let xml = now.write(None).ok_or_else(|| malformed(&cache.name))?;
                let part = out.add("xl/slicerCaches/slicerCache", CACHE_TYPE, xml);
                let rid = rels.fresh_id();
                rels.add(&rid, CACHE_REL, part.strip_prefix("xl/").unwrap_or(&part));
                rid
            }
        };
        listed.push((rid, kind));
        written.push(cache);
    }
    let mut gone: Vec<String> = Vec::new();
    for (rid, part, name) in in_file {
        // A part nothing can be read of is left alone.
        let Some(name) = name else {
            continue;
        };
        rels.remove(|r| r.id == rid);
        out.remove(&part);
        gone.push(name);
        listed.push((rid, 2));
    }

    // Each sheet's slicers.
    for (entry, &sheet) in entries.iter().zip(&sheets) {
        write_sheet(&mut out, book, sheet, &entry.part, &written)?;
    }
    let sheet_parts: Vec<&str> = entries.iter().map(|e| &*e.part).collect();
    drop_unnamed(&mut out, &sheet_parts, SLICERS_REL, "xl/slicers/");

    // The workbook's lists of caches, and a name for each.
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let ext_list = workbook.child("extLst").map(|c| c.xml.clone());
    let mut exts: Vec<Child> = ext_list.as_deref().map(children).unwrap_or_default();
    let before: Vec<String> = exts.iter().map(|e| e.xml.clone()).collect();
    for (kind, uri) in BOOK_EXTS.iter().enumerate() {
        let of_kind = listed.iter().filter(|(_, k)| *k == kind);
        let add: Vec<&str> = of_kind.map(|(rid, _)| rid.as_str()).collect();
        // Those of another kind now, and those gone.
        let others = listed
            .iter()
            .filter(|(_, k)| *k != kind && *k != usize::MAX);
        let drop: Vec<&str> = others.map(|(rid, _)| rid.as_str()).collect();
        let (list, ns) = match kind {
            0 => ("x15:slicerCaches", X15_NS),
            _ => ("x14:slicerCaches", X14_NS),
        };
        list_in_ext(
            &mut exts,
            uri,
            (list, ns),
            ("x14:slicerCache", X14_NS),
            &add,
            &drop,
        );
    }
    let after: Vec<String> = exts.into_iter().map(|e| e.xml).collect();
    if after != before {
        let list = match after.is_empty() {
            true => Vec::new(),
            false => vec![format!("<extLst>{}</extLst>", after.concat())],
        };
        replace.insert("extLst", list);
    }
    let written: Vec<&str> = written.iter().map(|c| c.name.as_str()).collect();
    name_caches(&workbook, &written, &gone, &mut replace);
    if !replace.is_empty() {
        let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
        workbook.children = as_children(body);
        out.write(WORKBOOK, workbook.to_xml());
    }
    out.write(WORKBOOK_RELS, rels.to_xml());
    Ok(out.finish()?.unwrap_or(package))
}

/// Gives each of the caches `written` its name in the workbook, which
/// stands for nothing, and takes out those of the caches `gone`.
pub(super) fn name_caches(
    workbook: &Doc,
    written: &[&str],
    gone: &[String],
    replace: &mut BTreeMap<&str, Vec<String>>,
) {
    let had: Vec<Child> = workbook
        .child("definedNames")
        .map(|d| children(&d.xml))
        .unwrap_or_default();
    let name_of = |c: &Child| Tag::parse(&c.xml).and_then(|t| t.get("name"));
    let mut names: Vec<Child> = had.clone();
    names.retain(|c| {
        let stands_for_nothing = split_element(&c.xml).is_some_and(|(_, f)| is_na(f));
        !(stands_for_nothing && name_of(c).is_some_and(|n| gone.contains(&n)))
    });
    for cache in written {
        if names
            .iter()
            .any(|c| name_of(c).is_some_and(|n| n.eq_ignore_ascii_case(cache)))
        {
            continue;
        }
        let key = cache.to_lowercase();
        let at = names
            .iter()
            .position(|c| name_of(c).is_some_and(|n| n.to_lowercase() > key))
            .unwrap_or(names.len());
        let xml = format!(
            r#"<definedName name="{}">#N/A</definedName>"#,
            escape(cache)
        );
        names.splice(at..at, as_children(vec![xml]));
    }
    if names.len() != had.len() {
        let all: String = names.into_iter().map(|c| c.xml).collect();
        let list = match all.is_empty() {
            true => Vec::new(),
            false => vec![format!("<definedNames>{all}</definedNames>")],
        };
        replace.insert("definedNames", list);
    }
}

/// The pivot cache each written PivotTable reads, by the table's sheet id
/// and name.
pub(super) fn written_pivot_caches(
    out: &mut Package<'_>,
    entries: &[SheetEntry],
) -> HashMap<(u32, String), String> {
    let mut found = HashMap::new();
    for entry in entries {
        let rels = out
            .read(&rels_part(&entry.part))
            .and_then(|x| Rels::parse(&x));
        for rel in rels.iter().flat_map(Rels::all) {
            if !rel.kind.ends_with("/pivotTable") {
                continue;
            }
            let part = rel.part(dir_of(&entry.part));
            let name = out
                .read(&part)
                .and_then(|x| parsed(&x))
                .and_then(|n| Some(n.child("pivotTableDefinition")?.attr("name")?.to_owned()));
            let cache = out
                .read(&rels_part(&part))
                .and_then(|x| Rels::parse(&x))
                .and_then(|r| {
                    let mut all = r.all().into_iter();
                    all.find(|r| r.kind.ends_with("/pivotCacheDefinition"))
                });
            if let (Some(name), Some(cache)) = (name, cache) {
                found.insert((entry.sheet_id, name), cache.part(dir_of(&part)));
            }
        }
    }
    found
}

/// The id slicers and timelines know the pivot cache in `part` by, given
/// to it if it has none: one no other of the caches `all` has.
pub(super) fn cache_number<'c>(
    out: &mut Package<'_>,
    part: &str,
    all: impl Iterator<Item = &'c String>,
) -> Option<u32> {
    let definition = out.read(part)?;
    if let Some(id) = pivot_cache_id(&definition) {
        return Some(id);
    }
    let ids: HashSet<u32> = all.filter_map(|p| pivot_cache_id(&out.read(p)?)).collect();
    let id = (1..).find(|id| !ids.contains(id))?;
    out.write(part, with_cache_id(&definition, id));
    Some(id)
}

/// A pivot cache's definition with `id` for the slicers and timelines of
/// its tables. Excel writes the extension the id is in without one while a
/// table has neither, and opens no file with that extension twice.
fn with_cache_id(definition: &str, id: u32) -> String {
    let has = Doc::parse(definition).and_then(|doc| {
        let list = &doc.child("extLst")?.xml;
        let ext = children(list).into_iter().find(|c| {
            Tag::parse(&c.xml).is_some_and(|t| t.get("uri").as_deref() == Some(PIVOT_CACHE_EXT))
        })?;
        let (outer, inner) = split_element(&ext.xml)?;
        let (mut tag, rest) = split_element(inner.trim())?;
        tag.set("pivotCacheId", id.to_string());
        Some((ext.xml.clone(), outer.to_xml(&tag.to_xml(rest))))
    });
    match has {
        Some((old, new)) => definition.replacen(&old, &new, 1),
        None => with_ext(
            definition,
            &format!(
                r#"<ext uri="{PIVOT_CACHE_EXT}" xmlns:x14="{X14_NS}"><x14:pivotCacheDefinition pivotCacheId="{id}"/></ext>"#
            ),
        ),
    }
}

/// The part of the pivot cache slicers and timelines know by `id`.
pub(super) fn numbered_cache(out: &mut Package<'_>, rels: &Rels, id: u32) -> Option<String> {
    let all = rels.all().into_iter();
    let parts: Vec<String> = all
        .filter(|r| r.kind.ends_with("/pivotCacheDefinition"))
        .map(|r| r.part("xl"))
        .collect();
    parts
        .into_iter()
        .find(|p| out.read(p).and_then(|x| pivot_cache_id(&x)) == Some(id))
}

/// A written table's name (in small letters), id and columns' ids.
fn written_table(xml: &str) -> Option<(String, (u32, Vec<u32>))> {
    let root = parsed(xml)?;
    let table = root.child("table")?;
    let name = table.attr("name").or_else(|| table.attr("displayName"))?;
    let columns = table.child("tableColumns")?;
    let ids = columns
        .all("tableColumn")
        .map(|c| c.attr("id").and_then(|i| i.parse().ok()).unwrap_or(0));
    Some((
        name.to_lowercase(),
        (table.attr("id")?.parse().ok()?, ids.collect()),
    ))
}

/// What the part of `cache` is to say, `was` being what the file's says.
/// `None` if what it filters is not in the package.
#[allow(clippy::too_many_arguments)]
fn file_cache(
    out: &mut Package<'_>,
    book: &Book,
    cache: &SlicerCache,
    was: Option<&FileCache>,
    tab_ids: &[u32],
    tables: &HashMap<String, (u32, Vec<u32>)>,
    pivot_caches: &HashMap<(u32, String), String>,
    rels: &Rels,
) -> Option<FileCache> {
    let mut now = FileCache {
        name: cache.name.clone(),
        field: cache.field.clone(),
        table: None,
        tabs: Vec::new(),
        pivot_cache: None,
        descending: cache.descending,
        custom_lists: cache.custom_lists,
        cross: cache.cross,
        show_missing: cache.show_missing,
        hide_no_data: cache.hide_no_data,
        items: Vec::new(),
    };
    if let Some((table, col)) = book.slicer_column(cache) {
        let (id, columns) = tables.get(&table.name.to_lowercase())?;
        let column = columns.get((col - table.range.start.col) as usize)?;
        now.table = Some((*id, *column));
        now.show_missing = was.is_none_or(|w| w.show_missing);
        return Some(now);
    }
    for index in book.slicer_pivots(&cache.name) {
        let pivot = &book.pivot_tables()[index];
        let tab = *tab_ids.get(book.sheet_index(pivot.sheet)?)?;
        now.tabs.push((tab, pivot.name.clone()));
    }
    // Tables of one cache alone, as Excel has them.
    if let Some(first) = now.tabs.first().and_then(|t| pivot_caches.get(t)) {
        now.tabs.retain(|t| pivot_caches.get(t) == Some(first));
    }
    // The file's order for those it has.
    if let Some(was) = was {
        let place = |t: &(u32, String)| was.tabs.iter().position(|w| w == t);
        now.tabs.sort_by_key(|t| place(t).unwrap_or(was.tabs.len()));
    }
    let part = match now.tabs.first() {
        Some(tab) => pivot_caches.get(tab)?.clone(),
        None => numbered_cache(out, rels, was?.pivot_cache?)?,
    };
    let id = cache_number(out, &part, pivot_caches.values())?;
    let definition = out.read(&part)?;
    now.pivot_cache = Some(id);
    let values = listed_values(&definition, &cache.field).unwrap_or_default();
    let items = book.every_slicer_item(&cache.name, &[]);
    let mut places: HashMap<&str, usize> = HashMap::new();
    for (at, value) in values.iter().enumerate() {
        places.entry(value).or_insert(at);
    }
    now.items = items
        .iter()
        .filter_map(|i| {
            Some(FileItem {
                x: *places.get(i.item.as_str())?,
                selected: i.selected,
                no_data: !i.has_data,
            })
        })
        .collect();
    // Values listed that no table shows any more.
    let listed: HashSet<usize> = now.items.iter().map(|i| i.x).collect();
    for x in 0..values.len() {
        if !listed.contains(&x) {
            now.items.push(FileItem {
                x,
                selected: true,
                no_data: cache.cross != SlicerCross::None,
            });
        }
    }
    // As the file orders them (by the lists of whoever saved it) when
    // nothing else is different.
    if let Some(was) = was
        && was.settings() == now.settings()
        && was.items.len() == now.items.len()
        && let was_items = was.items.iter().collect::<HashSet<_>>()
        && now.items.iter().all(|i| was_items.contains(i))
    {
        now.items.clone_from(&was.items);
    }
    Some(now)
}

/// Writes a sheet's slicers into its slicers parts, one for those of
/// tables and one for those of PivotTables, and lists them in the sheet.
fn write_sheet(
    out: &mut Package<'_>,
    book: &Book,
    sheet: SheetId,
    sheet_part: &str,
    written: &[&SlicerCache],
) -> Result<(), Error> {
    let rels_name = rels_part(sheet_part);
    let rels_xml = out.read(&rels_name);
    let mut rels = match &rels_xml {
        Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&rels_name))?,
        None => Rels::empty(),
    };
    let kind_of = |slicer: &Slicer| {
        let cache = written.iter().find(|c| c.name == slicer.cache)?;
        Some(usize::from(cache.source == SlicerSource::Pivot))
    };
    let mut ours: Vec<(&Arc<Slicer>, usize)> = book
        .drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Slicer(slicer) => Some((slicer, kind_of(slicer)?)),
            _ => None,
        })
        .collect();
    let parts: Vec<(String, String)> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind == SLICERS_REL && !r.external)
        .map(|r| (r.id.clone(), r.part(dir_of(sheet_part))))
        .collect();
    if ours.is_empty() && parts.is_empty() {
        return Ok(());
    }
    let sheet_xml = out.read(sheet_part).ok_or_else(|| malformed(sheet_part))?;
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(sheet_part))?;
    let mut exts: Vec<Child> = doc
        .child("extLst")
        .map(|e| children(&e.xml))
        .unwrap_or_default();
    let before: Vec<String> = exts.iter().map(|e| e.xml.clone()).collect();
    // The slicers zcel does not know stay while their frames do.
    let drawn: HashSet<String> = rels
        .all()
        .into_iter()
        .filter(|r| r.kind.ends_with("/drawing"))
        .filter_map(|r| Doc::parse(&out.read(&r.part(dir_of(sheet_part)))?))
        .flat_map(|d| d.children)
        .flat_map(|c| all_shown_in("slicer", &c.xml))
        .collect();
    let mut kinds: [Option<String>; 2] = [None, None];
    let mut drop: Vec<String> = Vec::new();
    for (rid, part) in &parts {
        let of_tables = exts.iter().any(|e| {
            Tag::parse(&e.xml).and_then(|t| t.get("uri")).as_deref() == Some(SHEET_EXTS[0])
                && list_names(&e.xml, rid)
        });
        let kind = usize::from(!of_tables);
        let xml = out.read(part).ok_or_else(|| malformed(part))?;
        let mut slicers = Doc::parse(&xml).ok_or_else(|| malformed(part))?;
        if slicers.children.is_empty() {
            // Nothing in it is the book's: it may stand for a damaged one.
            continue;
        }
        let mut kept: Vec<String> = Vec::new();
        for child in &slicers.children {
            let name =
                parsed(&child.xml).and_then(|n| Some(n.children.first()?.attr("name")?.to_owned()));
            let Some(name) = name.filter(|_| local(&child.name) == "slicer") else {
                kept.push(child.xml.clone());
                continue;
            };
            let own = ours
                .iter()
                .position(|(s, _)| s.name == name)
                .or_else(|| {
                    let was = |s: &Slicer| s.file_name.as_deref() == Some(&*name);
                    ours.iter().position(|(s, _)| was(s))
                })
                .filter(|at| ours[*at].1 == kind);
            if let Some(at) = own {
                kept.extend(slicer_xml(ours.remove(at).0, Some(&child.xml)));
            } else if drawn.contains(&name) && !book.slicers().any(|(_, _, s)| s.name == name) {
                kept.push(child.xml.clone());
            }
        }
        if kinds[kind].is_none() {
            // New ones go in the first part of their kind.
            ours.retain(|(slicer, k)| {
                if *k == kind {
                    kept.extend(slicer_xml(slicer, None));
                }
                *k != kind
            });
        }
        if kept.is_empty() {
            rels.remove(|r| r.id == *rid);
            out.remove(part);
            drop.push(rid.clone());
            continue;
        }
        slicers.children = as_children(kept);
        out.write(part, slicers.to_xml());
        kinds[kind].get_or_insert(rid.clone());
    }
    for (kind, listed) in kinds.iter_mut().enumerate() {
        let new: String = ours
            .iter()
            .filter(|(_, k)| *k == kind)
            .filter_map(|(s, _)| slicer_xml(s, None))
            .collect();
        if new.is_empty() {
            continue;
        }
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<slicers xmlns=\"{X14_NS}\">{new}</slicers>"
        );
        let part = out.add("xl/slicers/slicer", SLICERS_TYPE, xml);
        let rid = rels.fresh_id();
        let file = part.rsplit('/').next().unwrap_or(&part);
        rels.add(&rid, SLICERS_REL, &format!("../slicers/{file}"));
        *listed = Some(rid);
    }
    let drop: Vec<&str> = drop.iter().map(String::as_str).collect();
    for (kind, uri) in SHEET_EXTS.iter().enumerate() {
        let add: Vec<&str> = kinds[kind].as_deref().into_iter().collect();
        let ns = [X15_NS, X14_NS][kind];
        list_in_ext(
            &mut exts,
            uri,
            ("x14:slicerList", ns),
            ("x14:slicer", X14_NS),
            &add,
            &drop,
        );
    }
    let after: Vec<String> = exts.into_iter().map(|e| e.xml).collect();
    if after != before {
        let list = match after.is_empty() {
            true => Vec::new(),
            false => vec![format!("<extLst>{}</extLst>", after.concat())],
        };
        let replace = BTreeMap::from([("extLst", list)]);
        doc.children = as_children(merge_children(&doc.children, &replace, WORKSHEET_ORDER));
        out.write(sheet_part, doc.to_xml());
    }
    if rels_xml.is_some() || !rels.all().is_empty() {
        out.write(&rels_name, rels.to_xml());
    }
    Ok(())
}

/// The names of every slicer (or timeline) a drawing element shows, inside groups too.
pub(super) fn all_shown_in(element: &str, xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(tag) = tag_of(element, rest) {
        out.extend(Tag::parse(&rest[tag.clone()]).and_then(|t| t.get("name")));
        rest = &rest[tag.end..];
    }
    out
}

/// Takes out the slicers or timelines parts, those of relationship `kind`
/// in `folder`, that no sheet has any more (their sheets were deleted).
pub(super) fn drop_unnamed(out: &mut Package<'_>, sheets: &[&str], kind: &str, folder: &str) {
    let mut named: HashSet<String> = HashSet::new();
    for sheet in sheets {
        let rels = out.read(&rels_part(sheet)).and_then(|x| Rels::parse(&x));
        for rel in rels.iter().flat_map(Rels::all) {
            if rel.kind == kind {
                named.insert(rel.part(dir_of(sheet)));
            }
        }
    }
    let stray: Vec<String> = out
        .names
        .iter()
        .filter(|n| n.starts_with(folder) && n.ends_with(".xml"))
        .filter(|n| !named.contains(*n) && !out.removed.contains(*n))
        .cloned()
        .collect();
    for part in stray {
        out.remove(&part);
    }
}

/// Whether an extension's list names the relationship `rid`.
fn list_names(ext: &str, rid: &str) -> bool {
    children(ext)
        .iter()
        .flat_map(|list| children(&list.xml))
        .any(|c| rid_of(&c.xml).as_deref() == Some(rid))
}

pub(super) fn rid_of(xml: &str) -> Option<String> {
    let tag = Tag::parse(xml)?;
    let id = tag.attrs.iter().find(|(k, _)| k.ends_with(":id"))?;
    Some(id.1.clone())
}

/// Lists the relationships `add` in the extension `uri` and takes `drop`
/// out of it: `list` is the name of the element holding the list and the
/// namespace of its prefix, `item` those of each element in it. An
/// extension with nothing left in it goes.
pub(super) fn list_in_ext(
    exts: &mut Vec<Child>,
    uri: &str,
    (list, ns): (&str, &str),
    (item, item_ns): (&str, &str),
    add: &[&str],
    drop: &[&str],
) {
    let at = exts.iter().position(|e| {
        Tag::parse(&e.xml)
            .and_then(|t| t.get("uri"))
            .is_some_and(|u| u.eq_ignore_ascii_case(uri))
    });
    let had: Vec<String> = at
        .map(|at| children(&exts[at].xml))
        .iter()
        .flatten()
        .flat_map(|l| children(&l.xml))
        .map(|c| c.xml)
        .collect();
    let is_in = |rids: &[&str], xml: &str| rid_of(xml).is_some_and(|r| rids.contains(&&*r));
    let mut now: Vec<String> = had.clone();
    now.retain(|xml| !is_in(drop, xml));
    for rid in add {
        if !had.iter().any(|xml| is_in(&[rid], xml)) {
            now.push(format!(
                r#"<{item} xmlns:{}="{item_ns}" xmlns:r="{R_NS}" r:id="{rid}"/>"#,
                item.split(':').next().unwrap_or("x14")
            ));
        }
    }
    if now == had {
        return;
    }
    let at = match (at, now.is_empty()) {
        (Some(at), true) => {
            exts.remove(at);
            return;
        }
        (Some(at), false) => at,
        (None, _) => {
            let prefix = list.split(':').next().unwrap_or("x14");
            // The list's own prefix, where it is not the extension's.
            let (outer, inner) = match (prefix, ns) {
                ("x14", X15_NS) => ("x15", format!(r#" xmlns:x14="{X14_NS}""#)),
                (prefix, _) => (prefix, String::new()),
            };
            let xml = format!(
                r#"<ext uri="{uri}" xmlns:{outer}="{ns}"><{list}{inner}>{}</{list}></ext>"#,
                now.concat()
            );
            // Before the first that Excel writes after it.
            let rank = |uri: &str| EXT_ORDER.iter().position(|u| u.eq_ignore_ascii_case(uri));
            let later = |e: &Child| {
                let its = Tag::parse(&e.xml).and_then(|t| t.get("uri"));
                its.and_then(|u| rank(&u)) > rank(uri)
            };
            let place = exts.iter().position(later).unwrap_or(exts.len());
            exts.splice(place..place, as_children(vec![xml]));
            return;
        }
    };
    let Some((ext, _)) = split_element(&exts[at].xml) else {
        return;
    };
    let old = children(&exts[at].xml);
    let Some((tag, _)) = old.first().and_then(|l| split_element(&l.xml)) else {
        return;
    };
    exts[at].xml = ext.to_xml(&tag.to_xml(&now.concat()));
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE_CACHE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<slicerCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x xr10" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xr10="http://schemas.microsoft.com/office/spreadsheetml/2016/revision10" name="Slicer_Region" xr10:uid="{E6AA71DD-EA3E-4C46-8F2B-B3A2D1A3E144}" sourceName="Region"><extLst><x:ext uri="{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:tableSlicerCache tableId="1" column="1" customListSort="0"/></x:ext></extLst></slicerCacheDefinition>"#;

    #[test]
    fn a_cache_part_says_what_it_is_given_and_keeps_the_rest() {
        let mut cache = FileCache::parse(TABLE_CACHE).unwrap();
        assert_eq!(cache.table, Some((1, 1)));
        assert!(!cache.custom_lists && !cache.descending && !cache.hide_no_data);
        // Written as it is, it is as it was.
        assert_eq!(cache.write(Some(TABLE_CACHE)).unwrap(), TABLE_CACHE);
        cache.descending = true;
        cache.hide_no_data = true;
        cache.cross = SlicerCross::InPlace;
        cache.field = "A & B".to_owned();
        let xml = cache.write(Some(TABLE_CACHE)).unwrap();
        assert!(xml.contains("E6AA71DD-EA3E"), "{xml}");
        assert_eq!(FileCache::parse(&xml).unwrap(), cache);
        assert_eq!(
            FileCache::parse(&cache.write(None).unwrap()).unwrap(),
            cache
        );
    }

    #[test]
    fn a_pivot_cache_part_lists_its_tables_and_items() {
        let cache = FileCache {
            name: "Slicer_Region".to_owned(),
            field: "Region".to_owned(),
            table: None,
            tabs: vec![(2, "One".to_owned()), (3, "Two".to_owned())],
            pivot_cache: Some(7),
            descending: false,
            custom_lists: true,
            cross: SlicerCross::None,
            show_missing: false,
            hide_no_data: false,
            items: vec![
                FileItem {
                    x: 1,
                    selected: true,
                    no_data: false,
                },
                FileItem {
                    x: 0,
                    selected: false,
                    no_data: true,
                },
            ],
        };
        let xml = cache.write(None).unwrap();
        assert!(
            xml.contains(
                r#"<data><tabular pivotCacheId="7" showMissing="0" crossFilter="none"><items count="2"><i x="1" s="1"/><i x="0" nd="1"/></items></tabular></data>"#
            ),
            "{xml}"
        );
        assert_eq!(FileCache::parse(&xml).unwrap(), cache);
    }

    #[test]
    fn a_drawing_element_follows_its_slicer_s_name() {
        let xml = r#"<a><xdr:cNvPr id="2" name="Region"><a:extLst/></xdr:cNvPr><sle:slicer xmlns:sle="s" name="Region"/><xdr:cNvPr id="0" name=""/></a>"#;
        assert_eq!(shown_in(xml).as_deref(), Some("Region"));
        assert_eq!(renamed("slicer", xml, "Region"), xml);
        assert_eq!(
            renamed("slicer", xml, "R&D"),
            r#"<a><xdr:cNvPr id="2" name="R&amp;D"><a:extLst/></xdr:cNvPr><sle:slicer xmlns:sle="s" name="R&amp;D"/><xdr:cNvPr id="0" name=""/></a>"#
        );
    }
}
