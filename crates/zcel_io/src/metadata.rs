//! Value metadata: the real kind of the newer error values. Excel writes
//! `#SPILL!`, `#CALC!` and the other errors older versions do not know as
//! `<v>#VALUE!</v>` with a `vm` attribute pointing, through
//! `xl/metadata.xml`, at a rich value in `xl/richData/rdrichvalue.xml`
//! whose `errorType` field says which error it really is.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{CellError, CellRef};
use zip::ZipArchive;

use crate::layout::{attributes, read_entry, sheet_entries};

/// The error each `vm`-tagged error cell really holds, by sheet name.
pub(crate) fn read_error_metadata(path: &Path) -> HashMap<String, HashMap<CellRef, CellError>> {
    read(path).unwrap_or_default()
}

fn read(path: &Path) -> Option<HashMap<String, HashMap<CellRef, CellError>>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let metadata = read_entry(&mut zip, "xl/metadata.xml")?;
    let structures = read_entry(&mut zip, "xl/richData/rdrichvaluestructure.xml")?;
    let values = read_entry(&mut zip, "xl/richData/rdrichvalue.xml")?;
    let errors = error_by_vm(&metadata, &structures, &values);
    if errors.is_empty() {
        return None;
    }
    let mut out = HashMap::new();
    for (name, entry) in sheet_entries(&mut zip)? {
        let Ok(file) = zip.by_name(&entry) else {
            continue;
        };
        let cells: HashMap<CellRef, CellError> = tagged_cells(BufReader::new(file))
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
    // Which structures have an `errorType` key, and at which position.
    let error_key: Vec<Option<usize>> = structure_keys(structures)
        .iter()
        .map(|keys| keys.iter().position(|k| k == "errorType"))
        .collect();
    // Each rich value: its structure and its field values.
    let rich = rich_values(values);
    let error_of_rich = |i: usize| -> Option<CellError> {
        let (structure, fields) = rich.get(i)?;
        let key = (*error_key.get(*structure)?)?;
        let code: u32 = fields.get(key)?.parse().ok()?;
        error_code(code)
    };
    let meta = Metadata::parse(metadata);
    let rich_type = meta
        .types
        .iter()
        .position(|t| t == "XLRICHVALUE")
        .map(|i| i as u32 + 1);
    let mut out = HashMap::new();
    for (i, (t, v)) in meta.values.iter().enumerate() {
        if Some(*t) != rich_type {
            continue;
        }
        let Some(rich_index) = meta.rich_blocks.get(*v as usize) else {
            continue;
        };
        if let Some(error) = error_of_rich(*rich_index as usize) {
            out.insert(i as u32 + 1, error);
        }
    }
    out
}

/// The error for a rich value's `errorType`, which counts from 0 in the
/// order ERROR.TYPE numbers them from 1.
fn error_code(code: u32) -> Option<CellError> {
    Some(match code + 1 {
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

/// Reads the error each `#VALUE!` input really stands for, patching the
/// inputs of one sheet in place.
pub(crate) fn patch_inputs(inputs: &mut [(CellRef, String)], errors: &HashMap<CellRef, CellError>) {
    for (at, input) in inputs {
        if input == CellError::Value.as_str()
            && let Some(e) = errors.get(at)
        {
            *input = e.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
