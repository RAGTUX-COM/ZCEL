//! Workbooks saved as .xlsb: the .xlsx package zcel would save, with its
//! own parts written as records. It is the way back from `xlsb.rs`, and
//! says things as Excel 365 does when it saves one.
//!
//! Drawings, charts, themes, pictures and macros are the same parts in
//! both formats and are copied. The rows of a sheet are read as a stream
//! and written as they come, so a large workbook is never there a second
//! time.

mod classes;
mod connections;
pub(in crate::binary) mod pivots;
pub(in crate::binary) mod records;
mod rules;
mod sheet;
mod slicers;
mod sorts;
pub(in crate::binary) mod styles;
pub(in crate::binary) mod tokens;
mod views;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{BufRead, Cursor, Write as _};

use super::super::model::{DECLARATION, attr};
use super::super::source::{
    Link, Lost, Written, failed, is_set, links, number, part, rich_values, root, whole,
};
use super::super::xml::{Item, Node, Pull};
use super::slicers::{Kept, Part, parsed};
use super::{BINARY, DAYS_TO_1904, XML, relationships_of};
use crate::Error;
use crate::archive::Archive;
use crate::cells::unescape_excel;
use crate::package::Doc;
use connections::{Connections, is_query};
use pivots::Pivots;
use records::{Put, Records};
use sheet::{hash, password};
use styles::Fonts;
use tokens::{Links, OtherBook, Place, Table, older_reference};

type Zip = zip::ZipWriter<Cursor<Vec<u8>>>;

const SOME_FORMULAS: &str = "some formulas, whose cells become plain values";
const SOME_RULES: &str = "some conditional formats";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// What becomes of a part.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Becomes {
    /// Records, of this kind.
    Binary(&'static str),
    /// What it is.
    Same,
    Nothing,
}

/// What becomes of a part whose type is `kind`.
fn becomes(kind: &str) -> Becomes {
    if kind.ends_with(".main+xml") {
        return Becomes::Binary("main");
    }
    if let Some(name) = kind
        .strip_prefix(XML)
        .and_then(|name| name.strip_suffix("+xml"))
    {
        let known = [
            "worksheet",
            "chartsheet",
            "styles",
            "sharedStrings",
            "comments",
            "table",
            "externalLink",
            "pivotTable",
            "pivotCacheDefinition",
            "pivotCacheRecords",
            "connections",
            "queryTable",
        ];
        return match known.iter().find(|k| **k == name) {
            Some(known) => Becomes::Binary(known),
            None => Becomes::Nothing,
        };
    }
    // Timelines are the same in both formats.
    match Part::of(kind) {
        Some(Part::SlicerCache) => return Becomes::Binary("slicerCache"),
        Some(Part::Slicers) => return Becomes::Binary("slicer"),
        Some(Part::TimelineCache | Part::Timelines) => return Becomes::Same,
        None => {}
    }
    // What Excel has records for that are not written here, and the forms'
    // controls, which .xlsb has in the drawing with the notes' boxes.
    let left_out = [
        "controlproperties",
        "rdrichvalue",
        "richvalue",
        "rdarray",
        "rdsupportingproperty",
        "richstyles",
        "macrosheet",
        "intlmacrosheet",
    ];
    let name = kind.rsplit(['.', '/']).next().unwrap_or(kind);
    let name = name.to_ascii_lowercase();
    if left_out.iter().any(|l| name.starts_with(l)) {
        Becomes::Nothing
    } else {
        Becomes::Same
    }
}

/// The parts of the package: each with its type and what becomes of it.
struct Parts {
    list: Vec<(String, String, Becomes)>,
    /// Their names in the new package, by those in lower case.
    renamed: HashMap<String, String>,
    pivots: Pivots,
    slicers: Kept,
    connections: Connections,
}

impl Parts {
    fn read(archive: &Archive) -> Self {
        let types = part(archive, "[Content_Types].xml").unwrap_or_default();
        let by = |list: &str, name: &str| -> HashMap<String, String> {
            types
                .all(list)
                .filter_map(|t| {
                    let name = t.get(name)?.trim_start_matches('/').to_ascii_lowercase();
                    Some((name, t.get("ContentType")?.to_owned()))
                })
                .collect()
        };
        let usual = by("Default", "Extension");
        let own = by("Override", "PartName");
        let mut kinds = Vec::new();
        for name in archive.names() {
            let lower = name.to_ascii_lowercase();
            if name.ends_with('/') || lower.ends_with(".rels") || lower == "[content_types].xml" {
                continue;
            }
            let kind = own.get(&lower).or_else(|| {
                let (_, extension) = lower.rsplit_once('.')?;
                usual.get(extension)
            });
            if let Some(kind) = kind.cloned() {
                kinds.push((name, kind));
            }
        }
        let main = kinds
            .iter()
            .find(|(_, k)| becomes(k) == Becomes::Binary("main"));
        let main_name = main.map(|(name, _)| name.clone());
        let main = main_name.as_deref().and_then(|name| part(archive, name));
        let later = main
            .as_ref()
            .and_then(|root| root.child("workbookPr"))
            .is_some_and(|node| is_set(node, "date1904", false));
        let from = if later { DAYS_TO_1904 } else { 0. };
        let connections = Connections::read(archive, &kinds);
        let pivots = Pivots::read(archive, &kinds, from, &connections.ids);
        let book = main_name.as_deref().unwrap_or_default();
        let slicers = slicers::read(archive, &kinds, (book, main.as_ref()), &pivots);
        let mut list = Vec::new();
        let mut renamed = HashMap::new();
        for (name, kind) in kinds {
            let becomes = becomes(&kind);
            let new = match becomes {
                Becomes::Nothing => continue,
                _ if Part::of(&kind).is_some() && !slicers.has(&name) => continue,
                // A table or a cache that cannot be written whole.
                Becomes::Binary(binary) if binary.starts_with("pivot") && !pivots.has(&name) => {
                    continue;
                }
                Becomes::Binary("connections" | "queryTable") if !connections.has(&name) => {
                    continue;
                }
                Becomes::Same => name.clone(),
                Becomes::Binary(_) => {
                    let stem = name
                        .rsplit_once('.')
                        .map_or(name.as_str(), |(stem, _)| stem);
                    format!("{stem}.bin")
                }
            };
            renamed.insert(name.to_ascii_lowercase(), new);
            list.push((name, kind, becomes));
        }
        let mut out = Self {
            list,
            renamed,
            pivots,
            slicers,
            connections,
        };
        out.leave_out_orphans(archive);
        out
    }

    /// Leaves out the parts that only parts left out name: the pictures in
    /// cells would stay in the file, where nobody finds them.
    fn leave_out_orphans(&mut self, archive: &Archive) {
        let reached = |all: bool| {
            let mut reached: HashSet<String> = HashSet::new();
            let mut next = vec![String::new()];
            while let Some(part) = next.pop() {
                for link in links(archive, &part).into_values().filter(|l| !l.external) {
                    let target = link.target.to_ascii_lowercase();
                    if (all || self.renamed.contains_key(&target)) && reached.insert(target) {
                        next.push(link.target);
                    }
                }
            }
            reached
        };
        let (before, now) = (reached(true), reached(false));
        self.list.retain(|(name, ..)| {
            let name = name.to_ascii_lowercase();
            let stays = now.contains(&name) || !before.contains(&name);
            if !stays {
                self.renamed.remove(&name);
            }
            stays
        });
    }

    fn renamed(&self, name: &str) -> Option<&str> {
        self.renamed
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// The relationships of the part `old`, without those to what is left
    /// out.
    fn relationships(&self, archive: &Archive, old: &str) -> Option<String> {
        let mut out = String::new();
        let mut links: Vec<_> = links(archive, old).into_iter().collect();
        links.sort_by(|a, b| a.0.cmp(&b.0));
        for (id, link) in links {
            let (target, mode) = if link.external {
                (link.target, r#" TargetMode="External""#)
            } else {
                match self.renamed(&link.target) {
                    Some(new) => (format!("/{new}"), ""),
                    // A shape's link to a place in the workbook is to no
                    // part.
                    None => match link.target.split_once('#') {
                        Some((_, place)) => (format!("#{place}"), ""),
                        None => continue,
                    },
                }
            };
            let _ = write!(
                out,
                "<Relationship{}{}{}{mode}/>",
                attr("Id", id),
                attr("Type", link.whole),
                attr("Target", target)
            );
        }
        (!out.is_empty()).then(|| relationships(&out))
    }
}

fn relationships(list: &str) -> String {
    format!(r#"{DECLARATION}<Relationships xmlns="{RELATIONSHIPS}">{list}</Relationships>"#)
}

/// What is known while the parts are written.
struct Writer<'a> {
    archive: &'a Archive,
    links: Links,
    fonts: Fonts,
    /// The looks of conditional formats, by number.
    looks: Vec<Node>,
    lost: Lost,
    /// A cell says that its formula's results spill.
    dynamic: bool,
    /// The shared strings, read when there are arrays or data tables.
    texts: Option<Vec<String>>,
    /// The number each sheet has, by its place.
    numbers: Vec<u32>,
}

/// A name of the workbook's own.
struct Name {
    name: String,
    /// The place of its sheet among those written.
    sheet: Option<usize>,
    formula: String,
    hidden: bool,
    comment: Option<String>,
    /// The bits of its record for what else is said of it.
    flags: u32,
    /// For a macro, the key that runs it, and its texts.
    macro_of: Option<(u8, [Option<String>; 4])>,
}

/// The .xlsb file that says what the .xlsx package `package` does.
pub(crate) fn write(package: Vec<u8>) -> Result<Written, Error> {
    let archive = Archive::from_bytes(package)?;
    let parts = Parts::read(&archive);
    let main = parts
        .list
        .iter()
        .find(|(_, _, b)| *b == Becomes::Binary("main"))
        .map(|(name, ..)| name.clone())
        .ok_or_else(|| Error::Corrupt("it holds no workbook".into()))?;
    let workbook = part(&archive, &main).unwrap_or_default();
    let book_links = links(&archive, &main);
    let mut lost = Lost::default();
    unsaid(&archive, &mut lost);
    parts.pivots.lost(&mut lost);
    if parts.connections.lost {
        lost.add("data connections");
    }
    if parts.slicers.lost_slicers {
        lost.add("slicers");
    }
    if parts.slicers.lost_timelines {
        lost.add("timelines");
    }

    // The sheets, and each one's place among those written by its place in
    // the workbook.
    let mut sheets: Vec<(&Node, String)> = Vec::new();
    let mut places: Vec<Option<usize>> = Vec::new();
    for node in workbook.child("sheets").into_iter().flat_map(Node::nodes) {
        let link = node.get("r:id").and_then(|id| book_links.get(id));
        let target = link.map(|l| l.target.clone());
        let Some(target) = target.filter(|t| parts.renamed(t).is_some()) else {
            lost.add("sheets of macros and dialogs");
            places.push(None);
            continue;
        };
        places.push(Some(sheets.len()));
        sheets.push((node, target));
    }
    if sheets.is_empty() {
        return Err(Error::NoWorksheet);
    }

    let styles = part(&archive, "xl/styles.xml").unwrap_or_default();
    let mut writer = Writer {
        archive: &archive,
        links: Links::default(),
        fonts: Fonts::new(&styles),
        looks: styles
            .child("dxfs")
            .into_iter()
            .flat_map(Node::nodes)
            .cloned()
            .collect(),
        lost,
        dynamic: false,
        texts: None,
        numbers: sheets
            .iter()
            .map(|(node, _)| whole(node, "sheetId").unwrap_or(1))
            .collect(),
    };
    writer.links.sheets = sheets
        .iter()
        .map(|(node, _)| unescape_excel(node.get("name").unwrap_or_default()).into_owned())
        .collect();
    let mut places_of: HashMap<String, usize> = HashMap::new();
    for (place, (_, part)) in sheets.iter().enumerate() {
        places_of.insert(part.to_ascii_lowercase(), place);
        writer.tables(part, place);
    }
    let books = writer.books(&workbook, &main);
    let names = writer.names(&workbook, &places);
    archive.check()?;

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let packed = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut kinds = String::new();
    let mut kind_of = |name: &str, kind: &str| {
        let _ = write!(
            kinds,
            "<Override{}{}/>",
            attr("PartName", format!("/{name}")),
            attr("ContentType", kind)
        );
    };
    let mut last = Vec::new();
    for (name, kind, becomes) in &parts.list {
        let new = parts.renamed(name).unwrap_or(name);
        let binary = match becomes {
            Becomes::Binary(binary) => *binary,
            _ => "",
        };
        match binary {
            "" => kind_of(new, kind),
            "main" => {}
            binary => kind_of(new, &format!("{BINARY}{binary}")),
        }
        // Those are known only after the rest.
        if matches!(binary, "main" | "styles") {
            last.push((new.to_owned(), binary, name));
            continue;
        }
        zip.start_file(new, packed).map_err(failed)?;
        match binary {
            "" => match parts.slicers.parts.get(&name.to_ascii_lowercase()) {
                Some(timelines) => zip.write_all(timelines.as_bytes())?,
                None => copy(&archive, name, kind, &parts, &mut zip)?,
            },
            "slicer" | "slicerCache" => {
                let xml = parts.slicers.parts.get(&name.to_ascii_lowercase());
                let root = xml.and_then(|xml| parsed(xml)).unwrap_or_default();
                let data = if binary == "slicer" {
                    slicers::slicers(&root)
                } else {
                    slicers::cache(&root)
                };
                zip.write_all(&data.unwrap_or_default())?;
            }
            pivot if pivot.starts_with("pivot") => {
                let part = parts.pivots.parts.get(&name.to_ascii_lowercase());
                zip.write_all(part.map_or(&[], Vec::as_slice))?;
            }
            "connections" => {
                let (data, asks) = parts.connections.records(&mut writer.links);
                if asks {
                    writer.lost.add("some parameters of data connections");
                }
                zip.write_all(&data)?;
            }
            "queryTable" => zip.write_all(parts.connections.query(name))?,
            "worksheet" => {
                let place = places_of.get(&name.to_ascii_lowercase());
                writer.sheet(name, place.copied().unwrap_or(0), &parts.slicers, &mut zip)?;
            }
            "sharedStrings" => writer.strings(name, &mut zip)?,
            binary => {
                let root = part(&archive, name).unwrap_or_default();
                let data = match binary {
                    "chartsheet" => {
                        let place = places_of.get(&name.to_ascii_lowercase());
                        writer.chart_sheet(&root, place.copied().unwrap_or(0))
                    }
                    "comments" => writer.comments(&root),
                    "table" => {
                        let place = root
                            .get("displayName")
                            .and_then(|n| writer.links.tables.get(&n.to_lowercase()))
                            .map_or(0, |t| t.sheet);
                        let mut all = links(&archive, name).into_values();
                        let query = is_query(&root)
                            && all.any(|l| {
                                l.kind == "queryTable" && parts.connections.has(&l.target)
                            });
                        writer.table(&root, place, query)
                    }
                    _ => other_book(&root),
                };
                zip.write_all(&data)?;
            }
        }
        drop(zip.flush());
        if let Some(rels) = parts.relationships(&archive, name) {
            zip.start_file(relationships_of(new), packed)
                .map_err(failed)?;
            zip.write_all(rels.as_bytes())?;
        }
    }
    let mut end = caches(&workbook, &book_links, &parts.pivots);
    let kept = |part: &str| parts.slicers.has(part);
    let named = slicers::references(&workbook, &book_links, kept);
    end.0.extend(named.0);
    let book = writer.workbook(&workbook, &sheets, &places, &books, names, &end);
    for (new, binary, old) in last {
        let is_main = binary == "main";
        let data = if is_main {
            &book
        } else {
            &styles::styles(&styles, &writer.fonts)
        };
        zip.start_file(new.as_str(), packed).map_err(failed)?;
        zip.write_all(data)?;
        let mut rels = parts.relationships(&archive, old).unwrap_or_default();
        if is_main && writer.dynamic {
            let entry = r#"<Relationship Id="rIdMetadata" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata" Target="/xl/metadata.bin"/></Relationships>"#;
            rels = rels.replace("</Relationships>", entry);
        }
        if !rels.is_empty() {
            zip.start_file(relationships_of(&new), packed)
                .map_err(failed)?;
            zip.write_all(rels.as_bytes())?;
        }
    }
    if writer.dynamic {
        kind_of("xl/metadata.bin", &format!("{BINARY}sheetMetadata"));
        zip.start_file("xl/metadata.bin", packed).map_err(failed)?;
        zip.write_all(&metadata())?;
    }
    zip.start_file("_rels/.rels", packed).map_err(failed)?;
    let root = parts.relationships(&archive, "").unwrap_or_default();
    zip.write_all(root.as_bytes())?;
    zip.start_file("[Content_Types].xml", packed)
        .map_err(failed)?;
    write!(
        zip,
        r#"{DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="bin" ContentType="{BINARY}sheet.binary.macroEnabled.main"/><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{kinds}</Types>"#
    )?;
    archive.check()?;
    Ok(Written {
        bytes: zip.finish().map_err(failed)?.into_inner(),
        lost: writer.lost.0,
    })
}

/// What is in the workbook's parts that is not written.
fn unsaid(archive: &Archive, lost: &mut Lost) {
    rich_values(archive, lost);
    let names = archive.names();
    for (start, what) in [
        ("xl/macrosheets/", "sheets of macros and dialogs"),
        ("xl/dialogsheets/", "sheets of macros and dialogs"),
        ("xl/activeX/", "ActiveX controls"),
    ] {
        if names.iter().any(|n| n.starts_with(start)) {
            lost.add(what);
        }
    }
}

/// Which PivotTables' caches the workbook has.
fn caches(root: &Node, links: &HashMap<String, Link>, pivots: &Pivots) -> Records {
    let mut out = Records::default();
    let list = root.child("pivotCaches").into_iter();
    let list: Vec<_> = list
        .flat_map(|list| list.all("pivotCache"))
        .filter_map(|cache| Some((whole::<u32>(cache, "cacheId")?, cache.get("r:id")?)))
        .filter(|(_, relation)| links.get(*relation).is_some_and(|l| pivots.has(&l.target)))
        .collect();
    if list.is_empty() {
        return out;
    }
    out.mark(384);
    for (id, relation) in list {
        let mut data = Vec::new();
        data.u32(id);
        data.wide(relation);
        out.put(386, &data);
        out.mark(387);
    }
    out.mark(385);
    out
}

/// Copies a part, without what stands for things that are left out.
fn copy(
    archive: &Archive,
    name: &str,
    kind: &str,
    parts: &Parts,
    zip: &mut Zip,
) -> Result<(), Error> {
    let drawing = kind.ends_with(".drawing+xml");
    if drawing || kind.ends_with(".chart+xml") {
        if let Some(xml) = archive.read_entry(name)
            && let Some(mut doc) = Doc::parse(&xml)
        {
            let before = doc.children.len();
            doc.children.retain(|child| {
                if drawing {
                    // Slicers and timelines that are left out, and the forms' controls, which
                    // the drawing beside this one holds.
                    !parts.slicers.is_gone(&child.xml)
                        && !(child.name.ends_with("AlternateContent")
                            && child.xml.contains(r#"spid="_x0000_s"#))
                } else {
                    // The table a chart is of, when that is left out.
                    !child.name.ends_with(":pivotSource")
                        || pivots_of(&child.xml).any(|name| parts.pivots.has_table(&name))
                }
            });
            let xml = if doc.children.len() < before {
                doc.to_xml()
            } else {
                xml.to_string()
            };
            zip.write_all(xml.as_bytes())?;
        }
        return Ok(());
    }
    let copied = archive.stream(name, |r| std::io::copy(r, zip));
    copied.transpose()?;
    Ok(())
}

/// What the PivotTable a chart's `pivotSource` names may be called: the
/// name is what follows a `!`, and may have others itself.
fn pivots_of(source: &str) -> impl Iterator<Item = String> {
    let source = root(Pull::new(source.as_bytes()).all()).unwrap_or_default();
    let name = source.nodes().find(|n| n.tag.name.ends_with(":name"));
    let name = name.map(Node::text).unwrap_or_default();
    // No table's name has more than Excel's 255 letters.
    let from = name.char_indices().rev().take(256);
    let from: Vec<usize> = from.filter(|(_, c)| *c == '!').map(|(at, _)| at).collect();
    from.into_iter().map(move |at| name[at + 1..].to_owned())
}

/// The metadata that says a cell's formula spills.
fn metadata() -> Vec<u8> {
    // The type, that what it says goes with a copied cell, and more.
    const KIND: [u8; 8] = [0xB0, 0xC0, 0x6A, 0xD8, 0xC0, 0xD4, 0x01, 0x00];
    let mut out = Records::default();
    let numbers = |list: &[u32]| -> Vec<u8> { list.iter().flat_map(|n| n.to_le_bytes()).collect() };
    let mut kind = KIND.to_vec();
    kind.wide("XLDAPR");
    let mut future = numbers(&[1]);
    future.wide("XLDAPR");
    out.mark(332);
    out.put(334, &numbers(&[1]));
    out.put(335, &kind);
    out.mark(336);
    out.put(339, &future);
    out.mark(52);
    out.put(35, &[2, 0, 2, 0]);
    out.mark(4096);
    out.put(4097, &[1, 0]);
    out.mark(36);
    out.mark(53);
    out.mark(340);
    out.put(337, &numbers(&[1, 1]));
    out.put(51, &numbers(&[1, 1, 0]));
    out.mark(338);
    out.mark(333);
    out.0
}

/// Another workbook: its sheets, its names and the values last read.
fn other_book(root: &Node) -> Vec<u8> {
    let mut out = Records::default();
    let nothing = Node::default();
    let book = root.child("externalBook").unwrap_or(&nothing);
    let mut data = Vec::new();
    data.u16(0);
    data.wide(book.get("r:id").unwrap_or_default());
    data.wide_or_none(None);
    out.put(360, &data);
    let list = |name: &str| book.child(name).into_iter().flat_map(Node::nodes);
    let sheets: Vec<String> = list("sheetNames")
        .filter_map(|s| s.get("val").map(|v| unescape_excel(v).into_owned()))
        .collect();
    let mut data = Vec::new();
    data.u32(sheets.len() as u32);
    for sheet in &sheets {
        data.wide(sheet);
    }
    out.put(359, &data);
    for name in list("definedNames") {
        let mut data = Vec::new();
        data.wide(&unescape_excel(name.get("name").unwrap_or_default()));
        out.put(577, &data);
        // Excel refuses the file without what the name refers to.
        let tokens = older_reference(
            &unescape_excel(name.get("refersTo").unwrap_or_default()),
            &sheets,
        );
        let mut data = Vec::new();
        data.u32(tokens.len() as u32);
        data.extend(tokens);
        out.put(585, &data);
        let mut data = vec![0x40, 0];
        data.u32(whole::<u32>(name, "sheetId").map_or(0, |id| id.saturating_add(1)));
        data.push(0);
        out.put(586, &data);
        out.mark(587);
    }
    for sheet in list("sheetDataSet") {
        let mut data = Vec::new();
        data.u32(whole(sheet, "sheetId").unwrap_or(0));
        data.push(u8::from(is_set(sheet, "refreshError", false)));
        out.put(363, &data);
        for row in sheet.all("row") {
            let at = whole::<u32>(row, "r").unwrap_or(1).saturating_sub(1);
            out.put(366, &at.to_le_bytes());
            for cell in row.all("cell") {
                let Some(at) = cell
                    .get("r")
                    .and_then(|r| r.parse::<zcel_core::CellRef>().ok())
                else {
                    continue;
                };
                let text = cell.child("v").map(Node::text).unwrap_or_default();
                let mut data = Vec::new();
                data.u32(at.col);
                let kind = match cell.get("t").unwrap_or("n") {
                    "b" => {
                        data.push(u8::from(text.trim() == "1"));
                        369
                    }
                    "e" => {
                        let code = tokens::ERRORS.iter().find(|(n, _)| *n == text.trim());
                        data.push(code.map_or(0x0F, |(_, code)| *code));
                        370
                    }
                    "n" => {
                        data.f64(text.trim().parse().unwrap_or(0.));
                        368
                    }
                    _ => {
                        data.wide(&unescape_excel(&text));
                        371
                    }
                };
                out.put(kind, &data);
            }
        }
        out.mark(364);
    }
    out.mark(588);
    out.0
}

impl Writer<'_> {
    /// The tables of the sheet `sheet`, for the formulas that name them.
    fn tables(&mut self, sheet: &str, place: usize) {
        let links = links(self.archive, sheet);
        for link in links.values().filter(|l| l.kind == "table") {
            let Some(root) = part(self.archive, &link.target) else {
                continue;
            };
            let name = root.get("displayName").or(root.get("name"));
            let columns = root.child("tableColumns").into_iter();
            let table = Table {
                id: whole(&root, "id").unwrap_or(0),
                sheet: place,
                columns: columns
                    .flat_map(|c| c.all("tableColumn"))
                    .map(|c| unescape_excel(c.get("name").unwrap_or_default()).into_owned())
                    .collect(),
            };
            let name = unescape_excel(name.unwrap_or_default()).to_lowercase();
            self.links.tables.insert(name, table);
        }
    }

    /// The other workbooks formulas refer to, by their relationships.
    fn books(&mut self, workbook: &Node, main: &str) -> Vec<String> {
        let links = links(self.archive, main);
        let mut out = Vec::new();
        for node in workbook
            .child("externalReferences")
            .into_iter()
            .flat_map(Node::nodes)
        {
            let id = node.get("r:id").unwrap_or_default();
            let root = links.get(id).and_then(|l| part(self.archive, &l.target));
            let mut book = OtherBook::default();
            match root.as_ref().and_then(|r| r.child("externalBook")) {
                Some(root) => {
                    let list = |list: &str, name: &'static str| {
                        root.child(list)
                            .into_iter()
                            .flat_map(Node::nodes)
                            .filter_map(move |s| Some(unescape_excel(s.get(name)?).into_owned()))
                            .collect::<Vec<_>>()
                    };
                    book.sheets = list("sheetNames", "val");
                    book.names = list("definedNames", "name");
                }
                None => {
                    self.lost.add("links to other programs");
                    book.gone = true;
                }
            }
            self.links.books.push(book);
            out.push(id.to_owned());
        }
        out
    }

    fn names(&mut self, workbook: &Node, places: &[Option<usize>]) -> Vec<Name> {
        let mut out = Vec::new();
        for node in workbook
            .child("definedNames")
            .into_iter()
            .flat_map(Node::nodes)
        {
            let sheet = match whole::<usize>(node, "localSheetId") {
                Some(id) => match places.get(id).copied().flatten() {
                    Some(place) => Some(place),
                    None => continue,
                },
                None => None,
            };
            let name = unescape_excel(node.get("name").unwrap_or_default()).into_owned();
            self.links.add_name(&name, sheet);
            let text = |of: &str| node.get(of).map(|t| unescape_excel(t).into_owned());
            let is = |of: &str| is_set(node, of, false);
            let mut flags = u32::from(is("publishToServer")) << 15;
            flags |= u32::from(is("workbookParameter")) << 16;
            // Excel says the rest only of macros.
            let macro_of = is("xlm").then(|| {
                flags |= u32::from(is("function")) << 1 | u32::from(is("vbProcedure")) << 2 | 8;
                let key = node.get("shortcutKey").and_then(|k| k.bytes().next());
                let texts = ["customMenu", "description", "help", "statusBar"].map(text);
                (key.unwrap_or(0), texts)
            });
            out.push(Name {
                name,
                sheet,
                formula: unescape_excel(&node.text()).into_owned(),
                hidden: is_set(node, "hidden", false),
                comment: text("comment"),
                flags,
                macro_of,
            });
        }
        out
    }

    /// Reads the shared strings for a sheet with arrays, whose cells have
    /// their text beside their formula. Parts are read one at a time, so it
    /// is done before the sheet is.
    fn read_texts(&mut self, sheet: &str) {
        let has_arrays = |r: &mut dyn BufRead| {
            let mut tag = Vec::new();
            loop {
                tag.clear();
                match r.read_until(b'>', &mut tag) {
                    Ok(0) | Err(_) => return false,
                    Ok(_) if tag.windows(9).any(|w| w == b"t=\"array\"") => return true,
                    Ok(_) if tag.windows(13).any(|w| w == b"t=\"dataTable\"") => return true,
                    Ok(_) => {}
                }
            }
        };
        if self.texts.is_some() || self.archive.stream(sheet, has_arrays) != Some(true) {
            return;
        }
        let read = |r: &mut dyn BufRead| {
            let (mut pull, mut out) = (Pull::new(r), Vec::new());
            loop {
                match pull.next() {
                    Item::Open(tag) if tag.name == "sst" => {}
                    Item::Open(tag) if tag.name == "si" => {
                        pull.refill();
                        let node = pull.node(tag);
                        out.push(styles::words(&node));
                    }
                    Item::Open(_) => pull.skip(),
                    Item::Over => return out,
                    _ => {}
                }
            }
        };
        let texts = self.archive.stream("xl/sharedStrings.xml", read);
        self.texts = Some(texts.unwrap_or_default());
    }

    /// The shared string at `place`, once they are read.
    fn text(&self, place: usize) -> &str {
        let texts = self.texts.as_deref().unwrap_or_default();
        texts.get(place).map_or("", String::as_str)
    }

    fn strings(&mut self, name: &str, zip: &mut Zip) -> Result<(), Error> {
        let archive = self.archive;
        let count = archive.stream(name, |r| {
            let (mut count, mut piece) = (0_u32, Vec::new());
            while matches!(r.read_until(b'<', &mut piece), Ok(n) if n > 0) {
                let next = r.fill_buf().unwrap_or_default();
                // A tag cut by the end of the buffer is read to its end.
                if next.len() < 3 {
                    piece.clear();
                    let _ = r.read_until(b'>', &mut piece);
                    count += u32::from(
                        piece.starts_with(b"si>")
                            || piece.starts_with(b"si/")
                            || piece.starts_with(b"si "),
                    );
                } else {
                    count +=
                        u32::from(next.starts_with(b"si") && matches!(next[2], b'>' | b'/' | b' '));
                }
                piece.clear();
            }
            count
        });
        let count = count.unwrap_or(0);
        let mut out = Records::default();
        let written = archive.stream(name, |r| -> Result<(), Error> {
            let mut pull = Pull::new(r);
            loop {
                match pull.next() {
                    Item::Open(tag) if tag.name == "sst" => {
                        let used = tag.get("count").and_then(|c| c.parse::<u32>().ok());
                        let mut data = Vec::new();
                        data.u32(used.unwrap_or(count).max(count));
                        data.u32(count);
                        out.put(159, &data);
                    }
                    Item::Open(tag) if tag.name == "si" => {
                        pull.refill();
                        let node = pull.node(tag);
                        out.put(19, &self.fonts.rich(&node, false, &mut self.lost));
                        if out.0.len() > 1 << 20 {
                            zip.write_all(&out.0)?;
                            out.0.clear();
                        }
                    }
                    Item::Open(_) => pull.skip(),
                    Item::Over => break,
                    _ => {}
                }
            }
            out.mark(160);
            zip.write_all(&out.0)?;
            Ok(())
        });
        written.transpose()?;
        Ok(())
    }

    fn comments(&mut self, root: &Node) -> Vec<u8> {
        let mut out = Records::default();
        out.mark(628);
        out.mark(630);
        for author in root.child("authors").into_iter().flat_map(Node::nodes) {
            let mut data = Vec::new();
            data.wide(&unescape_excel(&author.text()));
            out.put(632, &data);
        }
        out.mark(631);
        out.mark(633);
        for note in root.child("commentList").into_iter().flat_map(Node::nodes) {
            let Some(cells) = note.get("ref").and_then(super::super::source::rect) else {
                continue;
            };
            let mut data = Vec::new();
            data.u32(whole(note, "authorId").unwrap_or(0));
            data.range(cells);
            data.extend([0; 16]);
            out.put(635, &data);
            if let Some(text) = note.child("text") {
                out.put(637, &self.fonts.rich(text, true, &mut self.lost));
            }
            out.mark(636);
        }
        out.mark(634);
        out.mark(629);
        out.0
    }

    /// A table; `query` when it shows what one gives.
    fn table(&mut self, root: &Node, sheet: usize, query: bool) -> Vec<u8> {
        let mut out = Records::default();
        let cells = root
            .get("ref")
            .and_then(super::super::source::rect)
            .unwrap_or_default();
        let text = |node: &Node, name: &str| node.get(name).map(|t| unescape_excel(t).into_owned());
        let look = |node: &Node, name: &str| whole::<u32>(node, name).unwrap_or(u32::MAX);
        let mut data = Vec::new();
        data.range(cells);
        data.u32(if query { 3 } else { 0 });
        data.u32(whole(root, "id").unwrap_or(0));
        data.u32(whole(root, "headerRowCount").unwrap_or(1));
        data.u32(whole(root, "totalsRowCount").unwrap_or(0));
        data.u32(u32::from(is_set(root, "totalsRowShown", true)));
        for name in [
            "headerRowDxfId",
            "dataDxfId",
            "totalsRowDxfId",
            "headerRowBorderDxfId",
            "tableBorderDxfId",
            "totalsRowBorderDxfId",
        ] {
            data.u32(look(root, name));
        }
        data.u32(0);
        let shown = text(root, "displayName");
        data.wide_or_none(text(root, "name").or_else(|| shown.clone()).as_deref());
        data.wide_or_none(shown.as_deref());
        data.wide(&text(root, "comment").unwrap_or_default());
        for name in ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"] {
            data.wide_or_none(text(root, name).as_deref());
        }
        out.put(343, &data);
        if let Some(node) = root.child("autoFilter") {
            rules::filter(node, &mut out, &mut self.lost);
        }
        rules::remembered(root, &mut out, &mut self.lost);
        let list = root.child("tableColumns").into_iter();
        let columns: Vec<&Node> = list.flat_map(|c| c.all("tableColumn")).collect();
        out.put(345, &(columns.len() as u32).to_le_bytes());
        for column in columns {
            let functions = [
                "none",
                "average",
                "count",
                "countNums",
                "max",
                "min",
                "sum",
                "stdDev",
                "var",
                "custom",
            ];
            let function = column.get("totalsRowFunction").unwrap_or("none");
            let function = functions.iter().position(|f| *f == function);
            let mut data = Vec::new();
            data.u32(whole(column, "id").unwrap_or(0));
            data.u32(function.unwrap_or(0) as u32);
            for name in ["headerRowDxfId", "dataDxfId", "totalsRowDxfId"] {
                data.u32(look(column, name));
            }
            let field = whole(column, "queryTableFieldId").filter(|_| query);
            data.u32(field.unwrap_or(0));
            let unique = text(column, "uniqueName").filter(|_| field.is_some());
            data.wide_or_none(unique.as_deref());
            data.wide(&text(column, "name").unwrap_or_default());
            data.wide_or_none(text(column, "totalsRowLabel").as_deref());
            for name in ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"] {
                data.wide_or_none(text(column, name).as_deref());
            }
            out.put(347, &data);
            for (kind, name) in [(351, "calculatedColumnFormula"), (352, "totalsRowFormula")] {
                let Some(formula) = column.child(name) else {
                    continue;
                };
                let array = is_set(formula, "array", false);
                let at = (cells[0], cells[2]);
                let place = if array {
                    Place::Array { sheet, at }
                } else {
                    Place::Cell { sheet, at }
                };
                let words = formula.text();
                match self.links.compile(&unescape_excel(&words), place) {
                    Some(tokens) => {
                        let mut data = vec![u8::from(array)];
                        tokens.put(&mut data);
                        out.put(kind, &data);
                    }
                    None => self.lost.add(SOME_FORMULAS),
                }
            }
            out.mark(348);
        }
        out.mark(346);
        if let Some(style) = root.child("tableStyleInfo") {
            let mut flags = 0;
            for (bit, name) in [
                "showFirstColumn",
                "showLastColumn",
                "showRowStripes",
                "showColumnStripes",
            ]
            .iter()
            .enumerate()
            {
                flags |= u16::from(is_set(style, name, false)) << bit;
            }
            let mut data = Vec::new();
            data.u16(flags);
            data.wide_or_none(text(style, "name").as_deref());
            out.put(513, &data);
        }
        out.mark(344);
        out.0
    }

    /// `workbook.bin`, once all formulas have said what they refer to. `end`
    /// is what it ends with: the caches of PivotTables and of slicers.
    fn workbook(
        &mut self,
        root: &Node,
        sheets: &[(&Node, String)],
        places: &[Option<usize>],
        books: &[String],
        names: Vec<Name>,
        end: &Records,
    ) -> Vec<u8> {
        let nothing = Node::default();
        let mut out = Records::default();
        out.mark(131);
        let mut data = vec![0; 16];
        for text in ["xl", "7", "7", "33625"] {
            data.wide(text);
        }
        out.put(128, &data);
        if let Some(node) = root.child("fileSharing") {
            file_sharing(node, &mut out);
        }
        let node = root.child("workbookPr").unwrap_or(&nothing);
        let mut data = Vec::new();
        data.u32(book_flags(node));
        data.u32(whole(node, "defaultThemeVersion").unwrap_or(0));
        data.wide(&unescape_excel(node.get("codeName").unwrap_or_default()));
        out.put(153, &data);
        if let Some(node) = root.child("workbookProtection") {
            book_protection(node, &mut out);
        }
        out.mark(135);
        // A sheet's number in the file to its place among those written.
        let place = |node: &Node, name: &str| {
            let at = whole::<usize>(node, name).unwrap_or(0);
            places.get(at).copied().flatten().unwrap_or(0) as u32
        };
        let views = root.child("bookViews").into_iter();
        for node in views.flat_map(|v| v.all("workbookView")) {
            let mut data = Vec::new();
            for (name, usual) in [
                ("xWindow", 0),
                ("yWindow", 0),
                ("windowWidth", 16000),
                ("windowHeight", 9600),
            ] {
                data.i32(whole(node, name).unwrap_or(usual));
            }
            data.u32(whole(node, "tabRatio").unwrap_or(600));
            data.u32(place(node, "firstSheet"));
            data.u32(place(node, "activeTab"));
            let mut flags = match node.get("visibility") {
                Some("hidden") => 1,
                Some("veryHidden") => 5,
                _ => 0,
            } | u8::from(is_set(node, "minimized", false)) << 1;
            for (bit, name) in [
                (3, "showHorizontalScroll"),
                (4, "showVerticalScroll"),
                (5, "showSheetTabs"),
                (6, "autoFilterDateGrouping"),
            ] {
                flags |= u8::from(is_set(node, name, true)) << bit;
            }
            data.push(flags);
            out.put(158, &data);
        }
        out.mark(136);
        out.mark(143);
        for (node, _) in sheets {
            let mut data = Vec::new();
            data.u32(match node.get("state") {
                Some("hidden") => 1,
                Some("veryHidden") => 2,
                _ => 0,
            });
            data.u32(whole(node, "sheetId").unwrap_or(1));
            data.wide(node.get("r:id").unwrap_or_default());
            data.wide(&unescape_excel(node.get("name").unwrap_or_default()));
            out.put(156, &data);
        }
        out.mark(144);

        // The names' formulas may refer to more yet.
        let mut defined = Records::default();
        for name in &names {
            let mut flags = u32::from(name.hidden) | name.flags;
            let mut own = name.name.as_str();
            if let Some(builtin) = own.strip_prefix("_xlnm.") {
                flags |= 0x20;
                own = builtin;
            }
            let place = Place::Name { sheet: name.sheet };
            let tokens = match self.links.compile(&name.formula, place) {
                Some(tokens) => tokens,
                None => {
                    if !name.formula.trim().is_empty() {
                        self.lost.add(SOME_FORMULAS);
                    }
                    Default::default()
                }
            };
            let mut data = head(flags, name.sheet, own);
            tokens.put(&mut data);
            data.wide_or_none(name.comment.as_deref());
            if let Some((key, texts)) = &name.macro_of {
                // After the flags.
                data[4] = *key;
                for text in texts {
                    data.wide_or_none(text.as_deref());
                }
            }
            defined.put(39, &data);
        }
        for name in self.links.names.iter().filter(|n| n.added) {
            let special = name.name.starts_with("_xl");
            let flags = match name.name.starts_with("_xlfn.") {
                true => 0x2_000B,
                false if special => 0x2_0009,
                false => 0,
            };
            let mut data = head(flags, name.sheet, &name.name);
            if special {
                // `#NAME?`, as a function it is not.
                data.sized(&[0x1C, 0x1D]);
                data.sized(&[]);
                data.extend([0xFF; 20]);
            } else {
                data.sized(&[]);
                data.sized(&[]);
                data.wide_or_none(None);
            }
            defined.put(39, &data);
        }

        if !self.links.runs.is_empty() || !books.is_empty() {
            out.mark(353);
            // The workbook itself is the last: the macros of controls name
            // the others by their places in this list.
            let mut numbers: BTreeMap<u32, u32> = BTreeMap::new();
            for (i, (relation, book)) in books.iter().zip(&self.links.books).enumerate() {
                if !book.gone {
                    numbers.insert(i as u32 + 1, numbers.len() as u32);
                    let mut data = Vec::new();
                    data.wide(relation);
                    out.put(355, &data);
                }
            }
            let own = numbers.len() as u32;
            out.mark(357);
            let mut data = Vec::new();
            data.u32(self.links.runs.len() as u32);
            for (book, first, last) in &self.links.runs {
                data.u32(numbers.get(book).copied().unwrap_or(own));
                data.i32(*first);
                data.i32(*last);
            }
            out.put(362, &data);
            out.mark(354);
        }
        out.0.extend(defined.0);
        let node = root.child("calcPr").unwrap_or(&nothing);
        let mut data = Vec::new();
        data.u32(whole(node, "calcId").unwrap_or(191_029));
        data.u32(match node.get("calcMode") {
            Some("manual") => 0,
            Some("autoNoTable") => 2,
            _ => 1,
        });
        data.u32(whole(node, "iterateCount").unwrap_or(100));
        data.f64(number(node, "iterateDelta").unwrap_or(0.001));
        data.u32(1);
        let mut flags = u16::from(node.get("refMode") != Some("R1C1")) << 1;
        for (bit, name, usual) in [
            (0, "fullCalcOnLoad", false),
            (2, "iterate", false),
            (3, "fullPrecision", true),
            (5, "calcOnSave", true),
            (6, "concurrentCalc", true),
        ] {
            flags |= u16::from(is_set(node, name, usual)) << bit;
        }
        data.u16(flags);
        out.put(157, &data);
        views::book_views(root, &mut out, &mut self.lost);
        out.0.extend(&end.0);
        out.mark(132);
        out.0
    }
}

/// What the record of a name starts with.
fn head(flags: u32, sheet: Option<usize>, name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    out.u32(flags);
    out.push(0);
    out.u32(sheet.map_or(u32::MAX, |s| s as u32));
    out.wide(name);
    out
}

/// The flags of the workbook's properties.
fn book_flags(node: &Node) -> u32 {
    let mut flags = u32::from(is_set(node, "date1904", false));
    flags |= match node.get("showObjects") {
        Some("placeholders") => 1 << 13,
        Some("none") => 2 << 13,
        _ => 0,
    };
    flags |= match node.get("updateLinks") {
        Some("never") => 1 << 8,
        Some("always") => 2 << 8,
        _ => 0,
    };
    for (bit, name, usual) in super::BOOK_FLAGS {
        let opposite = super::is_opposite(name);
        flags |= u32::from(is_set(node, name, usual) != opposite) << bit;
    }
    flags
}

/// That a file is better opened to be read, and the password to write it.
fn file_sharing(node: &Node, out: &mut Records) {
    let advised = u16::from(is_set(node, "readOnlyRecommended", false));
    let user = node.get("userName").map(|n| unescape_excel(n).into_owned());
    if let Some(hash) = hash(node, ["algorithmName", "hashValue", "saltValue"]) {
        let mut data = Vec::new();
        data.u32(whole(node, "spinCount").unwrap_or(0));
        data.u16(advised);
        data.wide_or_none(user.as_deref());
        data.extend(hash);
        out.put(676, &data);
    }
    let mut data = Vec::new();
    data.u16(advised);
    data.u16(password(node, "reservationPassword"));
    data.wide_or_none(user.as_deref());
    out.put(548, &data);
}

fn book_protection(node: &Node, out: &mut Records) {
    let mut flags = 0;
    for (bit, name) in ["lockStructure", "lockWindows", "lockRevision"]
        .iter()
        .enumerate()
    {
        flags |= u16::from(is_set(node, name, false)) << bit;
    }
    let hash_of = |who: &str| {
        let names = ["AlgorithmName", "HashValue", "SaltValue"].map(|name| format!("{who}{name}"));
        hash(node, [&names[0], &names[1], &names[2]])
    };
    let (book, revisions) = (hash_of("workbook"), hash_of("revisions"));
    if book.is_some() || revisions.is_some() {
        let none = || {
            let mut out = vec![0; 8];
            out.wide_or_none(None);
            out
        };
        let mut data = Vec::new();
        data.u32(whole(node, "workbookSpinCount").unwrap_or(0));
        data.u32(whole(node, "revisionsSpinCount").unwrap_or(0));
        data.u16(flags);
        data.extend(book.unwrap_or_else(none));
        data.extend(revisions.unwrap_or_else(none));
        out.put(677, &data);
    }
    let mut data = Vec::new();
    data.u16(password(node, "workbookPassword"));
    data.u16(password(node, "revisionsPassword"));
    data.u16(flags);
    out.put(534, &data);
}
