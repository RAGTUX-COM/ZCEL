//! The picture behind a sheet's cells: `<picture>` in the worksheet, whose
//! relationship names an image of the package.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zcel_core::{Book, Picture};
use zip::ZipArchive;

use super::drawings::{IMAGE_REL, image_in, relative};
use super::{
    CONTENT_TYPES, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER, bytes_of,
    entry_names, escape, local, malformed, merge_children, parse_part, rels_part, required,
    rewrite_zip, sheet_entries, text, zip_error,
};
use crate::Error;
use crate::archive::Archive;

const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The image the relationship `id` of the worksheet called `sheet` names.
pub(crate) fn read(archive: &Archive, sheet: &str, id: &str) -> Option<Arc<Picture>> {
    let entries = archive.sheet_entries()?;
    let (_, part) = entries.into_iter().find(|(name, _)| name == sheet)?;
    let rels = Rels::parse(&archive.read_entry(&rels_part(&part))?)?;
    let rel = rels.by_id(id).filter(|r| !r.external)?;
    let name = rel.part(folder(&part));
    image_in(archive, &name)
}

fn folder(part: &str) -> &str {
    part.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The relationship a worksheet's `<picture>` names.
fn named(doc: &Doc) -> Option<String> {
    let child = doc.children.iter().find(|c| local(&c.name) == "picture")?;
    let tag = Tag::parse(&child.xml)?;
    let (_, id) = tag.attrs.iter().find(|(key, _)| local(key) == "id")?;
    Some(id.clone())
}

/// `package` with the backgrounds of `book`'s sheets. One that did not
/// change stays as the file has it.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let names = entry_names(&mut zip)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    let mut types: Option<Types> = None;
    // Images no background shows any more.
    let mut left: HashSet<String> = HashSet::new();
    for (entry, sheet) in sheet_entries(&workbook, &rels).iter().zip(book.sheet_ids()) {
        let wanted = book.background(sheet);
        let xml = required(&mut zip, &entry.part)?;
        if wanted.is_none() && !xml.contains("picture") {
            continue;
        }
        let doc = Doc::parse(&xml).ok_or_else(|| malformed(&entry.part))?;
        let rels_name = rels_part(&entry.part);
        let there = text(&mut zip, &rels_name);
        let mut own = there
            .as_deref()
            .and_then(Rels::parse)
            .unwrap_or_else(Rels::empty);
        let old = named(&doc);
        let old_part = old
            .as_deref()
            .and_then(|id| own.by_id(id))
            .filter(|r| !r.external)
            .map(|r| r.part(folder(&entry.part)));
        let same = match (wanted, &old) {
            (None, None) => true,
            (Some(picture), Some(_)) => old_part
                .as_deref()
                .and_then(|part| bytes_of(&mut zip, part).ok())
                .is_some_and(|bytes| bytes[..] == picture.bytes[..]),
            // One zcel could not read was not taken away.
            (None, Some(_)) => old_part
                .as_deref()
                .and_then(|part| {
                    let bytes = bytes_of(&mut zip, part).ok()?;
                    Picture::from_bytes(bytes, part.rsplit('.').next())
                })
                .is_none(),
            (Some(_), None) => false,
        };
        if same {
            continue;
        }
        if let Some(id) = &old {
            own.remove(|r| r.id == *id && r.kind == IMAGE_REL);
            left.extend(old_part);
        }
        let mut element = Vec::new();
        if let Some(picture) = wanted {
            let made = added.iter().find(|(_, b)| b[..] == picture.bytes[..]);
            let part = match made {
                Some((part, _)) => part.clone(),
                None => {
                    let extension = picture.format.extension();
                    let part = (1u32..)
                        .map(|n| format!("xl/media/image{n}."))
                        .find(|stem| {
                            let taken = |name: &String| name.starts_with(stem);
                            !names.iter().any(taken) && !added.iter().any(|(n, _)| taken(n))
                        })
                        .map(|stem| format!("{stem}{extension}"))
                        .expect("some number is free");
                    if types.is_none() {
                        types = Some(read_types(&required(&mut zip, CONTENT_TYPES)?)?);
                    }
                    if let Some(types) = &mut types
                        && types.type_of(&part).is_none()
                    {
                        types.add_default(extension, picture.format.mime());
                    }
                    added.push((part.clone(), picture.bytes.to_vec()));
                    part
                }
            };
            let id = own.fresh_id();
            own.add(&id, IMAGE_REL, &relative(folder(&entry.part), &part));
            element.push(format!(
                r#"<picture xmlns:r="{R_NS}" r:id="{}"/>"#,
                escape(&id)
            ));
        }
        let replace = BTreeMap::from([("picture", element)]);
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(entry.part.clone(), xml.into_bytes());
        match there {
            Some(_) => {
                replaced.insert(rels_name, own.to_xml().into_bytes());
            }
            None => added.push((rels_name, own.to_xml().into_bytes())),
        }
    }
    if replaced.is_empty() {
        return Ok(package);
    }
    keep_named(&mut zip, &names, &replaced, &added, &mut left);
    if let Some(types) = &types {
        replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &left, added)
}

/// Takes out of `left` the parts that a relationship of the package still
/// names, as it is with `replaced` and `added`.
pub(super) fn keep_named(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    names: &[String],
    replaced: &HashMap<String, Vec<u8>>,
    added: &[(String, Vec<u8>)],
    left: &mut HashSet<String>,
) {
    let all = names.iter().chain(added.iter().map(|(name, _)| name));
    for name in all.filter(|n| n.ends_with(".rels")) {
        if left.is_empty() {
            break;
        }
        // One that goes itself keeps nothing.
        if left.contains(name) {
            continue;
        }
        let made = added.iter().find(|(n, _)| n == name).map(|(_, b)| b);
        let xml = match replaced.get(name).or(made) {
            Some(bytes) => String::from_utf8(bytes.clone()).ok(),
            None => text(zip, name),
        };
        let base = name
            .rsplit_once("_rels/")
            .map_or("", |(dir, _)| dir.trim_end_matches('/'));
        let rels = xml.and_then(|xml| Rels::parse(&xml));
        for rel in rels.iter().flat_map(Rels::all).filter(|r| !r.external) {
            left.remove(&rel.part(base));
        }
    }
}

fn read_types(xml: &str) -> Result<Types, Error> {
    Types::parse(xml).ok_or_else(|| malformed(CONTENT_TYPES))
}
