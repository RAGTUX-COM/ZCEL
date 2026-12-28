//! Slicers, their caches and the styles for them and for timelines as
//! records: the way back from `../slicers.rs`.

use std::collections::{HashMap, HashSet};

use super::super::super::source::{Link, is_set, links, part, whole};
use super::super::super::xml::Node;
use super::super::slicers::{
    CROSS, HIDE_EXT, Kept, NAMED, ORDERS, Part, STYLES, Styles, TABLE_EXT, TABLE_SLICERS, Tables,
};
use super::pivots::{Given, Pivots};
use super::records::{Put, Records};
use super::styles::dxf;
use crate::archive::Archive;
use crate::cells::unescape_excel;

/// The slicers and timelines among `list`, the parts and their types, that
/// are written: those that hang on what is written of `pivots`.
pub(super) fn read(
    archive: &Archive,
    list: &[(String, String)],
    (main, book): (&str, Option<&Node>),
    pivots: &Pivots,
) -> Kept {
    let mut parts = Vec::new();
    for (name, kind) in list {
        let Some(kind) = Part::of(kind) else {
            continue;
        };
        let node = part(archive, name);
        let written = match kind {
            Part::SlicerCache => node.as_ref().and_then(cache).is_some(),
            Part::Slicers => node.as_ref().and_then(slicers).is_some(),
            _ => node.is_some(),
        };
        let xml = archive.read_entry(name).filter(|_| written);
        parts.push((name.clone(), kind, xml.map(|xml| xml.to_string())));
    }
    if parts.is_empty() {
        return Kept::default();
    }
    let mut there = Tables::default();
    for (name, kind) in list {
        if kind.ends_with(".pivotCacheDefinition+xml")
            && pivots.has(name)
            && let Some(cache) = part(archive, name)
        {
            there.cache(&cache);
        }
    }
    let books = links(archive, main);
    let sheets = book.and_then(|book| book.child("sheets")).into_iter();
    let mut read = HashSet::new();
    for sheet in sheets.flat_map(Node::nodes) {
        let target = sheet.get("r:id").and_then(|id| books.get(id));
        let (Some(target), Some(id)) = (target, whole::<u32>(sheet, "sheetId")) else {
            continue;
        };
        if !read.insert(target.target.to_ascii_lowercase()) {
            continue;
        }
        for link in links(archive, &target.target).into_values() {
            if link.kind == "pivotTable"
                && pivots.has(&link.target)
                && let Some(table) = part(archive, &link.target)
            {
                let name = unescape_excel(table.get("name").unwrap_or_default());
                there.tables.insert((id, name.into_owned()));
            }
        }
    }
    Kept::new(parts, &there)
}

/// What newer readers know: the records in `inside` between the marks for
/// Excel 2010, for `version` 2, or 2013.
fn newer(version: u8, out: &mut Records, inside: impl FnOnce(&mut Records)) {
    let mark = if version == 2 { [2, 14] } else { [3, 15] };
    out.put(35, &[mark[0], mark[1], 0, 0]);
    inside(out);
    out.mark(36);
}

/// The records of a workbook or of a sheet that name the parts of slicers
/// and timelines, those `kept` says are written.
pub(super) fn references(
    root: &Node,
    links: &HashMap<String, Link>,
    kept: impl Fn(&str) -> bool,
) -> Records {
    let mut out = Records::default();
    let extensions: Vec<&Node> = root.all("extLst").flat_map(|l| l.all("ext")).collect();
    for named in &NAMED {
        for of_table in [false, true] {
            let uri = if of_table { TABLE_SLICERS } else { named.uri };
            // One list has a name of its own for tables.
            if of_table && named.kind != 1081 {
                continue;
            }
            let ids: Vec<&str> = extensions
                .iter()
                .filter(|e| e.get("uri").is_some_and(|u| u.eq_ignore_ascii_case(uri)))
                .flat_map(|e| e.nodes())
                .flat_map(Node::nodes)
                .filter_map(|item| item.get("r:id"))
                .filter(|id| links.get(*id).is_some_and(|l| kept(&l.target)))
                .collect();
            if ids.is_empty() {
                continue;
            }
            let version = if of_table { 3 } else { named.version };
            newer(version, &mut out, |out| {
                let [list, item] = match named.kind {
                    1072 => [[1070, 1071], [1073, 0]],
                    2076 => [[2075, 0], [0, 0]],
                    2085 => [[2083, 2084], [2086, 0]],
                    1081 => [[1079, 1080], [1082, 0]],
                    _ => [[2087, 2088], [2090, 0]],
                };
                out.mark(list[0]);
                for id in ids {
                    let mut data = Vec::new();
                    data.u32(8);
                    data.u16(id.encode_utf16().count() as u16);
                    data.utf16(id);
                    out.put(named.kind, &data);
                    if item[0] != 0 {
                        out.mark(item[0]);
                    }
                }
                if list[1] != 0 {
                    out.mark(list[1]);
                }
            });
        }
    }
    out
}

/// How items are sorted and which come first.
fn order(given: &mut Given, hides: bool, of_table: bool) -> Option<u8> {
    let sorted = match given.get("sortOrder") {
        None => 1,
        Some(name) => ORDERS.iter().find(|(_, n)| *n == name)?.0,
    };
    let cross = match given.get("crossFilter") {
        // Excel has another number for a table's that are hidden.
        None if hides && of_table => 3,
        None => 1,
        Some(name) => CROSS.iter().position(|n| *n == name)? as u8,
    };
    let lists = u8::from(is_set(given.node, "customListSort", true));
    given.get("customListSort");
    Some(sorted | cross << 2 | lists << 4)
}

/// A cache, `None` for what is not known here.
pub(super) fn cache(root: &Node) -> Option<Vec<u8>> {
    let known = ["pivotTables", "data", "extLst"];
    let known = |n: &Node| known.iter().any(|k| n.is(k));
    if !root.is("slicerCacheDefinition") || !root.nodes().all(known) {
        return None;
    }
    let mut out = Records::default();
    out.mark(1075);
    let mut given = Given::new(root);
    let mut data = Vec::new();
    data.wide(&given.text("name")?);
    data.wide(&given.text("sourceName")?);
    given.done()?;
    out.put(1077, &data);

    let tables = root.child("pivotTables");
    let tables: Vec<&Node> = tables.into_iter().flat_map(Node::nodes).collect();
    let mut data = Vec::new();
    data.u32(tables.len() as u32);
    for table in &tables {
        let mut given = Given::new(table);
        data.u32(given.number("tabId", 0)?);
        data.wide(&given.text("name")?);
        given.done().filter(|()| table.is("pivotTable"))?;
    }
    out.put(1085, &data);

    let extensions: Vec<&Node> = root.all("extLst").flat_map(Node::nodes).collect();
    let is = |ext: &Node, uri: &str| ext.get("uri").is_some_and(|u| u.eq_ignore_ascii_case(uri));
    let hides = extensions.iter().any(|e| is(e, HIDE_EXT));
    if let Some(data) = root.child("data") {
        tabular(data, hides, &mut out)?;
    }
    for ext in &extensions {
        let mut inner = ext.nodes();
        let node = inner.next().filter(|_| inner.next().is_none())?;
        let mut given = Given::new(node);
        let mut data = vec![0; 4];
        if is(ext, TABLE_EXT) {
            data.u32(given.number("column", 0)?);
            data.u32(given.number("tableId", 0)?);
            data.push(order(&mut given, hides, true)?);
            newer(3, &mut out, |out| {
                out.put(2077, &data);
                out.mark(2078);
            });
        } else if is(ext, HIDE_EXT) {
            data.u32(1);
            newer(3, &mut out, |out| out.put(2105, &data));
        } else {
            return None;
        }
        given.done()?;
    }
    out.mark(1078);
    out.mark(1076);
    Some(out.0)
}

/// The items of a field of a PivotTable.
fn tabular(data: &Node, hides: bool, out: &mut Records) -> Option<()> {
    let mut all = data.nodes();
    let node = all.next().filter(|n| n.is("tabular"))?;
    if all.next().is_some() {
        return None;
    }
    let mut given = Given::new(node);
    let mut data = vec![0; 4];
    data.u32(given.number("pivotCacheId", 0)?);
    let missing = u8::from(is_set(node, "showMissing", true)) << 5;
    given.get("showMissing");
    data.push(order(&mut given, hides, false)? | missing);
    given.done()?;
    out.put(1100, &data);
    let mut inner = node.nodes();
    let list = inner.next().filter(|n| n.is("items"))?;
    if inner.next().is_some() {
        return None;
    }
    let mut data = Vec::new();
    data.u32(list.nodes().count() as u32);
    for item in list.nodes() {
        let mut given = Given::new(item);
        data.u32(given.number("x", 0)?);
        let mut flags = 0;
        for (at, name) in ["s", "nd"].into_iter().enumerate() {
            given.get(name);
            flags |= u8::from(is_set(item, name, false)) << at;
        }
        data.push(flags);
        given.done().filter(|()| item.is("i"))?;
    }
    out.put(1102, &data);
    out.mark(1101);
    Some(())
}

/// The slicers of a sheet.
pub(super) fn slicers(root: &Node) -> Option<Vec<u8>> {
    if !root.is("slicers") {
        return None;
    }
    let mut out = Records::default();
    out.mark(1115);
    for node in root.nodes() {
        if !node.is("slicer") || node.nodes().next().is_some() {
            return None;
        }
        let mut given = Given::new(node);
        let mut flags = u8::from(is_set(node, "showCaption", true));
        given.get("showCaption");
        let (caption, style) = (given.text("caption"), given.text("style"));
        flags |= u8::from(caption.is_some()) << 1 | u8::from(style.is_some()) << 2;
        flags |= u8::from(is_set(node, "lockedPosition", false)) << 3;
        given.get("lockedPosition");
        let mut data = vec![flags];
        data.u32(given.number("startItem", 0)?);
        data.u32(given.number("columnCount", 1)?);
        data.u32(given.number("level", 0)?);
        data.u32(given.number("rowHeight", 0)?);
        data.wide(&given.text("name")?);
        data.wide(&given.text("cache")?);
        for text in [caption, style].into_iter().flatten() {
            data.wide(&text);
        }
        given.done()?;
        out.put(1083, &data);
        out.mark(1084);
    }
    out.mark(1116);
    Some(out.0)
}

/// The lists of a stylesheet's extension `uri`.
fn extension<'a>(root: &'a Node, uri: &'a str) -> impl Iterator<Item = &'a Node> {
    root.all("extLst")
        .flat_map(|list| list.all("ext"))
        .filter(move |e| e.get("uri").is_some_and(|u| u.eq_ignore_ascii_case(uri)))
        .flat_map(Node::nodes)
}

fn styles_of<'a>(root: &'a Node, of: &'a Styles) -> impl Iterator<Item = &'a Node> {
    extension(root, of.uri).flat_map(Node::nodes)
}

/// The looks and styles of slicers and timelines.
pub(super) fn styles(root: &Node, out: &mut Records) {
    for of in &STYLES {
        let looks: Vec<&Node> = extension(root, of.looks_uri)
            .flat_map(Node::nodes)
            .collect();
        if !looks.is_empty() {
            newer(of.version, out, |out| {
                let mut data = vec![0; 4];
                data.u32(looks.len() as u32);
                out.put(of.looks[0], &data);
                for look in &looks {
                    let mut data = vec![0; 4];
                    data.extend(dxf(look));
                    out.put(of.looks[1], &data);
                }
                out.mark(of.looks[2]);
            });
        }
        let Some(usual) = extension(root, of.uri).find_map(|list| list.get(of.usual)) else {
            continue;
        };
        newer(of.version, out, |out| {
            out.mark(of.around[0]);
            let mut data = vec![0; 4];
            data.wide(&unescape_excel(usual));
            out.put(of.styles[0], &data);
            for style in styles_of(root, of) {
                let mut data = vec![0; 4];
                data.wide(&unescape_excel(style.get("name").unwrap_or_default()));
                out.put(of.style[0], &data);
                out.mark(of.parts[0]);
                for part in style.nodes().flat_map(Node::nodes) {
                    let place = part
                        .get("type")
                        .and_then(|kind| of.names.iter().position(|name| *name == kind));
                    let (Some(place), Some(look)) = (place, whole::<u32>(part, "dxfId")) else {
                        continue;
                    };
                    let mut data = vec![0; 4];
                    data.u32(of.first + place as u32);
                    data.u32(look);
                    out.put(of.part, &data);
                }
                out.mark(of.parts[1]);
                out.mark(of.style[1]);
            }
            out.mark(of.styles[1]);
            out.mark(of.around[1]);
        });
    }
}
