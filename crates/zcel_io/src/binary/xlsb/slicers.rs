//! Slicers and their caches as .xlsb has them ([MS-XLSB] 2.1.7.46 and 47),
//! written as the XML .xlsx has, with the styles for them and for
//! timelines. Timelines themselves are XML in both formats.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::super::model::{DECLARATION, attr, flag};
use super::super::reader::Bytes;
use super::super::source::{root, whole};
use super::super::xml::{Node, Pull};
use super::{Records, dxf_xml};
use crate::cells::unescape_excel;
use crate::package::{Doc, escape};
use crate::rich::escape_excel;

/// The record types that name the part of a relationship: slicers and
/// their caches, for tables and for PivotTables, and timelines and theirs.
pub(super) const NAMED: [Named; 5] = [
    Named {
        kind: 1072,
        version: 2,
        uri: "{BBE1A952-AA13-448e-AADC-164F8A28A991}",
        list: "x14:slicerCaches",
        item: "x14:slicerCache",
    },
    Named {
        kind: 2076,
        version: 3,
        uri: "{46BE6895-7355-4a93-B00E-2C351335B9C9}",
        list: "x15:slicerCaches",
        item: "x14:slicerCache",
    },
    Named {
        kind: 2085,
        version: 3,
        uri: "{D0CA8CA8-9F24-4464-BF8E-62219DCF47F9}",
        list: "x15:timelineCacheRefs",
        item: "x15:timelineCacheRef",
    },
    Named {
        kind: 1081,
        version: 2,
        uri: "{A8765BA9-456A-4dab-B4F3-ACF838C121DE}",
        list: "x14:slicerList",
        item: "x14:slicer",
    },
    Named {
        kind: 2089,
        version: 3,
        uri: "{7E03D99C-DC04-49d9-9315-930204A7B6E9}",
        list: "x15:timelineRefs",
        item: "x15:timelineRef",
    },
];

/// The extension of a worksheet that lists the slicers of its tables, by
/// the same record as those of PivotTables.
pub(super) const TABLE_SLICERS: &str = "{3A4CF648-6AED-40f4-86FF-DC5316D8AED3}";

pub(super) struct Named {
    pub kind: u16,
    /// Which version of Excel the records belong to: 2 for 2010 and 3 for
    /// 2013, as the mark before them says.
    pub version: u8,
    pub uri: &'static str,
    pub list: &'static str,
    pub item: &'static str,
}

/// Which kind of part it is that slicers or timelines are made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Part {
    SlicerCache,
    Slicers,
    TimelineCache,
    Timelines,
}

impl Part {
    /// By its type, in either format.
    pub(super) fn of(kind: &str) -> Option<Self> {
        let kind = kind.strip_prefix(super::BINARY)?;
        Some(match kind.strip_suffix("+xml").unwrap_or(kind) {
            "slicerCache" => Self::SlicerCache,
            "slicer" => Self::Slicers,
            "timelineCache" => Self::TimelineCache,
            "timeline" => Self::Timelines,
            _ => return None,
        })
    }
}

/// The slicers and timelines of a workbook that can be written: Excel
/// repairs a file where one hangs on a PivotTable or a cache that is not
/// there.
#[derive(Debug, Default)]
pub(super) struct Kept {
    /// Their parts as XML, by name in lower case, without what is left out.
    pub parts: HashMap<String, String>,
    slicers: HashSet<String>,
    timelines: HashSet<String>,
    pub lost_slicers: bool,
    pub lost_timelines: bool,
}

/// What slicers and timelines hang on.
#[derive(Debug, Default)]
pub(super) struct Tables {
    /// The PivotTables, each by the number of its sheet and its name.
    pub tables: HashSet<(u32, String)>,
    /// The numbers slicers know the caches of PivotTables by.
    pub caches: HashSet<u32>,
}

impl Tables {
    /// Adds the number the cache `xml` goes by.
    pub(super) fn cache(&mut self, xml: &Node) {
        let extensions = xml.child("extLst").into_iter();
        let extensions = extensions.flat_map(Node::nodes).flat_map(Node::nodes);
        self.caches
            .extend(extensions.filter_map(|n| whole::<u32>(n, "pivotCacheId")));
    }
}

/// `text` as a tree.
pub(super) fn parsed(text: &str) -> Option<Node> {
    root(Pull::new(text.as_bytes()).all())
}

fn name_in(node: &Node, attribute: &str) -> String {
    unescape_excel(node.get(attribute).unwrap_or_default()).to_lowercase()
}

impl Kept {
    /// `parts` are each a part's name, its kind and its XML, `None` when
    /// there is something in it that cannot be written.
    pub(super) fn new(parts: Vec<(String, Part, Option<String>)>, tables: &Tables) -> Self {
        let mut out = Self::default();
        let lose = |out: &mut Self, kind: Part| match kind {
            Part::SlicerCache | Part::Slicers => out.lost_slicers = true,
            Part::TimelineCache | Part::Timelines => out.lost_timelines = true,
        };
        // The caches by name, each with its part.
        let mut caches: [HashMap<String, String>; 2] = Default::default();
        for (name, kind, xml) in &parts {
            let of = match kind {
                Part::SlicerCache => 0,
                Part::TimelineCache => 1,
                _ => continue,
            };
            let node = xml.as_deref().and_then(parsed);
            match (xml, node.filter(|node| hangs(node, tables))) {
                (Some(xml), Some(node)) => {
                    let part = name.to_ascii_lowercase();
                    caches[of].insert(name_in(&node, "name"), part.clone());
                    out.parts.insert(part, xml.clone());
                }
                _ => lose(&mut out, *kind),
            }
        }
        let mut used: HashSet<String> = HashSet::new();
        for (name, kind, xml) in parts {
            let of = match kind {
                Part::Slicers => 0,
                Part::Timelines => 1,
                _ => continue,
            };
            let Some(mut doc) = xml.as_deref().and_then(Doc::parse) else {
                lose(&mut out, kind);
                continue;
            };
            let before = doc.children.len();
            let mut names = Vec::new();
            doc.children.retain(|child| {
                let Some(node) = parsed(&child.xml) else {
                    return false;
                };
                let cache = name_in(&node, "cache");
                let there = caches[of].contains_key(&cache);
                if there {
                    names.push(name_in(&node, "name"));
                    used.insert(caches[of][&cache].clone());
                }
                there
            });
            if doc.children.len() < before {
                lose(&mut out, kind);
            }
            if doc.children.is_empty() {
                continue;
            }
            let shown = [&mut out.slicers, &mut out.timelines];
            shown
                .into_iter()
                .nth(of)
                .into_iter()
                .for_each(|s| s.extend(names.drain(..)));
            let xml = match xml {
                Some(xml) if doc.children.len() == before => xml,
                _ => doc.to_xml(),
            };
            out.parts.insert(name.to_ascii_lowercase(), xml);
        }
        // A cache whose slicers are left out has nothing to show it.
        for (caches, lost) in caches.iter().zip([out.lost_slicers, out.lost_timelines]) {
            for part in caches.values().filter(|part| lost && !used.contains(*part)) {
                out.parts.remove(part);
            }
        }
        out
    }

    pub(super) fn has(&self, part: &str) -> bool {
        self.parts.contains_key(&part.to_ascii_lowercase())
    }

    /// Whether the place `xml` in a drawing shows a slicer or timeline that
    /// is left out.
    pub(super) fn is_gone(&self, xml: &str) -> bool {
        let spaces = ["2010/slicer\"", "2012/timeslicer\""];
        if !spaces.iter().any(|s| xml.contains(&format!("drawing/{s}"))) {
            return false;
        }
        let Some(node) = parsed(xml) else {
            return true;
        };
        let mut next = vec![&node];
        while let Some(node) = next.pop() {
            let list = match node.tag.name.rsplit(':').next() {
                Some("slicer") => &self.slicers,
                Some("timeslicer") => &self.timelines,
                _ => {
                    next.extend(node.nodes());
                    continue;
                }
            };
            if !list.contains(&name_in(node, "name")) {
                return true;
            }
        }
        false
    }
}

/// Whether all a cache of slicers or a timeline hangs on is there.
fn hangs(cache: &Node, there: &Tables) -> bool {
    let tables = cache.child("pivotTables").into_iter();
    let tables = tables.flat_map(Node::nodes).map(|table| {
        let name = unescape_excel(table.get("name").unwrap_or_default());
        whole::<u32>(table, "tabId").map(|sheet| (sheet, name.into_owned()))
    });
    let known = tables.map(|t| t.is_some_and(|t| there.tables.contains(&t)));
    let known: Vec<bool> = known.collect();
    if !known.is_empty() {
        return known.into_iter().all(|known| known);
    }
    // One of a table, or one that no PivotTable listens to now.
    let data = cache.child("data").into_iter().chain(cache.child("state"));
    let mut caches = data
        .flat_map(|node| std::iter::once(node).chain(node.nodes()))
        .filter_map(|node| whole::<u32>(node, "pivotCacheId"));
    caches.all(|id| there.caches.contains(&id))
}

/// The extension of a cache naming the table it filters.
pub(super) const TABLE_EXT: &str = "{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}";
/// The extension of a cache whose items with no data are hidden.
pub(super) const HIDE_EXT: &str = "{470722E0-AACD-4C17-9CDC-17EF765DBC7E}";

pub(super) const ORDERS: [(u8, &str); 2] = [(1, "ascending"), (2, "descending")];
/// What is done with items that have no data. The usual comes second, and
/// when they are hidden, which an extension says, its number is another.
pub(super) const CROSS: [&str; 3] = ["none", "showItemsWithDataAtTop", "showItemsWithNoData"];

const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The `<ext>` elements that name the parts in `found`, each with its
/// place in [`NAMED`] and whether it is one of a table.
pub(super) fn references(found: &[(usize, bool, String)]) -> String {
    let mut out = String::new();
    for (at, named) in NAMED.iter().enumerate() {
        for of_table in [false, true] {
            let ids = found.iter().filter(|f| (f.0, f.1) == (at, of_table));
            let items: String = ids
                .map(|(_, _, id)| format!(r#"<{} r:id="{}"/>"#, named.item, escape(id)))
                .collect();
            if items.is_empty() {
                continue;
            }
            let uri = if of_table { TABLE_SLICERS } else { named.uri };
            let list = named.list;
            let _ = write!(
                out,
                r#"<ext uri="{uri}" xmlns:x14="{X14}" xmlns:x15="{X15}" xmlns:r="{R_NS}"><{list}>{items}</{list}></ext>"#
            );
        }
    }
    out
}

/// The parts the records of a workbook name, those [`NAMED`] lists.
pub(super) fn all_named(part: &[u8]) -> Vec<(usize, bool, String)> {
    let mut version = 0;
    let mut out = Vec::new();
    for (kind, r) in Records(part) {
        match kind {
            35 => version = r.0.first().copied().unwrap_or(0),
            36 => version = 0,
            _ if version > 0 => out.extend(named(kind, version, r)),
            _ => {}
        }
    }
    out
}

/// Which part a record names, when it is one of [`NAMED`].
pub(super) fn named(kind: u16, version: u8, mut r: Bytes) -> Option<(usize, bool, String)> {
    let at = NAMED.iter().position(|n| n.kind == kind)?;
    // Its head says that a relationship follows.
    (r.u32()? == 8).then_some(())?;
    let count = r.u16()?;
    let id = r.utf16(usize::from(count))?;
    Some((at, version != NAMED[at].version, id))
}

/// The records of a part but for those old readers pass over, which hold
/// the ids of its revisions.
fn records(part: &[u8]) -> Option<Vec<(u16, Bytes<'_>)>> {
    let mut all = Records(part);
    let mut out = Vec::new();
    let mut passed = false;
    for (kind, r) in all.by_ref() {
        match kind {
            37 | 38 => passed = kind == 37,
            35 | 36 => {}
            _ if passed => {}
            // One for a slicer or a cache: no file has as many.
            _ if out.len() > 1_000_000 => return None,
            _ => out.push((kind, r)),
        }
    }
    all.0.is_empty().then_some(out)
}

fn text(name: &str, text: &str) -> String {
    attr(name, escape_excel(text, &[]))
}

/// How items are sorted and which come first, as the flags of a cache.
fn order(flags: u8) -> Option<String> {
    let mut out = String::new();
    match flags & 3 {
        2 => out += &attr("sortOrder", "descending"),
        0 | 1 => {}
        _ => return None,
    }
    if flags >> 4 & 1 == 0 {
        out += &attr("customListSort", 0);
    }
    match flags >> 2 & 3 {
        1 | 3 => {}
        cross => out += &attr("crossFilter", CROSS[usize::from(cross)]),
    }
    Some(out)
}

/// A cache of slicers, `xl/slicerCaches/slicerCache1.xml`; `None` for what
/// is not known here, such as one of a cube.
pub(super) fn cache(part: &[u8]) -> Option<String> {
    let mut head = None;
    let mut tables = String::new();
    let mut items = None;
    let mut extensions = String::new();
    for (kind, mut r) in records(part)? {
        match kind {
            // Begins and ends.
            1075 | 1076 | 1078 | 1101 | 2078 => {}
            1077 => {
                let (name, field) = (r.wide()?, r.wide()?);
                head = Some(text("name", &name) + &text("sourceName", &field));
            }
            1085 => {
                for _ in 0..r.u32()? {
                    let sheet = r.u32()?;
                    let name = r.wide()?;
                    let _ = write!(
                        tables,
                        "<pivotTable{}{}/>",
                        attr("tabId", sheet),
                        text("name", &name)
                    );
                }
            }
            1100 => {
                r.u32()?;
                let id = attr("pivotCacheId", r.u32()?);
                let flags = r.u8()?;
                let mut out = format!("<tabular{id}{}", order(flags)?);
                if flags >> 5 & 1 == 0 {
                    out += &attr("showMissing", 0);
                }
                items = Some((out, String::new()));
            }
            1102 => {
                let count = r.u32()?;
                let list = &mut items.as_mut()?.1;
                let _ = write!(list, r#"<items count="{count}">"#);
                for _ in 0..count {
                    let (place, flags) = (r.u32()?, r.u8()?);
                    let _ = write!(
                        list,
                        "<i{}{}{}/>",
                        attr("x", place),
                        flag("s", flags & 1 != 0),
                        flag("nd", flags & 2 != 0)
                    );
                }
                *list += "</items>";
            }
            2077 => {
                r.u32()?;
                let (column, table) = (r.u32()?, r.u32()?);
                let _ = write!(
                    extensions,
                    r#"<x:ext uri="{TABLE_EXT}" xmlns:x15="{X15}"><x15:tableSlicerCache{}{}{}/></x:ext>"#,
                    attr("tableId", table),
                    attr("column", column),
                    order(r.u8()?)?
                );
            }
            2105 => {
                r.u32()?;
                if r.u32()? != 0 {
                    let _ = write!(
                        extensions,
                        r#"<x:ext uri="{HIDE_EXT}" xmlns:x15="{X15}"><x15:slicerCacheHideItemsWithNoData/></x:ext>"#
                    );
                }
            }
            _ => return None,
        }
    }
    if !tables.is_empty() {
        tables = format!("<pivotTables>{tables}</pivotTables>");
    }
    let data = items.map_or_else(String::new, |(head, items)| {
        format!("<data>{head}>{items}</tabular></data>")
    });
    if !extensions.is_empty() {
        extensions = format!("<extLst>{extensions}</extLst>");
    }
    Some(format!(
        r#"{DECLARATION}<slicerCacheDefinition xmlns="{X14}" xmlns:x="{MAIN_NS}"{}>{tables}{data}{extensions}</slicerCacheDefinition>"#,
        head?
    ))
}

/// The slicers of a sheet, `xl/slicers/slicer1.xml`.
pub(super) fn slicers(part: &[u8]) -> Option<String> {
    let mut out = format!(r#"{DECLARATION}<slicers xmlns="{X14}" xmlns:x="{MAIN_NS}">"#);
    for (kind, mut r) in records(part)? {
        match kind {
            1084 | 1115 | 1116 => {}
            1083 => {
                let flags = r.u8()?;
                let (start, columns) = (r.u32()?, r.u32()?);
                let (level, height) = (r.u32()?, r.u32()?);
                out += "<slicer";
                out += &text("name", &r.wide()?);
                out += &text("cache", &r.wide()?);
                if flags & 2 != 0 {
                    out += &text("caption", &r.wide()?);
                }
                if start != 0 {
                    out += &attr("startItem", start);
                }
                if columns != 1 {
                    out += &attr("columnCount", columns);
                }
                if flags & 1 == 0 {
                    out += &attr("showCaption", 0);
                }
                if level != 0 {
                    out += &attr("level", level);
                }
                if flags & 4 != 0 {
                    out += &text("style", &r.wide()?);
                }
                out += &flag("lockedPosition", flags & 8 != 0);
                out += &attr("rowHeight", height);
                out += "/>";
            }
            _ => return None,
        }
    }
    Some(out + "</slicers>")
}

/// The parts of a slicer and of a timeline a style gives a look, from the
/// 28th kind of those of a table style on.
pub(super) const SLICER_PARTS: [&str; 8] = [
    "unselectedItemWithData",
    "unselectedItemWithNoData",
    "selectedItemWithData",
    "selectedItemWithNoData",
    "hoveredUnselectedItemWithData",
    "hoveredSelectedItemWithData",
    "hoveredUnselectedItemWithNoData",
    "hoveredSelectedItemWithNoData",
];
pub(super) const TIMELINE_PARTS: [&str; 7] = [
    "selectionLabel",
    "timeLevel",
    "periodLabel1",
    "periodLabel2",
    "selectedTimeBlock",
    "unselectedTimeBlock",
    "selectedTimeBlockSpace",
];

/// The styles of slicers or of timelines: how both formats write them.
pub(super) struct Styles {
    pub version: u8,
    /// The records of a list of looks and of a look in it.
    pub looks: [u16; 3],
    /// Those around what a stylesheet has besides.
    pub around: [u16; 2],
    /// Those of a list of styles, of a style, of its parts and of one.
    pub styles: [u16; 2],
    pub style: [u16; 2],
    pub parts: [u16; 2],
    pub part: u16,
    /// The number of its first kind of part.
    pub first: u32,
    pub names: &'static [&'static str],
    pub prefix: &'static str,
    pub looks_uri: &'static str,
    pub uri: &'static str,
    /// What its elements are called.
    pub word: &'static str,
    pub usual: &'static str,
}

pub(super) const STYLES: [Styles; 2] = [
    Styles {
        version: 2,
        looks: [1172, 1171, 1173],
        around: [1131, 1132],
        styles: [1142, 1143],
        style: [1128, 1129],
        parts: [1144, 1145],
        part: 1130,
        first: 28,
        names: &SLICER_PARTS,
        prefix: "x14",
        looks_uri: "{46F421CA-312F-682f-3DD2-61675219B42D}",
        uri: "{EB79DEF2-80B8-43e5-95BD-54CBDDF9020C}",
        word: "slicerStyle",
        usual: "defaultSlicerStyle",
    },
    Styles {
        version: 3,
        looks: [2103, 2102, 2104],
        around: [2096, 2097],
        styles: [2098, 2099],
        style: [2093, 2094],
        parts: [2100, 2101],
        part: 2095,
        first: 36,
        names: &TIMELINE_PARTS,
        prefix: "x15",
        looks_uri: "{A0A4C193-F2C1-4fcb-8827-314CF55A85BB}",
        uri: "{9260A510-F301-46a8-8635-F512D64BE5F5}",
        word: "timelineStyle",
        usual: "defaultTimelineStyle",
    },
];

/// The `<ext>` elements of a stylesheet for slicers and timelines.
pub(super) fn styles(part: &[u8]) -> String {
    let mut out = String::new();
    for of in &STYLES {
        let mut looks = Vec::new();
        let mut usual = String::new();
        let mut styles = String::new();
        // How many of the two elements of a style are open.
        let mut open = 0;
        let (style, parts) = (of.style, of.parts);
        let end = |open: &mut u8, styles: &mut String, to: u8| {
            while *open > to {
                let end = if *open == 2 { "Elements" } else { "" };
                let _ = write!(styles, "</{}:{}{end}>", of.prefix, of.word);
                *open -= 1;
            }
        };
        for (kind, mut r) in Records(part) {
            let _ = (|| -> Option<()> {
                if kind == of.looks[1] {
                    let look = r.u32().and_then(|_| dxf_xml(r));
                    looks.push(look.unwrap_or_else(|| "<dxf/>".into()));
                } else if kind == of.styles[0] {
                    r.u32()?;
                    usual = text(of.usual, &r.wide()?);
                } else if kind == style[0] {
                    end(&mut open, &mut styles, 0);
                    r.u32()?;
                    let name = text("name", &r.wide()?);
                    let _ = write!(styles, "<{}:{}{name}>", of.prefix, of.word);
                    open = 1;
                } else if kind == style[1] {
                    end(&mut open, &mut styles, 0);
                } else if kind == parts[0] && open == 1 {
                    let _ = write!(styles, "<{}:{}Elements>", of.prefix, of.word);
                    open = 2;
                } else if kind == parts[1] && open == 2 {
                    end(&mut open, &mut styles, 1);
                } else if kind == of.part && open == 2 {
                    r.u32()?;
                    let place = r.u32()?.checked_sub(of.first)?;
                    let name = of.names.get(usize::try_from(place).ok()?)?;
                    let _ = write!(
                        styles,
                        r#"<{}:{}Element type="{name}"{}/>"#,
                        of.prefix,
                        of.word,
                        attr("dxfId", r.u32()?)
                    );
                }
                Some(())
            })();
        }
        end(&mut open, &mut styles, 0);
        let prefix = of.prefix;
        let space = if of.version == 2 { X14 } else { X15 };
        if !looks.is_empty() {
            let _ = write!(
                out,
                r#"<ext uri="{}" xmlns:{prefix}="{space}"><{prefix}:dxfs count="{}">{}</{prefix}:dxfs></ext>"#,
                of.looks_uri,
                looks.len(),
                looks.concat()
            );
        }
        if !usual.is_empty() {
            let _ = write!(
                out,
                r#"<ext uri="{}" xmlns:{prefix}="{space}"><{prefix}:{word}s{usual}>{styles}</{prefix}:{word}s></ext>"#,
                of.uri,
                word = of.word
            );
        }
    }
    out
}
