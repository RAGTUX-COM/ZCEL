//! Defined names from an xlsx package, with the sheet each one belongs to,
//! read from the workbook part.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zcel_core::{CalcSettings, DateSystem, RefStyle, SheetVisibility};

use crate::Error;
use crate::archive::Archive;
use crate::layout::{attributes, elements};
use crate::package::resolve;

/// A defined name as the file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName {
    pub name: String,
    /// The worksheet the name belongs to, by name; `None` for the book.
    pub sheet: Option<String>,
    /// The definition, without a leading `=`.
    pub formula: String,
    /// Hidden from name lists.
    pub hidden: bool,
    pub comment: Option<String>,
}

/// A sheet the workbook part lists.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FileSheet {
    pub name: String,
    pub visibility: SheetVisibility,
    /// The zip entry holding it; empty when the package has none, as of a
    /// damaged one.
    pub entry: String,
    /// It is a chart sheet, which has no cells.
    pub chart: bool,
}

/// The workbook part the package's relationships name, and the
/// directory its parts are in (with a trailing `/`).
pub(crate) fn workbook_part(archive: &Archive) -> (String, String) {
    let target = archive.read_entry("_rels/.rels").and_then(|rels| {
        elements(&rels, "Relationship")
            .into_iter()
            .find(|a| {
                a.get("Type")
                    .is_some_and(|t| t.ends_with("/relationships/officeDocument"))
            })
            .and_then(|mut a| a.remove("Target"))
    });
    let part = match target {
        Some(target) => resolve("", &target),
        None => "xl/workbook.xml".to_owned(),
    };
    let dir = match part.rfind('/') {
        Some(i) => part[..=i].to_owned(),
        None => String::new(),
    };
    (part, dir)
}

/// The sheets of the workbook in tab order, every worksheet, chart sheet
/// and dialog sheet. A sheet whose part is not there has none, as in a file
/// Excel repaired, unless that is so of all. One whose relationship is of
/// another kind, or with a visibility we do not know, fails the whole file.
pub(crate) fn workbook_sheets(archive: &Archive) -> Result<Vec<FileSheet>, Error> {
    let (part, dir) = workbook_part(archive);
    let Some(workbook) = archive.read_entry(&part) else {
        // Named, as damaged parts are of a file that does open.
        return match archive.index_of(&part) {
            Some(_) => Err(Error::Corrupt(format!("its part {part} cannot be read"))),
            None => Ok(Vec::new()),
        };
    };
    let (rels_dir, file) = part.rsplit_once('/').unwrap_or(("", &part));
    let rels_part = if rels_dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{rels_dir}/_rels/{file}.rels")
    };
    let rels = archive
        .read_entry(&rels_part)
        .ok_or_else(|| Error::Xlsx(format!("the package has no {rels_part}")))?;
    // Of several with one id the first counts, as in a save.
    let mut targets: HashMap<String, (String, String)> = HashMap::new();
    for mut a in elements(&rels, "Relationship") {
        let target = a.remove("Target").unwrap_or_default();
        let kind = a.remove("Type").unwrap_or_default();
        if let Some(id) = a.remove("Id") {
            targets.entry(id).or_insert((target, kind));
        }
    }
    let unrecognized =
        |what: &str, value: &str| Error::Xlsx(format!("a sheet has an unknown {what}: {value}"));
    let mut out = Vec::new();
    for sheet in elements(&workbook, "sheet") {
        let visibility = match sheet.get("state").map(String::as_str) {
            None | Some("visible") => SheetVisibility::Visible,
            Some("hidden") => SheetVisibility::Hidden,
            Some("veryHidden") => SheetVisibility::VeryHidden,
            Some(other) => return Err(unrecognized("visibility", other)),
        };
        let rid = sheet
            .iter()
            .find(|(k, _)| *k == "id" || k.ends_with(":id"))
            .map(|(_, v)| v.as_str())
            .unwrap_or_default();
        let Some((target, kind)) = targets.get(rid) else {
            out.push(FileSheet {
                name: sheet.get("name").cloned().unwrap_or_default(),
                visibility,
                entry: String::new(),
                chart: false,
            });
            continue;
        };
        let entry = resolve(&dir, target);
        if !matches!(
            kind.rsplit('/').next(),
            Some("worksheet" | "chartsheet" | "dialogsheet")
        ) {
            return Err(unrecognized("kind", kind));
        }
        out.push(FileSheet {
            name: sheet.get("name").cloned().unwrap_or_default(),
            visibility,
            entry,
            chart: kind.ends_with("/chartsheet"),
        });
    }
    if !out.is_empty() && out.iter().all(|s| archive.index_of(&s.entry).is_none()) {
        return Err(Error::Corrupt("none of its sheets is in it".to_owned()));
    }
    Ok(out)
}

/// The date system the workbook part declares: `<workbookPr date1904="1"/>`
/// for the 1904 system, else 1900.
pub(crate) fn read_date_system(archive: &Archive) -> DateSystem {
    let flag = || {
        let workbook = archive.read_entry("xl/workbook.xml")?;
        let mut reader = Reader::from_str(&workbook);
        loop {
            match reader.read_event() {
                Ok(Event::Start(e) | Event::Empty(e))
                    if e.local_name().as_ref() == "workbookPr" =>
                {
                    return attributes(&e).remove("date1904");
                }
                // Sheets come after the properties, so stop there.
                Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "sheets" => {
                    return None;
                }
                Ok(Event::Eof) | Err(_) => return None,
                _ => {}
            }
        }
    };
    match flag().as_deref() {
        Some("1" | "true") => DateSystem::From1904,
        _ => DateSystem::From1900,
    }
}

/// Whether numbers are stored as displayed (`fullPrecision="0"`) and the
/// reference style (`refMode`), as the workbook part's `<calcPr>` has
/// them.
pub(crate) fn read_precision_and_style(archive: &Archive) -> (bool, RefStyle) {
    let workbook = archive.read_entry("xl/workbook.xml");
    let mut reader = Reader::from_str(workbook.as_deref().unwrap_or_default());
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "calcPr" => {
                let a = attributes(&e);
                let full = a.get("fullPrecision").map(String::as_str);
                let style = match a.get("refMode").map(String::as_str) {
                    Some("R1C1") => RefStyle::R1C1,
                    _ => RefStyle::A1,
                };
                return (matches!(full, Some("0" | "false")), style);
            }
            Ok(Event::Eof) | Err(_) => return (false, RefStyle::A1),
            _ => {}
        }
    }
}

/// The calculation options the workbook part declares in `<calcPr>`:
/// `calcMode="manual"` or `"autoNoTable"`, `iterate="1"`, `iterateCount`
/// and `iterateDelta`.
/// `None` when the part has no `calcPr`.
pub(crate) fn read_calc_settings(archive: &Archive) -> Option<CalcSettings> {
    let workbook = archive.read_entry("xl/workbook.xml")?;
    let mut reader = Reader::from_str(&workbook);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "calcPr" => {
                let a = attributes(&e);
                let flag = |v: Option<&String>| v.is_some_and(|v| v == "1" || v == "true");
                let mut settings = CalcSettings::default();
                match a.get("calcMode").map(String::as_str) {
                    Some("manual") => settings.automatic = false,
                    Some("autoNoTable") => settings.tables_on_request = true,
                    _ => {}
                }
                settings.iterative = flag(a.get("iterate"));
                if let Some(n) = a.get("iterateCount").and_then(|v| v.parse().ok()) {
                    settings.max_iterations = n;
                }
                if let Some(d) = a.get("iterateDelta").and_then(|v| v.parse().ok()) {
                    settings.max_change = d;
                }
                return Some(settings);
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// The index of the sheet the workbook part says was in front
/// (`<workbookView activeTab>`); `None` when it does not say.
pub(crate) fn read_active_tab(archive: &Archive) -> Option<usize> {
    let workbook = archive.read_entry("xl/workbook.xml")?;
    let mut reader = Reader::from_str(&workbook);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "workbookView" => {
                return attributes(&e).get("activeTab")?.parse().ok();
            }
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "sheets" => {
                return None;
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// Defined names in the package, or `None` if it cannot be read.
pub(crate) fn read_defined_names(archive: &Archive) -> Option<Vec<FileName>> {
    let workbook = archive.read_entry("xl/workbook.xml")?;
    Some(defined_names(&workbook))
}

/// Defined names in a workbook part. `localSheetId` counts `<sheet>`
/// elements in order, so it is resolved to that sheet's name.
fn defined_names(xml: &str) -> Vec<FileName> {
    let mut reader = Reader::from_str(xml);
    let mut sheets: Vec<String> = Vec::new();
    let mut out = Vec::new();
    // The name being read: its attributes, sheet index and text so far.
    struct Open {
        name: String,
        local: Option<usize>,
        hidden: bool,
        comment: Option<String>,
        text: String,
    }
    let mut open: Option<Open> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "sheet" => {
                sheets.push(attributes(&e).remove("name").unwrap_or_default());
            }
            Ok(Event::Start(e)) if e.local_name().as_ref() == "definedName" => {
                let mut a = attributes(&e);
                let local = a.get("localSheetId").and_then(|v| v.parse().ok());
                let hidden = a.get("hidden").is_some_and(|v| v == "1" || v == "true");
                let comment = a.remove("comment").filter(|c| !c.is_empty());
                open = a.remove("name").map(|name| Open {
                    name,
                    local,
                    hidden,
                    comment,
                    text: String::new(),
                });
            }
            Ok(Event::Text(t)) => {
                if let Some(open) = &mut open {
                    open.text.push_str(&t.xml10_content());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(open) = &mut open {
                    if let Ok(Some(c)) = r.resolve_char_ref() {
                        open.text.push(c);
                    } else if let Some(s) = resolve_predefined_entity(&r.xml10_content()) {
                        open.text.push_str(s);
                    }
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "definedName" => {
                let Some(Open {
                    name,
                    local,
                    hidden,
                    comment,
                    text,
                }) = open.take()
                else {
                    continue;
                };
                let sheet = match local {
                    Some(i) => match sheets.get(i) {
                        Some(sheet) => Some(sheet.clone()),
                        None => continue,
                    },
                    None => None,
                };
                let formula = text.strip_prefix('=').unwrap_or(&text).to_owned();
                out.push(FileName {
                    name,
                    sheet,
                    formula,
                    hidden,
                    comment,
                });
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_book_and_sheet_names() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
            <workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
                xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
            <sheets><sheet name="Budget" sheetId="1" r:id="rId1"/>
                <sheet name="Q1 Data" sheetId="2" r:id="rId2"/></sheets>
            <definedNames>
                <definedName name="_xlnm._FilterDatabase" localSheetId="0" hidden="1">Budget!$A$1:$B$4</definedName>
                <definedName name="Label">"Q1 &amp; Q2"&amp;Budget!$A$1</definedName>
                <definedName name="Rate" localSheetId="1">'Q1 Data'!$B$1</definedName>
                <definedName name="Stray" localSheetId="7">1</definedName>
            </definedNames></workbook>"#;
        let name = |name: &str, sheet: Option<&str>, formula: &str| FileName {
            name: name.into(),
            sheet: sheet.map(Into::into),
            formula: formula.into(),
            hidden: false,
            comment: None,
        };
        assert_eq!(
            defined_names(xml),
            [
                FileName {
                    hidden: true,
                    ..name("_xlnm._FilterDatabase", Some("Budget"), "Budget!$A$1:$B$4")
                },
                name("Label", None, "\"Q1 & Q2\"&Budget!$A$1"),
                name("Rate", Some("Q1 Data"), "'Q1 Data'!$B$1"),
            ]
        );
    }
}
