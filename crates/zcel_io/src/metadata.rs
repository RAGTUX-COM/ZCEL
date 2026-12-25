//! Value metadata: the real kind of the newer error values. Excel writes
//! `#SPILL!`, `#CALC!` and the other errors older versions do not know as
//! `<v>#VALUE!</v>` with a `vm` attribute pointing, through
//! `xl/metadata.xml`, at a rich value in `xl/richData/rdrichvalue.xml`
//! whose `errorType` field says which error it really is. A picture in a
//! cell is saved so too: its value names an image by its place among the
//! relationships of `xl/richData/richValueRel.xml`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{CellError, CellPicture, CellRef, Picture};

use crate::archive::Archive;
use crate::layout::attributes;

/// The error behind each `vm` index the package's error cells use; empty
/// when it has none of the newer errors.
pub(crate) fn errors_by_vm(archive: &Archive) -> HashMap<u32, CellError> {
    let read = || {
        let metadata = archive.read_entry("xl/metadata.xml")?;
        let structures = archive.read_entry("xl/richData/rdrichvaluestructure.xml")?;
        let values = archive.read_entry("xl/richData/rdrichvalue.xml")?;
        Some(error_by_vm(&metadata, &structures, &values))
    };
    read().unwrap_or_default()
}

/// Errors of cells, by sheet name.
pub type SheetErrors = HashMap<String, HashMap<CellRef, CellError>>;

/// The picture behind each `vm` index the package's cells use; empty when
/// none has one.
pub(crate) fn pictures_by_vm(archive: &Archive) -> HashMap<u32, Arc<CellPicture>> {
    let read = || {
        let images = images(archive)?;
        let metadata = Metadata::parse(&archive.read_entry("xl/metadata.xml")?);
        let keys = structure_keys(&archive.read_entry("xl/richData/rdrichvaluestructure.xml")?);
        let values: Vec<_> = rich_values(&archive.read_entry("xl/richData/rdrichvalue.xml")?)
            .into_iter()
            .map(|(structure, fields)| {
                let keys = keys.get(structure)?;
                let field = |name: &str| fields.get(keys.iter().position(|k| k == name)?);
                let image: usize = field(LOCAL_IMAGE)?.parse().ok()?;
                Some(Arc::new(CellPicture {
                    image: images.get(image)?.clone()?,
                    alt: field("Text").cloned().unwrap_or_default(),
                }))
            })
            .collect();
        let by_vm = metadata.rich_by_vm();
        let shown = by_vm.into_iter().filter_map(|(vm, i)| {
            let picture = values.get(i)?.clone()?;
            Some((vm, picture))
        });
        Some(shown.collect())
    };
    read().unwrap_or_default()
}

/// The key of a rich value whose image the workbook holds.
const LOCAL_IMAGE: &str = "_rvRel:LocalImageIdentifier";

/// The images of `richValueRel.xml`, in order.
fn images(archive: &Archive) -> Option<Vec<Option<Arc<Picture>>>> {
    let list = archive.read_entry("xl/richData/richValueRel.xml")?;
    let rels = archive.read_entry("xl/richData/_rels/richValueRel.xml.rels")?;
    let elements = |xml: &str, name: &str| {
        let mut reader = Reader::from_str(xml);
        let mut out = Vec::new();
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == name => {
                    out.push(attributes(&e));
                }
                Ok(Event::Eof) | Err(_) => return out,
                _ => {}
            }
        }
    };
    let targets: HashMap<String, String> = elements(&rels, "Relationship")
        .into_iter()
        .filter(|a| a.get("TargetMode").is_none_or(|m| m != "External"))
        .filter_map(|mut a| Some((a.remove("Id")?, a.remove("Target")?)))
        .collect();
    let mut read: HashMap<String, Option<Arc<Picture>>> = HashMap::new();
    let images = elements(&list, "rel").into_iter().map(|a| {
        let id = a
            .iter()
            .find(|(k, _)| k.rsplit(':').next() == Some("id"))?
            .1;
        let target = targets.get(id)?;
        let part = match target.strip_prefix('/') {
            Some(whole) => whole.to_owned(),
            None => match target.strip_prefix("../") {
                Some(rest) => format!("xl/{rest}"),
                None => format!("xl/richData/{target}"),
            },
        };
        let picture = read.entry(part).or_insert_with_key(|part| {
            let bytes = archive.stream(part, |r| {
                let mut bytes = Vec::new();
                r.read_to_end(&mut bytes).ok()?;
                Some(bytes)
            })??;
            let extension = part.rsplit_once('.').map(|(_, e)| e);
            Picture::from_bytes(bytes, extension).map(Arc::new)
        });
        picture.clone()
    });
    Some(images.collect())
}

/// The error each `vm`-tagged error cell of the package at `path` really
/// holds, by sheet name.
pub(crate) fn read_error_metadata(path: &Path) -> SheetErrors {
    read(path).unwrap_or_default()
}

fn read(path: &Path) -> Option<SheetErrors> {
    let archive = Archive::open(path).ok()?;
    let errors = errors_by_vm(&archive);
    if errors.is_empty() {
        return None;
    }
    let mut out = HashMap::new();
    for (name, entry) in archive.sheet_entries()? {
        let Some(xml) = archive.read_entry(&entry) else {
            continue;
        };
        let cells: HashMap<CellRef, CellError> = tagged_cells(xml.as_bytes())
            .into_iter()
            .filter_map(|(at, vm)| Some((at, *errors.get(&vm)?)))
            .collect();
        if !cells.is_empty() {
            out.insert(name, cells);
        }
    }
    Some(out)
}

/// The error behind each `vm` index (1-based, as cells use it).
fn error_by_vm(metadata: &str, structures: &str, values: &str) -> HashMap<u32, CellError> {
    let errors = rich_errors(structures, values);
    let meta = Metadata::parse(metadata);
    meta.rich_by_vm()
        .into_iter()
        .filter_map(|(vm, i)| Some((vm, (*errors.get(i)?)?)))
        .collect()
}

/// The error each rich value of a file is, if it is one.
pub(crate) fn rich_errors(structures: &str, values: &str) -> Vec<Option<CellError>> {
    // Which structures have an `errorType` key, and at which position.
    let error_key: Vec<Option<usize>> = structure_keys(structures)
        .iter()
        .map(|keys| keys.iter().position(|k| k == "errorType"))
        .collect();
    rich_values(values)
        .iter()
        .map(|(structure, fields)| {
            let key = (*error_key.get(*structure)?)?;
            error_code(fields.get(key)?.parse().ok()?)
        })
        .collect()
}

/// The error for a rich value's `errorType`, which counts from 0 in the
/// order ERROR.TYPE numbers them from 1.
fn error_code(code: u32) -> Option<CellError> {
    Some(match code.checked_add(1)? {
        1 => CellError::Null,
        2 => CellError::Div0,
        3 => CellError::Value,
        4 => CellError::Ref,
        5 => CellError::Name,
        6 => CellError::Num,
        7 => CellError::NA,
        8 => CellError::GettingData,
        9 => CellError::Spill,
        10 => CellError::Connect,
        11 => CellError::Blocked,
        12 => CellError::Unknown,
        13 => CellError::Field,
        14 => CellError::Calc,
        _ => return None,
    })
}

/// The `errorType` of an error older versions do not know, which a cell
/// has as a rich value; `None` for the others.
pub(crate) fn rich_error_code(e: CellError) -> Option<u32> {
    (8..14).find(|code| error_code(*code) == Some(e))
}

/// What `xl/metadata.xml` says: the metadata types in order, the rich
/// value index of each `XLRICHVALUE` block, and each value metadata
/// record as `(type, block)`.
#[derive(Default)]
struct Metadata {
    types: Vec<String>,
    rich_blocks: Vec<u32>,
    values: Vec<(u32, u32)>,
}

impl Metadata {
    /// The rich value each `vm` index (1-based) stands for, of those that
    /// stand for one.
    fn rich_by_vm(&self) -> Vec<(u32, usize)> {
        let rich_type = self
            .types
            .iter()
            .position(|t| t == "XLRICHVALUE")
            .map(|i| i as u32 + 1);
        self.values
            .iter()
            .enumerate()
            .filter(|(_, (t, _))| Some(*t) == rich_type)
            .filter_map(|(i, (_, v))| {
                Some((i as u32 + 1, *self.rich_blocks.get(*v as usize)? as usize))
            })
            .collect()
    }

    fn parse(xml: &str) -> Self {
        let mut reader = Reader::from_str(xml);
        let mut out = Self::default();
        let (mut in_future_rich, mut in_values) = (false, false);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e)) => {
                    let a = attributes(&e);
                    match e.local_name().as_ref() {
                        "metadataType" => out.types.extend(a.get("name").cloned()),
                        "futureMetadata" => {
                            in_future_rich =
                                a.get("name").map(String::as_str) == Some("XLRICHVALUE");
                        }
                        "valueMetadata" => in_values = true,
                        "rvb" if in_future_rich => {
                            out.rich_blocks
                                .extend(a.get("i").and_then(|i| i.parse::<u32>().ok()));
                        }
                        "rc" if in_values => {
                            if let (Some(t), Some(v)) = (
                                a.get("t").and_then(|t| t.parse().ok()),
                                a.get("v").and_then(|v| v.parse().ok()),
                            ) {
                                out.values.push((t, v));
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::End(e)) => match e.local_name().as_ref() {
                    "futureMetadata" => in_future_rich = false,
                    "valueMetadata" => in_values = false,
                    _ => {}
                },
                Ok(Event::Eof) | Err(_) => return out,
                _ => {}
            }
        }
    }
}

/// The key names of each `<s>` structure, in order.
fn structure_keys(xml: &str) -> Vec<Vec<String>> {
    let mut reader = Reader::from_str(xml);
    let mut out: Vec<Vec<String>> = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "s" => out.push(Vec::new()),
                "k" => {
                    if let (Some(last), Some(name)) = (out.last_mut(), attributes(&e).remove("n")) {
                        last.push(name);
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// Each `<rv>`: its structure index and its `<v>` texts.
fn rich_values(xml: &str) -> Vec<(usize, Vec<String>)> {
    let mut reader = Reader::from_str(xml);
    let mut out: Vec<(usize, Vec<String>)> = Vec::new();
    let mut in_value = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "rv" => {
                    let s = attributes(&e)
                        .get("s")
                        .and_then(|s| s.parse().ok())
                        .unwrap_or(0);
                    out.push((s, Vec::new()));
                }
                "v" => {
                    in_value = true;
                    if let Some(last) = out.last_mut() {
                        last.1.push(String::new());
                    }
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_value => {
                if let Some(v) = out.last_mut().and_then(|(_, v)| v.last_mut()) {
                    v.push_str(&t.xml10_content());
                }
            }
            Ok(Event::GeneralRef(r)) if in_value => {
                if let Some(v) = out.last_mut().and_then(|(_, v)| v.last_mut()) {
                    crate::cells::push_reference(v, &r);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "v" => in_value = false,
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// Error cells carrying value metadata, with their `vm` index.
fn tagged_cells(source: impl std::io::BufRead) -> Vec<(CellRef, u32)> {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "c" => {
                let a = attributes(&e);
                if a.get("t").map(String::as_str) == Some("e")
                    && let (Some(at), Some(vm)) = (
                        a.get("r").and_then(|r| r.parse::<CellRef>().ok()),
                        a.get("vm").and_then(|v| v.parse().ok()),
                    )
                {
                    out.push((at, vm));
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "sheetData" => return out,
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
        buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_greatest_error_code_is_none() {
        assert_eq!(error_code(u32::MAX), None);
        assert_eq!(error_code(0), Some(CellError::Null));
    }

    #[test]
    fn maps_vm_indexes_to_errors() {
        let metadata = r#"<metadata><metadataTypes count="2"><metadataType name="XLDAPR"/><metadataType name="XLRICHVALUE"/></metadataTypes>
            <futureMetadata name="XLDAPR" count="1"><bk><extLst><ext><xda:dynamicArrayProperties fDynamic="1"/></ext></extLst></bk></futureMetadata>
            <futureMetadata name="XLRICHVALUE" count="2"><bk><extLst><ext><xlrd:rvb i="0"/></ext></extLst></bk><bk><extLst><ext><xlrd:rvb i="1"/></ext></extLst></bk></futureMetadata>
            <cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata>
            <valueMetadata count="2"><bk><rc t="2" v="0"/></bk><bk><rc t="2" v="1"/></bk></valueMetadata></metadata>"#;
        let structures = r#"<rvStructures count="2"><s t="_error"><k n="colOffset" t="i"/><k n="errorType" t="i"/><k n="rwOffset" t="i"/><k n="subType" t="i"/></s><s t="_error"><k n="errorType" t="i"/><k n="subType" t="i"/></s></rvStructures>"#;
        let values = r#"<rvData count="2"><rv s="0"><v>0</v><v>8</v><v>2</v><v>1</v></rv><rv s="1"><v>13</v><v>3</v></rv></rvData>"#;
        let errors = error_by_vm(metadata, structures, values);
        assert_eq!(errors.get(&1), Some(&CellError::Spill));
        assert_eq!(errors.get(&2), Some(&CellError::Calc));
        assert_eq!(errors.get(&3), None);
        let sheet = r#"<worksheet><sheetData><row r="1"><c r="A1" t="e" vm="1"><f>x</f><v>#VALUE!</v></c><c r="B1" t="e"><v>#N/A</v></c><c r="C1" vm="2"><v>3</v></c></row></sheetData></worksheet>"#;
        assert_eq!(
            tagged_cells(sheet.as_bytes()),
            vec![("A1".parse().unwrap(), 1)]
        );
    }
}
