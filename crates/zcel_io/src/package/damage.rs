//! Parts of a package whose XML cannot be read: cut short, or with tags
//! that do not match. Everything that reads the package is given a stand-in
//! that can be: what comes before the damage for the parts a save writes
//! anew, where each row, style or relationship saved is worth having, and
//! the part with nothing in it for the others, so that nothing half read is
//! taken for all there is. A save works on the stand-ins too, and puts the
//! damaged part back, byte for byte, where nothing was written over it.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Doc, MAX_NESTING, Rels, Tag, Types, WORKBOOK, bytes_of, entry_names, local,
    rels_part, rewrite_zip, text, vml,
};
use crate::Error;

/// What a part is read as.
pub(crate) enum Reading {
    /// The part is whole.
    Whole,
    /// What is before the damage.
    Cut(String),
    /// Nothing of what the part holds.
    Empty(String),
    /// The part is damaged, and nothing can stand in for it.
    Nothing,
}

/// Whether `read` is what a save, which works on parts that can be read,
/// has in the place of the damaged part `name` whose bytes are `was`.
pub(crate) fn stands_for(name: &str, read: &[u8], was: &[u8]) -> bool {
    match self::read(name, &crate::archive::lenient(was.to_vec()).0) {
        Reading::Cut(text) | Reading::Empty(text) => text.as_bytes() == read,
        Reading::Whole | Reading::Nothing => false,
    }
}

/// Whether a part called `name` is XML.
pub(crate) fn is_xml(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [".xml", ".rels", ".vml"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// How deep the elements are, the root's children being 1, of which each
/// before the damage is worth having by itself; `None` for a part that is
/// only worth having whole.
fn records(root: &str) -> Option<usize> {
    match root {
        "Relationships" | "Types" | "sst" | "chartsheet" | "dialogsheet" => Some(1),
        "workbook" | "styleSheet" => Some(2),
        "worksheet" => Some(3),
        _ => None,
    }
}

/// The root of a part of which not even that can be read, by where it is.
fn root_of(name: &str) -> Option<&'static str> {
    const ROOTS: &[(&str, &str, &str)] = &[
        (
            "xl/worksheets/",
            ".xml",
            r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData/></worksheet>"#,
        ),
        (
            "xl/sharedStrings",
            ".xml",
            r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        ),
        (
            "xl/styles",
            ".xml",
            r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
        ),
        (
            "xl/drawings/",
            ".xml",
            r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
        ),
        (
            "xl/slicers/",
            ".xml",
            r#"<slicers xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"/>"#,
        ),
        (
            "xl/timelines/",
            ".xml",
            r#"<timelines xmlns="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"/>"#,
        ),
        (
            "",
            ".vml",
            r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"/>"#,
        ),
        (
            "",
            ".rels",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>"#,
        ),
        (
            "[Content_Types]",
            ".xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"/>"#,
        ),
        // Of a kind no reader looks for, so that each finds nothing.
        ("", ".xml", "<damaged/>"),
    ];
    let of = |(start, end, _): &&(&str, &str, &str)| name.starts_with(start) && name.ends_with(end);
    ROOTS.iter().find(of).map(|(_, _, root)| *root)
}

/// Reads through the part `name`, whose text is `xml`.
pub(crate) fn read(name: &str, xml: &str) -> Reading {
    if !is_xml(name) {
        return Reading::Whole;
    }
    let nothing = || match root_of(name) {
        Some(root) => Reading::Empty(root.to_owned()),
        None => Reading::Nothing,
    };
    if name.to_ascii_lowercase().ends_with(".vml") {
        // As loosely as Excel reads it.
        return match vml::read(xml) {
            Some(_) => Reading::Whole,
            None => nothing(),
        };
    }
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<String> = Vec::new();
    // Where the root's start tag ends.
    let mut root: Option<usize> = None;
    let mut most = None;
    // Up to where what was read is whole, and how many elements are open
    // there: the first of those open now, as none of them was closed since.
    let mut good = (0, 0);
    let whole = loop {
        let Ok(event) = reader.read_event() else {
            break false;
        };
        let end = reader.buffer_position() as usize;
        match event {
            Event::Start(e) => {
                let first = root.is_none();
                if first {
                    root = Some(end);
                    most = records(local(e.name().as_ref()));
                    good = (end, 1);
                }
                // What is in the root is read as trees, and no deeper than
                // this.
                let deep = open.len() > MAX_NESTING + 1 && name.starts_with("xl/");
                if deep && most.is_none() {
                    break false;
                }
                open.push(e.name().as_ref().to_owned());
            }
            Event::Empty(_) if root.is_none() => {
                root = Some(end);
                good = (end, 0);
            }
            Event::Empty(_) if most.is_some_and(|most| open.len() <= most) => {
                good = (end, open.len());
            }
            Event::End(_) => {
                open.pop();
                if open.is_empty() || most.is_some_and(|most| open.len() <= most) {
                    good = (end, open.len());
                }
            }
            Event::Eof => break root.is_some() && open.is_empty(),
            _ => {}
        }
    };
    let Some(end) = root.filter(|_| !whole) else {
        return if whole { Reading::Whole } else { nothing() };
    };
    if open.is_empty() {
        // What is after the root is no part of it.
        return Reading::Cut(xml[..good.0].to_owned());
    }
    if most.is_some() {
        let mut cut = xml[..good.0].to_owned();
        for name in open[..good.1.min(open.len())].iter().rev() {
            cut.push_str(&format!("</{name}>"));
        }
        return Reading::Cut(cut);
    }
    // What the root says goes too: a table of a name and a place, and no
    // columns, is no table.
    let Some(mut tag) = Tag::parse(&xml[..end]) else {
        return nothing();
    };
    (tag.attrs).retain(|(key, _)| key.starts_with("xmlns") || key.ends_with(":Ignorable"));
    Reading::Empty(tag.to_xml(""))
}

/// A damaged part of the package a save goes into.
struct Damaged {
    name: String,
    /// As the file has it.
    bytes: Vec<u8>,
    /// What stands in for it.
    stand_in: Vec<u8>,
}

/// The damaged parts of the package a save goes into.
#[derive(Default)]
pub(crate) struct Damage(Vec<Damaged>);

impl Damage {
    /// `package` with a stand-in for each part that is damaged.
    pub(crate) fn of(package: Vec<u8>) -> Result<(Vec<u8>, Self), Error> {
        let mut zip =
            ZipArchive::new(Cursor::new(&package[..])).map_err(crate::archive::zip_error)?;
        let names = entry_names(&mut zip)?;
        let mut all = Vec::new();
        // The properties are left as they are where they cannot be read
        // (`properties::apply`).
        let mine = |n: &&String| is_xml(n) && !n.starts_with("docProps/");
        for name in names.iter().filter(mine) {
            let Some(xml) = text(&mut zip, name) else {
                continue;
            };
            if let Reading::Cut(xml) | Reading::Empty(xml) = read(name, &xml) {
                all.push(Damaged {
                    bytes: bytes_of(&mut zip, name)?,
                    name: name.clone(),
                    stand_in: xml.into_bytes(),
                });
            }
        }
        if all.is_empty() {
            drop(zip);
            return Ok((package, Self::default()));
        }
        for part in &mut all {
            if part.name == CONTENT_TYPES
                && let Some(mut types) = Types::parse(&String::from_utf8_lossy(&part.stand_in))
            {
                add_types(&mut types, &names);
                part.stand_in = types.to_xml().into_bytes();
            }
            if part.name == "_rels/.rels"
                && let Some(mut rels) = Rels::parse(&String::from_utf8_lossy(&part.stand_in))
            {
                for (kind, target) in PACKAGE_RELS {
                    let end = kind.rsplit('/').next().unwrap_or(kind);
                    let listed = (rels.all().iter()).any(|r| r.kind.ends_with(end));
                    if !listed && names.iter().any(|n| n == target) {
                        let id = rels.fresh_id();
                        rels.add(&id, kind, target);
                    }
                }
                part.stand_in = rels.to_xml().into_bytes();
            }
        }
        let replaced = all.iter().map(|p| (p.name.clone(), p.stand_in.clone()));
        let package = rewrite_zip(&mut zip, replaced.collect(), &HashSet::new(), Vec::new())?;
        Ok((package, Self(all)))
    }

    /// `package`, made over the stand-ins, with the damaged parts back
    /// where their stand-ins are as they were, and what was in the others
    /// in `lost`.
    pub(crate) fn put_back(
        &self,
        package: Vec<u8>,
        lost: &mut Vec<String>,
    ) -> Result<Vec<u8>, Error> {
        if self.0.is_empty() {
            return Ok(package);
        }
        let mut zip =
            ZipArchive::new(Cursor::new(&package[..])).map_err(crate::archive::zip_error)?;
        let names: HashSet<String> = entry_names(&mut zip)?.into_iter().collect();
        let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
        // Those that say what is there are written whole: without them Excel
        // opens nothing.
        let of_package = |part: &&Damaged| OF_THE_PACKAGE.contains(&&*part.name);
        for part in self.0.iter().filter(|part| !of_package(part)) {
            let there = names.contains(&part.name);
            // Relationships a save found none of are dropped with their
            // part; what they are of is there still.
            let of = names.iter().find(|n| rels_part(n) == part.name);
            let kept = match there {
                true => is_same(&bytes_of(&mut zip, &part.name)?, &part.stand_in),
                false => of.is_some(),
            };
            if kept {
                replaced.insert(part.name.clone(), part.bytes.clone());
            }
            // A sheet is written without the links and tables it named by
            // the relationships that are not there.
            let sheets = part.name.starts_with("xl/worksheets/_rels/");
            if !kept || sheets {
                add_lost([&part.name], lost);
            }
        }
        rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
    }

    /// What is lost of all damaged parts in a file of another format, into
    /// which the package with the stand-ins is made.
    pub(crate) fn all_lost(&self, lost: &mut Vec<String>) {
        add_lost(self.0.iter().map(|part| &part.name), lost);
    }
}

/// The parts that say what is in the package.
const OF_THE_PACKAGE: &[&str] = &[CONTENT_TYPES, "_rels/.rels", "META-INF/manifest.xml"];

/// Adds what is lost of the damaged `parts` to `lost`, as the question
/// before a save has it: nothing of those that only say what is there,
/// which are written anew whole.
pub(crate) fn add_lost<'a>(parts: impl IntoIterator<Item = &'a String>, lost: &mut Vec<String>) {
    for name in parts {
        let held = format!("what could not be read in {name}, which is damaged");
        if !OF_THE_PACKAGE.contains(&&**name) && !lost.contains(&held) {
            lost.push(held);
        }
    }
}

/// What the package's own relationships lead to.
const PACKAGE_RELS: &[(&str, &str)] = &[
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
        WORKBOOK,
    ),
    (
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
        "docProps/core.xml",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
        "docProps/app.xml",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
        "docProps/custom.xml",
    ),
];

/// Whether two parts say the same, however the elements directly in them
/// are set apart.
fn is_same(a: &[u8], b: &[u8]) -> bool {
    let of = |bytes: &[u8]| Doc::parse(&String::from_utf8_lossy(bytes)).map(|d| d.to_xml());
    a == b || of(a).is_some_and(|a| Some(a) == of(b))
}

/// The damaged list `xml` of what the parts are, with those it says
/// nothing of that `names` tells.
pub(crate) fn types_for(xml: &str, names: &[String]) -> String {
    let xml = match read(CONTENT_TYPES, xml) {
        Reading::Cut(xml) | Reading::Empty(xml) => xml,
        Reading::Whole | Reading::Nothing => xml.to_owned(),
    };
    let names: Vec<String> = names.iter().filter(|n| is_xml(n)).cloned().collect();
    let Some(mut types) = Types::parse(&xml) else {
        return xml;
    };
    add_types(&mut types, &names);
    types.to_xml()
}

/// Gives each part of `names` that has no type the one a part of its place
/// has, without which Excel does not open the file.
fn add_types(types: &mut Types, names: &[String]) {
    const SHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    const DRAWING: &str = "application/vnd.openxmlformats-officedocument.drawingml";
    const EXCEL: &str = "application/vnd.ms-excel";
    const KNOWN: &[(&str, &str, &str)] = &[
        ("xl/workbook.xml", SHEET, ".sheet.main+xml"),
        ("xl/worksheets/", SHEET, ".worksheet+xml"),
        ("xl/chartsheets/", SHEET, ".chartsheet+xml"),
        ("xl/dialogsheets/", SHEET, ".dialogsheet+xml"),
        ("xl/styles.xml", SHEET, ".styles+xml"),
        ("xl/sharedStrings.xml", SHEET, ".sharedStrings+xml"),
        ("xl/metadata.xml", SHEET, ".sheetMetadata+xml"),
        ("xl/calcChain.xml", SHEET, ".calcChain+xml"),
        ("xl/comments", SHEET, ".comments+xml"),
        ("xl/tables/", SHEET, ".table+xml"),
        ("xl/pivotTables/", SHEET, ".pivotTable+xml"),
        (
            "xl/pivotCache/pivotCacheDefinition",
            SHEET,
            ".pivotCacheDefinition+xml",
        ),
        (
            "xl/pivotCache/pivotCacheRecords",
            SHEET,
            ".pivotCacheRecords+xml",
        ),
        ("xl/externalLinks/", SHEET, ".externalLink+xml"),
        (
            "xl/theme/",
            "application/vnd.openxmlformats-officedocument",
            ".theme+xml",
        ),
        (
            "xl/drawings/",
            "application/vnd.openxmlformats-officedocument",
            ".drawing+xml",
        ),
        (
            "xl/charts/chartEx",
            "application/vnd.ms-office",
            ".chartex+xml",
        ),
        ("xl/charts/chart", DRAWING, ".chart+xml"),
        (
            "xl/charts/style",
            "application/vnd.ms-office",
            ".chartstyle+xml",
        ),
        (
            "xl/charts/colors",
            "application/vnd.ms-office",
            ".chartcolorstyle+xml",
        ),
        ("xl/ctrlProps/", EXCEL, ".controlproperties+xml"),
        ("xl/activeX/", "application/vnd.ms-office", ".activeX+xml"),
        ("xl/featurePropertyBag/", EXCEL, ".featurepropertybag+xml"),
        ("xl/slicers/", EXCEL, ".slicer+xml"),
        ("xl/slicerCaches/", EXCEL, ".slicerCache+xml"),
        ("xl/timelines/", EXCEL, ".timeline+xml"),
        ("xl/timelineCaches/", EXCEL, ".timelineCache+xml"),
        ("xl/threadedComments/", EXCEL, ".threadedcomments+xml"),
        ("xl/persons/", EXCEL, ".person+xml"),
        ("xl/richData/richValueRel", EXCEL, ".richvaluerel+xml"),
        (
            "xl/richData/rdRichValueTypes",
            EXCEL,
            ".rdrichvaluetypes+xml",
        ),
        (
            "xl/richData/rdrichvaluestructure",
            EXCEL,
            ".rdrichvaluestructure+xml",
        ),
        ("xl/richData/rdrichvalue", EXCEL, ".rdrichvalue+xml"),
        ("xl/diagrams/data", DRAWING, ".diagramData+xml"),
        ("xl/diagrams/layout", DRAWING, ".diagramLayout+xml"),
        ("xl/diagrams/quickStyle", DRAWING, ".diagramStyle+xml"),
        ("xl/diagrams/colors", DRAWING, ".diagramColors+xml"),
        (
            "xl/diagrams/drawing",
            "application/vnd.ms-office",
            ".drawingml.diagramDrawing+xml",
        ),
        (
            "docProps/app.xml",
            "application/vnd.openxmlformats-officedocument",
            ".extended-properties+xml",
        ),
        (
            "docProps/core.xml",
            "application/vnd.openxmlformats-package",
            ".core-properties+xml",
        ),
    ];
    const DEFAULTS: &[(&str, &str)] = &[
        (
            "rels",
            "application/vnd.openxmlformats-package.relationships+xml",
        ),
        ("xml", "application/xml"),
        (
            "vml",
            "application/vnd.openxmlformats-officedocument.vmlDrawing",
        ),
        ("png", "image/png"),
        ("jpeg", "image/jpeg"),
        ("jpg", "image/jpeg"),
        ("gif", "image/gif"),
        ("emf", "image/x-emf"),
        ("wmf", "image/x-wmf"),
        (
            "bin",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings",
        ),
    ];
    const BINARY: &[(&str, &str)] = &[
        ("xl/vbaProject.bin", "application/vnd.ms-office.vbaProject"),
        ("xl/activeX/", "application/vnd.ms-office.activeX"),
        (
            "xl/embeddings/oleObject",
            "application/vnd.openxmlformats-officedocument.oleObject",
        ),
    ];
    for name in names.iter().filter(|n| *n != CONTENT_TYPES) {
        if types.override_of(name).is_some() {
            continue;
        }
        let known = KNOWN.iter().find(|(start, _, _)| name.starts_with(start));
        if name.ends_with(".xml")
            && let Some((_, family, kind)) = known
        {
            types.add_override(name, &format!("{family}{kind}"));
            continue;
        }
        let binary = BINARY.iter().find(|(start, _)| name.starts_with(start));
        if name.ends_with(".bin")
            && let Some((_, kind)) = binary
        {
            types.add_override(name, kind);
            continue;
        }
        let Some((_, extension)) = name.rsplit_once('.') else {
            continue;
        };
        if types.type_of(name).is_none()
            && let Some((_, kind)) = DEFAULTS.iter().find(|(e, _)| *e == extension)
        {
            types.add_default(extension, kind);
        }
    }
}
