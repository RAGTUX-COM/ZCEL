//! Parts of a package whose XML cannot be read: cut short, or with tags
//! that do not match. Everything that reads the package is given a stand-in
//! that can be: what comes before the damage for the parts a save writes
//! anew, where each row, style or relationship saved is worth having, and
//! the part with nothing in it for the others, so that nothing half read is
//! taken for all there is. A save works on the stand-ins too, and puts the
//! damaged part back, byte for byte, where nothing was written over it.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Write};
use std::rc::Rc;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use super::mend::{OF_THE_PACKAGE, mend};
use super::{
    CONTENT_TYPES, Child, Doc, MAX_NESTING, Tag, Types, bytes_of, entry_names, escape, local,
    rels_part, text, vml,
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
    /// As the file has it; `None` where not even that can be unpacked.
    bytes: Option<Vec<u8>>,
    /// What stands in for it.
    stand_in: Vec<u8>,
}

/// The damaged parts of the package a save goes into.
#[derive(Default)]
pub(crate) struct Damage {
    parts: Vec<Damaged>,
    /// The package itself, where a part cannot be unpacked: it is copied
    /// from here packed as it is.
    package: Option<Vec<u8>>,
    /// Entries of which not even the packed bytes can be found.
    gone: Vec<String>,
}

impl Damage {
    /// `package` with a stand-in for each part that is damaged, and with
    /// the parts that say where the others are made anew where they must
    /// be, which nothing puts back: Excel opens no file with those damaged.
    pub(crate) fn of(package: Vec<u8>) -> Result<(Vec<u8>, Self), Error> {
        let mut zip =
            ZipArchive::new(Cursor::new(&package[..])).map_err(crate::archive::zip_error)?;
        let mut names = Vec::with_capacity(zip.len());
        let mut found = Self::default();
        // The properties are left as they are where they cannot be read
        // (`properties::apply`).
        let mine = |n: &str| is_xml(n) && !n.starts_with("docProps/");
        for i in 0..zip.len() {
            let name = zip.name_for_index(i).transpose();
            let Some(name) = name.map_err(crate::archive::zip_error)? else {
                continue;
            };
            let name = name.into_owned();
            names.push(name.clone());
            if zip.by_index_raw(i).is_err() {
                found.gone.push(name);
            } else if !mine(&name) && zip.by_index(i).is_err() {
                // Packed in a way that is not known, or encrypted: it is
                // kept as it is packed, and nothing need look into it.
                found.package.get_or_insert_with(|| package.clone());
                found.parts.push(Damaged {
                    name,
                    bytes: None,
                    stand_in: Vec::new(),
                });
            }
        }
        let mut stand_ins: HashMap<String, Rc<str>> = HashMap::new();
        let gone: HashSet<&String> = found.gone.iter().collect();
        for name in names.iter().filter(|n| mine(n) && !gone.contains(n)) {
            let bytes = bytes_of(&mut zip, name).ok();
            let xml = bytes.as_ref().map(|b| crate::archive::lenient(b.clone()).0);
            let stand_in = match read(name, xml.as_deref().unwrap_or_default()) {
                Reading::Cut(xml) | Reading::Empty(xml) => xml,
                Reading::Whole | Reading::Nothing => continue,
            };
            if bytes.is_none() {
                found.package.get_or_insert_with(|| package.clone());
            }
            stand_ins.insert(name.clone(), Rc::from(&*stand_in));
            found.parts.push(Damaged {
                bytes,
                name: name.clone(),
                stand_in: stand_in.into_bytes(),
            });
        }
        let mended = mend(
            &names,
            |name| match stand_ins.get(name) {
                Some(xml) => Some(xml.clone()),
                // As loading has it, the properties too.
                None => text(&mut zip, name).and_then(|xml| match read(name, &xml) {
                    Reading::Whole => Some(Rc::from(xml)),
                    Reading::Cut(xml) | Reading::Empty(xml) => Some(Rc::from(xml)),
                    Reading::Nothing => None,
                }),
            },
            |name| stand_ins.contains_key(name),
            &found.gone,
        );
        if found.parts.is_empty() && found.gone.is_empty() && mended.parts.is_empty() {
            drop(zip);
            return Ok((package, found));
        }
        let made: HashSet<&String> = mended.parts.iter().map(|(name, _)| name).collect();
        let renamed: HashSet<String> = mended.renamed.into_iter().collect();
        (found.parts).retain(|p| !made.contains(&p.name) && !renamed.contains(&p.name));
        let stand_ins = (found.parts.iter()).map(|p| (p.name.clone(), p.stand_in.clone()));
        let mut replaced: HashMap<String, Vec<u8>> = stand_ins.collect();
        replaced.extend(
            mended
                .parts
                .into_iter()
                .map(|(n, xml)| (n, xml.into_bytes())),
        );
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let Ok(entry) = zip.by_index_raw(i) else {
                continue;
            };
            let name = entry_name(&entry)?;
            if renamed.contains(&name) {
                continue;
            }
            match replaced.remove(&name) {
                Some(bytes) => put(&mut out, name, &bytes)?,
                None => out
                    .raw_copy_file(entry)
                    .map_err(crate::archive::zip_error)?,
            }
        }
        for (name, bytes) in replaced {
            put(&mut out, name, &bytes)?;
        }
        drop(zip);
        let package = out
            .finish()
            .map_err(crate::archive::zip_error)?
            .into_inner();
        Ok((package, found))
    }

    /// `package`, made over the stand-ins, with the damaged parts back
    /// where their stand-ins are as they were, and what was in the others
    /// in `lost`.
    pub(crate) fn put_back(
        &self,
        package: Vec<u8>,
        lost: &mut Vec<String>,
    ) -> Result<Vec<u8>, Error> {
        add_lost(&self.gone, lost);
        if self.parts.is_empty() {
            return Ok(package);
        }
        let mut zip =
            ZipArchive::new(Cursor::new(&package[..])).map_err(crate::archive::zip_error)?;
        let names: HashSet<String> = entry_names(&mut zip)?.into_iter().collect();
        let with_rels: HashSet<String> = names.iter().map(|n| rels_part(n)).collect();
        let mut kept_parts: HashMap<&str, Option<&[u8]>> = HashMap::new();
        let mut not_kept = Vec::new();
        for part in &self.parts {
            // Relationships a save found none of are dropped with their
            // part; what they are of is there still.
            let kept = match names.contains(&part.name) {
                true => is_same(&bytes_of(&mut zip, &part.name)?, &part.stand_in),
                false => with_rels.contains(&part.name),
            };
            if kept {
                kept_parts.insert(&part.name, part.bytes.as_deref());
            }
            // A sheet is written without the links and tables it named by
            // the relationships that are not there.
            let sheets = part.name.starts_with("xl/worksheets/_rels/");
            if !kept || sheets {
                not_kept.push(&part.name);
            }
        }
        add_lost(not_kept, lost);
        let mut original = match &self.package {
            Some(package) => {
                let zip = ZipArchive::new(Cursor::new(&package[..]));
                Some(zip.map_err(crate::archive::zip_error)?)
            }
            None => None,
        };
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let entry = zip.by_index(i).map_err(crate::archive::zip_error)?;
            let name = entry_name(&entry)?;
            match (kept_parts.remove(&*name), &mut original) {
                (Some(Some(bytes)), _) => put(&mut out, name, bytes)?,
                (Some(None), Some(original)) => copy(&mut out, original, &name)?,
                _ => out
                    .raw_copy_file(entry)
                    .map_err(crate::archive::zip_error)?,
            }
        }
        for part in &self.parts {
            match (kept_parts.get(&*part.name), &mut original) {
                (Some(Some(bytes)), _) => put(&mut out, part.name.clone(), bytes)?,
                (Some(None), Some(original)) => copy(&mut out, original, &part.name)?,
                _ => {}
            }
        }
        Ok(out
            .finish()
            .map_err(crate::archive::zip_error)?
            .into_inner())
    }

    /// What is lost of all damaged parts in a file of another format, into
    /// which the package with the stand-ins is made.
    pub(crate) fn all_lost(&self, lost: &mut Vec<String>) {
        add_lost(&self.gone, lost);
        add_lost(self.parts.iter().map(|part| &part.name), lost);
    }
}

fn entry_name<R: std::io::Read + ?Sized>(
    entry: &zip::read::ZipFile<'_, R>,
) -> Result<String, Error> {
    let name = entry.name().map_err(crate::archive::zip_error)?;
    Ok(name.into_owned())
}

/// Copies the part `name` packed as it is, which it need not unpack from.
fn copy(
    out: &mut zip::ZipWriter<Cursor<Vec<u8>>>,
    from: &mut super::Zip<'_>,
    name: &str,
) -> Result<(), Error> {
    let index = from.index_for_name(name);
    let index = index.ok_or_else(|| Error::Xlsx(format!("the package has no {name}")))?;
    let entry = from
        .by_index_raw(index)
        .map_err(crate::archive::zip_error)?;
    out.raw_copy_file(entry).map_err(crate::archive::zip_error)
}

/// Writes the part `name`.
fn put(out: &mut zip::ZipWriter<Cursor<Vec<u8>>>, name: String, bytes: &[u8]) -> Result<(), Error> {
    out.start_file(name, zip::write::SimpleFileOptions::default())
        .map_err(crate::archive::zip_error)?;
    out.write_all(bytes)?;
    Ok(())
}

/// Adds what is lost of the damaged `parts` to `lost`, as the question
/// before a save has it: nothing of those that only say what is there,
/// which are written anew whole.
pub(crate) fn add_lost<'a>(parts: impl IntoIterator<Item = &'a String>, lost: &mut Vec<String>) {
    let mut listed: HashSet<String> = lost.iter().cloned().collect();
    for name in parts {
        let held = format!("what could not be read in {name}, which is damaged");
        let says_only = OF_THE_PACKAGE.contains(&&**name) || name == "META-INF/manifest.xml";
        if !says_only && listed.insert(held.clone()) {
            lost.push(held);
        }
    }
}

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
pub(super) fn add_types(types: &mut Types, names: &[String]) {
    const SHEET: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    const DRAWING: &str = "application/vnd.openxmlformats-officedocument.drawingml";
    const EXCEL: &str = "application/vnd.ms-excel";
    const KNOWN: &[(&str, &str, &str)] = &[
        ("xl/workbook.xml", SHEET, ".sheet.main+xml"),
        ("xl/worksheets/", SHEET, ".worksheet+xml"),
        ("xl/chartsheets/", SHEET, ".chartsheet+xml"),
        ("xl/dialogsheets/", SHEET, ".dialogsheet+xml"),
        ("xl/macrosheets/", EXCEL, ".macrosheet+xml"),
        ("xl/connections.xml", SHEET, ".connections+xml"),
        ("xl/queryTables/", SHEET, ".queryTable+xml"),
        (
            "xl/volatileDependencies.xml",
            SHEET,
            ".volatileDependencies+xml",
        ),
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
        (
            "docProps/custom.xml",
            "application/vnd.openxmlformats-officedocument",
            ".custom-properties+xml",
        ),
        (
            "customXml/itemProps",
            "application/vnd.openxmlformats-officedocument",
            ".customXmlProperties+xml",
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
        ("bmp", "image/bmp"),
        ("tif", "image/tiff"),
        ("tiff", "image/tiff"),
        ("svg", "image/svg+xml"),
        ("wdp", "image/vnd.ms-photo"),
        ("emf", "image/x-emf"),
        ("wmf", "image/x-wmf"),
        (
            "bin",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.printerSettings",
        ),
        (
            "xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
        ("xlsm", "application/vnd.ms-excel.sheet.macroEnabled.12"),
        (
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        (
            "pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            "data",
            "application/vnd.openxmlformats-officedocument.model+data",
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
    let listed = types.by_part();
    let mut extensions: HashMap<String, &str> = HashMap::new();
    let mut overrides = Vec::new();
    for name in names.iter().filter(|n| *n != CONTENT_TYPES) {
        if listed.overrides.contains_key(&format!("/{name}")) {
            continue;
        }
        let known = KNOWN.iter().find(|(start, _, _)| name.starts_with(start));
        let binary = BINARY.iter().find(|(start, _)| name.starts_with(start));
        let extension = (name.rsplit_once('.')).map(|(_, end)| end.to_ascii_lowercase());
        let kind = match (extension.as_deref(), known, binary) {
            (Some("xml"), Some((_, family, kind)), _) => format!("{family}{kind}"),
            (Some("bin"), _, Some((_, kind))) => (*kind).to_owned(),
            (Some(extension), _, _) if !extension.contains('/') => {
                if !listed.defaults.contains_key(extension) {
                    let kind = DEFAULTS.iter().find(|(e, _)| *e == extension);
                    // A part without a type keeps Excel from the file.
                    let kind = kind.map_or("application/octet-stream", |(_, kind)| *kind);
                    extensions.insert(extension.to_owned(), kind);
                }
                continue;
            }
            _ => "application/octet-stream".to_owned(),
        };
        overrides.push(Child {
            name: "Override".to_owned(),
            xml: format!(
                r#"<Override PartName="/{}" ContentType="{kind}"/>"#,
                escape(name)
            ),
        });
    }
    let mut extensions: Vec<_> = extensions.into_iter().collect();
    extensions.sort_unstable();
    for (extension, kind) in extensions {
        types.add_default(&extension, kind);
    }
    types.doc.children.extend(overrides);
}
