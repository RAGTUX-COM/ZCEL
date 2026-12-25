//! Pictures in cells. A file holds one as a rich value: the cell is the
//! error `#VALUE!`, for a reader that knows no better, with a `vm`
//! attribute that leads through `xl/metadata.xml` to a value in
//! `xl/richData/rdrichvalue.xml`, whose fields name the image (a
//! relationship of `richValueRel.xml`), how it came to the cell and the
//! text that describes it. The errors older versions do not know
//! (`#SPILL!`, `#CALC!`) are held the same way. [`crate::metadata`] reads
//! them; a save writes the parts anew from the cells of the book.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::io::Cursor;
use std::sync::Arc;

use zcel_core::{Book, CellError, CellPicture, CellRef, Picture};
use zip::ZipArchive;

use super::drawings::{IMAGE_REL, relative};
use super::{
    CONTENT_TYPES, Child, Doc, METADATA, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, bytes_of,
    entry_names, escape, header_text, local, malformed, rels_part, required, rewrite_zip,
    sheet_entries, text, zip_error,
};
use crate::Error;
use crate::metadata::{rich_error_code, rich_errors};

const FOLDER: &str = "xl/richData";
const IMAGES: &str = "xl/richData/richValueRel.xml";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n";
const RICH: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata";
const METADATA_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata";
const METADATA_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";

/// The parts of the folder: file name, relationship, content type.
const PARTS: [(&str, &str, &str); 4] = [
    (
        "richValueRel.xml",
        "http://schemas.microsoft.com/office/2022/10/relationships/richValueRel",
        "application/vnd.ms-excel.richvaluerel+xml",
    ),
    (
        "rdrichvalue.xml",
        "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValue",
        "application/vnd.ms-excel.rdrichvalue+xml",
    ),
    (
        "rdrichvaluestructure.xml",
        "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValueStructure",
        "application/vnd.ms-excel.rdrichvaluestructure+xml",
    ),
    (
        "rdRichValueTypes.xml",
        "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValueTypes",
        "application/vnd.ms-excel.rdrichvaluetypes+xml",
    ),
];

/// The metadata type of rich values, as Excel declares it.
const RICH_TYPE: &str = r#"<metadataType name="XLRICHVALUE" minSupportedVersion="120000" copy="1" pasteAll="1" pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1" clearComments="1" assign="1" coerce="1"/>"#;

/// Which keys of a rich value stay out of files and comparisons: Excel's
/// own list, the same in every file.
const KEY_FLAGS: &[&str] = &[
    "_DisplayString",
    "_Flags",
    "_Format",
    "_SubLabel",
    "_Attribution",
    "_Icon",
    "_Display",
    "_CanonicalPropertyNames",
    "_ClassificationId",
];

/// `package` with the pictures the cells of `book` show, and the errors the
/// writer has no cells for: constants, and the newer ones. A package whose
/// cells had pictures and have none now loses the parts that held them.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let sheets = book.sheet_ids();
    let shown: Vec<_> = sheets.iter().map(|&s| book.cell_pictures(s)).collect();
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let names = entry_names(&mut zip)?;
    let errors: Vec<Vec<(CellRef, CellError)>> = sheets
        .iter()
        .map(|&s| {
            // The writer has the older errors of formulas, and a table's
            // header is text. Excel has no circular error.
            let left = |(at, e): &(CellRef, CellError)| {
                let formula = book.is_formula(s, *at) || book.kept_formula(s, *at).is_some();
                *e != CellError::Circular
                    && (!formula || rich_error_code(*e).is_some())
                    && header_text(book, s, *at).is_none()
            };
            book.error_cells(s).into_iter().filter(left).collect()
        })
        .collect();
    let plain = errors.iter().all(Vec::is_empty);
    let is_rich = |(_, e): &(CellRef, CellError)| rich_error_code(*e).is_some();
    let none = shown.iter().all(Vec::is_empty) && !errors.iter().flatten().any(is_rich);
    if none && plain && !names.iter().any(|n| n == IMAGES) {
        return Ok(package);
    }
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    // Where the file has a value for each of the newer errors, its cells
    // lead there, and its parts stay as they are.
    let theirs = if shown.iter().all(Vec::is_empty) && !names.iter().any(|n| n == IMAGES) {
        file_values(&mut zip).filter(|there| {
            let mut newer = errors.iter().flatten().filter(|e| is_rich(e));
            newer.all(|(_, e)| there.contains(&Some(*e)))
        })
    } else {
        None
    };
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let entries = sheet_entries(&workbook, &rels);
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();

    // The images the parts of before named, to be used again.
    let mut images: Vec<(Vec<u8>, String)> = Vec::new();
    if let Some(old) = text(&mut zip, &rels_part(IMAGES)).and_then(|xml| Rels::parse(&xml)) {
        for rel in old.all().into_iter().filter(|r| !r.external) {
            let part = rel.part(FOLDER);
            if let Ok(bytes) = bytes_of(&mut zip, &part) {
                images.push((bytes, part));
            }
        }
    }
    let before: Vec<String> = images.iter().map(|(_, part)| part.clone()).collect();

    // No cell leads to what the folder held any more: the cells are the
    // book's.
    let mut removed: HashSet<String> = HashSet::new();
    if theirs.is_none() {
        let folder = names.iter().filter(|n| n.starts_with("xl/richData/"));
        removed.extend(folder.cloned());
        for part in &removed {
            types.remove_part(part);
        }
        rels.remove(|r| !r.external && r.part("xl").starts_with("xl/richData/"));
    }

    let mut values = Values::default();
    for ((entry, pictures), errors) in entries.iter().zip(&shown).zip(&errors) {
        if pictures.is_empty() && errors.is_empty() {
            continue;
        }
        let pictures = pictures.iter().map(|(at, picture, computed)| {
            let value = values.picture(picture, *computed);
            (*at, Shown::Rich(value))
        });
        let mut cells: HashMap<CellRef, Shown> = pictures.collect();
        cells.extend(errors.iter().map(|(at, e)| match rich_error_code(*e) {
            Some(code) => {
                let there = theirs.iter().flatten().position(|v| *v == Some(*e));
                let value = there.unwrap_or_else(|| values.index_of(Rich::Error(code)));
                (*at, Shown::Rich(value))
            }
            None => (*at, Shown::Error(*e)),
        }));
        let xml = required(&mut zip, &entry.part)?;
        replaced.insert(entry.part.clone(), with_values(&xml, &cells).into_bytes());
    }

    let mut kept: HashSet<String> = HashSet::new();
    let has_images = !values.images.is_empty();
    if !none && theirs.is_none() {
        let mut part_rels = Rels::empty();
        for picture in &values.images {
            let part = match images.iter().find(|(b, _)| b[..] == picture.bytes[..]) {
                Some((_, part)) => part.clone(),
                None => {
                    let taken = |n: &u32| {
                        let stem = format!("xl/media/image{n}.");
                        let there = names.iter().chain(added.iter().map(|(name, _)| name));
                        there.into_iter().any(|name| name.starts_with(&stem))
                    };
                    let extension = picture.format.extension();
                    let part = (1u32..)
                        .find(|n| !taken(n))
                        .map(|n| format!("xl/media/image{n}.{extension}"))
                        .expect("some number is free");
                    if types.type_of(&part).is_none() {
                        types.add_default(extension, picture.format.mime());
                    }
                    added.push((part.clone(), picture.bytes.to_vec()));
                    part
                }
            };
            let id = part_rels.fresh_id();
            part_rels.add(&id, IMAGE_REL, &relative(FOLDER, &part));
            values.ids.push(id);
            kept.insert(part);
        }
        let made = [
            values.images_part(),
            values.values_part(),
            values.structures_part(),
            types_part(),
        ];
        let mut put = |name: String, xml: String| {
            // In place of the part of that name, whatever its case.
            removed.retain(|n| !n.eq_ignore_ascii_case(&name));
            match names.iter().find(|n| n.eq_ignore_ascii_case(&name)) {
                Some(there) => {
                    replaced.insert(there.clone(), xml.into_bytes());
                    there.clone()
                }
                None => {
                    added.push((name.clone(), xml.into_bytes()));
                    name
                }
            }
        };
        for ((file, kind, content), xml) in PARTS.iter().zip(made) {
            if format!("{FOLDER}/{file}") == IMAGES && !has_images {
                continue;
            }
            let name = put(format!("{FOLDER}/{file}"), xml);
            types.add_override(&name, content);
            let id = rels.fresh_id();
            rels.add(&id, kind, name.strip_prefix("xl/").unwrap_or(&name));
        }
        if has_images {
            put(rels_part(IMAGES), part_rels.to_xml());
        }
    }

    let count = match &theirs {
        Some(_) if none => 0,
        Some(there) => there.len(),
        None => values.all.len(),
    };
    let metadata = text(&mut zip, METADATA).and_then(|xml| Doc::parse(&xml));
    match (metadata, none) {
        (Some(doc), _) => {
            let doc = with_metadata(doc, count);
            replaced.insert(METADATA.to_owned(), doc.to_xml().into_bytes());
        }
        (None, false) => {
            let doc = with_metadata(Doc::empty_metadata(), count);
            added.push((METADATA.to_owned(), doc.to_xml().into_bytes()));
            types.add_override(METADATA, METADATA_TYPE);
            let id = rels.fresh_id();
            rels.add(&id, METADATA_REL, "metadata.xml");
        }
        (None, true) => {}
    }

    // An image only cells showed goes with the last of them.
    let mut unused: HashSet<String> = before
        .into_iter()
        .filter(|part| !kept.contains(part))
        .collect();
    if !unused.is_empty() {
        let own = rels_part(IMAGES);
        for name in names.iter().filter(|n| n.ends_with(".rels") && **n != own) {
            let Some(other) = text(&mut zip, name).and_then(|xml| Rels::parse(&xml)) else {
                continue;
            };
            let base = name
                .rsplit_once("_rels/")
                .map_or("", |(dir, _)| dir.trim_end_matches('/'));
            for rel in other.all().into_iter().filter(|r| !r.external) {
                unused.remove(&rel.part(base));
            }
        }
        for part in &unused {
            types.remove_part(part);
        }
        removed.extend(unused);
    }
    replaced.insert(WORKBOOK_RELS.to_owned(), rels.to_xml().into_bytes());
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    rewrite_zip(&mut zip, replaced, &removed, added)
}

/// The rich values the package has, each with the error it is, if it is one.
fn file_values(zip: &mut ZipArchive<Cursor<&[u8]>>) -> Option<Vec<Option<CellError>>> {
    let structures = text(zip, &format!("{FOLDER}/rdrichvaluestructure.xml"))?;
    let values = text(zip, &format!("{FOLDER}/rdrichvalue.xml"))?;
    Some(rich_errors(&structures, &values))
}

impl Doc {
    fn empty_metadata() -> Self {
        Self {
            prolog: XML.to_owned(),
            root: Tag::parse(
                r#"<metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"/>"#,
            )
            .expect("a constant"),
            children: Vec::new(),
        }
    }
}

/// The rich values a save writes, each once.
#[derive(Default)]
struct Values {
    images: Vec<Arc<Picture>>,
    /// The relationship of each image.
    ids: Vec<String>,
    all: Vec<Rich>,
}

#[derive(PartialEq)]
enum Rich {
    /// The image, whether a formula gave it, and what describes it.
    Picture(usize, bool, String),
    /// Its `errorType`.
    Error(u32),
}

/// What a cell has in place of what the writer gave it.
#[derive(Clone, Copy)]
enum Shown {
    /// The rich value of this number.
    Rich(usize),
    Error(CellError),
}

impl Values {
    fn picture(&mut self, picture: &CellPicture, computed: bool) -> usize {
        let image = self
            .images
            .iter()
            .position(|p| *p == picture.image)
            .unwrap_or_else(|| {
                self.images.push(Arc::clone(&picture.image));
                self.images.len() - 1
            });
        self.index_of(Rich::Picture(image, computed, picture.alt.clone()))
    }

    fn index_of(&mut self, value: Rich) -> usize {
        self.all
            .iter()
            .position(|v| *v == value)
            .unwrap_or_else(|| {
                self.all.push(value);
                self.all.len() - 1
            })
    }

    fn images_part(&self) -> String {
        let mut out = format!(
            r#"{XML}<richValueRels xmlns="http://schemas.microsoft.com/office/spreadsheetml/2022/richvaluerel" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">"#
        );
        for id in &self.ids {
            let _ = write!(out, r#"<rel r:id="{}"/>"#, escape(id));
        }
        out + "</richValueRels>"
    }

    fn values_part(&self) -> String {
        let mut out = format!(r#"{XML}<rvData xmlns="{RICH}" count="{}">"#, self.all.len());
        for value in &self.all {
            let (image, computed, alt) = match value {
                Rich::Picture(image, computed, alt) => (image, computed, alt),
                Rich::Error(code) => {
                    let _ = write!(out, r#"<rv s="2"><v>{code}</v><v>0</v></rv>"#);
                    continue;
                }
            };
            // What Excel writes for a picture put in by hand, and for one
            // a formula gave.
            let origin = if *computed { 4 } else { 5 };
            let _ = match alt.is_empty() {
                true => write!(out, r#"<rv s="1"><v>{image}</v><v>{origin}</v></rv>"#),
                false => write!(
                    out,
                    r#"<rv s="0"><v>{image}</v><v>{origin}</v><v>{}</v></rv>"#,
                    escape(alt)
                ),
            };
        }
        out + "</rvData>"
    }

    fn structures_part(&self) -> String {
        let keys = r#"<k n="_rvRel:LocalImageIdentifier" t="i"/><k n="CalcOrigin" t="i"/>"#;
        let error = r#"<s t="_error"><k n="errorType" t="i"/><k n="subType" t="i"/></s>"#;
        let (count, error) = match self.all.iter().any(|v| matches!(v, Rich::Error(_))) {
            true => (3, error),
            false => (2, ""),
        };
        format!(
            r#"{XML}<rvStructures xmlns="{RICH}" count="{count}"><s t="_localImage">{keys}<k n="Text" t="s"/></s><s t="_localImage">{keys}</s>{error}</rvStructures>"#
        )
    }
}

fn types_part() -> String {
    let calculated = r#"<flag name="ExcludeFromCalcComparison" value="1"/>"#;
    let keys: String = KEY_FLAGS
        .iter()
        .map(|key| format!(r#"<key name="{key}">{calculated}</key>"#))
        .collect();
    format!(
        r#"{XML}<rvTypesInfo xmlns="http://schemas.microsoft.com/office/spreadsheetml/2017/richdata2" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="x" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><global><keyFlags><key name="_Self"><flag name="ExcludeFromFile" value="1"/>{calculated}</key>{keys}</keyFlags></global></rvTypesInfo>"#
    )
}

/// The metadata part `doc` with `count` rich values, each the value
/// metadata record of its number, in place of those it had.
fn with_metadata(mut doc: Doc, count: usize) -> Doc {
    let is_rich = |c: &Child| {
        local(&c.name) == "futureMetadata"
            && Tag::parse(&c.xml).and_then(|t| t.get("name")).as_deref() == Some("XLRICHVALUE")
    };
    doc.children
        .retain(|c| !is_rich(c) && local(&c.name) != "valueMetadata");
    if count == 0 {
        return doc;
    }
    let place = doc
        .children
        .iter()
        .position(|c| local(&c.name) == "metadataTypes");
    let mut types: Vec<String> = place
        .map(|i| super::children(&doc.children[i].xml))
        .unwrap_or_default()
        .into_iter()
        .map(|c| c.xml)
        .collect();
    let named = |xml: &String| {
        Tag::parse(xml).and_then(|t| t.get("name")).as_deref() == Some("XLRICHVALUE")
    };
    let number = types.iter().position(named).unwrap_or_else(|| {
        types.push(RICH_TYPE.to_owned());
        types.len() - 1
    }) + 1;
    let types = Child {
        name: "metadataTypes".to_owned(),
        xml: format!(
            r#"<metadataTypes count="{}">{}</metadataTypes>"#,
            types.len(),
            types.concat()
        ),
    };
    match place {
        Some(i) => doc.children[i] = types,
        None => doc.children.insert(0, types),
    }
    let mut blocks = format!(r#"<futureMetadata name="XLRICHVALUE" count="{count}">"#);
    let mut records = format!(r#"<valueMetadata count="{count}">"#);
    for i in 0..count {
        let _ = write!(
            blocks,
            r#"<bk><extLst><ext uri="{{3e2802c4-a4d2-4d8b-9148-e3be6c30e623}}"><xlrd:rvb xmlns:xlrd="{RICH}" i="{i}"/></ext></extLst></bk>"#
        );
        let _ = write!(records, r#"<bk><rc t="{number}" v="{i}"/></bk>"#);
    }
    blocks.push_str("</futureMetadata>");
    records.push_str("</valueMetadata>");
    // The order of the schema: types, strings, multidimensional metadata,
    // future metadata, that of cells, that of values, extensions.
    let before = |doc: &Doc, names: &[&str]| {
        doc.children
            .iter()
            .position(|c| names.contains(&local(&c.name)))
            .unwrap_or(doc.children.len())
    };
    let at = before(&doc, &["cellMetadata", "extLst"]);
    doc.children.insert(
        at,
        Child {
            name: "futureMetadata".to_owned(),
            xml: blocks,
        },
    );
    let at = before(&doc, &["extLst"]);
    doc.children.insert(
        at,
        Child {
            name: "valueMetadata".to_owned(),
            xml: records,
        },
    );
    doc
}

/// The sheet `xml`, as zcel's writer has it, whose `cells` show those
/// values.
fn with_values(xml: &str, cells: &HashMap<CellRef, Shown>) -> String {
    let mut out = String::with_capacity(xml.len() + cells.len() * 32);
    let mut rest = xml;
    while let Some(start) = rest.find("<c r=\"") {
        let after = &rest[start..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let whole = after[..=tag_end].ends_with("/>");
        let end = match whole {
            true => tag_end + 1,
            false => match after.find("</c>") {
                Some(end) => end + 4,
                None => break,
            },
        };
        let cell = &after[..end];
        out.push_str(&rest[..start]);
        let at = after["<c r=\"".len()..]
            .split('"')
            .next()
            .and_then(|r| r.parse::<CellRef>().ok());
        match at.and_then(|at| cells.get(&at)) {
            Some(value) => out.push_str(&with_value(cell, *value)),
            None => out.push_str(cell),
        }
        rest = &after[end..];
    }
    out + rest
}

/// The cell element `xml` showing `value`: its formula and its format as
/// they are.
fn with_value(xml: &str, value: Shown) -> String {
    let head = &xml[..=xml.find('>').unwrap_or(xml.len() - 1)];
    // The tag alone, for the reader of tags.
    let alone = match head.ends_with("/>") {
        true => head.to_owned(),
        false => format!("{}/>", &head[..head.len() - 1]),
    };
    let Some(mut tag) = Tag::parse(&alone) else {
        return xml.to_owned();
    };
    tag.set("t", "e");
    let error = match value {
        Shown::Rich(value) => {
            tag.set("vm", (value + 1).to_string());
            CellError::Value
        }
        Shown::Error(e) => e,
    };
    let formula = match (xml.find("<f"), xml.find("</f>")) {
        (Some(from), Some(to)) => &xml[from..to + 4],
        // A copy of a shared formula has no text.
        (Some(from), None) => match xml[from..].find("/>") {
            Some(to) => &xml[from..from + to + 2],
            None => "",
        },
        _ => "",
    };
    tag.to_xml(&format!("{formula}<v>{error}</v>"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_take_the_value_and_keep_formula_and_format() {
        let cells = HashMap::from([
            ("A1".parse().unwrap(), Shown::Rich(0)),
            ("B1".parse().unwrap(), Shown::Rich(1)),
            ("C1".parse().unwrap(), Shown::Rich(1)),
        ]);
        let xml = r#"<sheetData><row r="1"><c r="A1" s="2" t="b"><v>0</v></c><c r="B1" cm="1" t="e"><f t="array" ref="B1:B2">SORT(A1:A2)</f><v>#VALUE!</v></c><c r="C1" t="e"><f t="shared" si="0"/><v>#VALUE!</v></c><c r="D1" s="1"/><c r="AA1"><v>1</v></c></row></sheetData>"#;
        assert_eq!(
            with_values(xml, &cells),
            r#"<sheetData><row r="1"><c r="A1" s="2" t="e" vm="1"><v>#VALUE!</v></c><c r="B1" cm="1" t="e" vm="2"><f t="array" ref="B1:B2">SORT(A1:A2)</f><v>#VALUE!</v></c><c r="C1" t="e" vm="2"><f t="shared" si="0"/><v>#VALUE!</v></c><c r="D1" s="1"/><c r="AA1"><v>1</v></c></row></sheetData>"#
        );
    }

    #[test]
    fn metadata_keeps_the_types_it_has() {
        let doc = Doc::parse(r#"<metadata><metadataTypes count="1"><metadataType name="XLDAPR"/></metadataTypes><futureMetadata name="XLDAPR" count="1"><bk/></futureMetadata><cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata></metadata>"#).unwrap();
        let doc = with_metadata(with_metadata(doc, 3), 1);
        let names: Vec<&str> = doc.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "metadataTypes",
                "futureMetadata",
                "futureMetadata",
                "cellMetadata",
                "valueMetadata"
            ]
        );
        assert!(
            doc.children[0]
                .xml
                .starts_with(r#"<metadataTypes count="2">"#)
        );
        assert!(doc.children[4].xml.contains(r#"<rc t="2" v="0"/>"#));
        assert_eq!(with_metadata(doc, 0).children.len(), 3);
    }
}
