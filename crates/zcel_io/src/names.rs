//! Defined names from an xlsx package. calamine lists them without the
//! sheet each one belongs to, so they are read from the workbook part.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zcel_core::{CalcSettings, DateSystem, SheetVisibility};

use crate::Error;
use crate::archive::Archive;
use crate::layout::{attributes, elements};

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
    /// The zip entry holding it.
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
        Some(target) => target.strip_prefix('/').unwrap_or(&target).to_owned(),
        None => "xl/workbook.xml".to_owned(),
    };
    let dir = match part.rfind('/') {
        Some(i) => part[..=i].to_owned(),
        None => String::new(),
    };
    (part, dir)
}

/// The sheets of the workbook in tab order, as calamine lists them: every
/// worksheet, chart sheet and dialog sheet. A sheet whose relationship is
/// missing, or of another kind, or with a visibility we do not know, fails
/// the whole file, as it did when calamine read it.
pub(crate) fn workbook_sheets(archive: &Archive) -> Result<Vec<FileSheet>, Error> {
    let (part, dir) = workbook_part(archive);
    let Some(workbook) = archive.read_entry(&part) else {
        return Ok(Vec::new());
    };
    let (rels_dir, file) = part.rsplit_once('/').unwrap_or(("", &part));
    let rels_part = if rels_dir.is_empty() {
        format!("_rels/{file}.rels")
    } else {
        format!("{rels_dir}/_rels/{file}.rels")
    };
    let rels = archive.read_entry(&rels_part).ok_or_else(|| {
        Error::from(calamine::Error::Xlsx(calamine::XlsxError::FileNotFound(
            rels_part.clone(),
        )))
    })?;
    let targets: HashMap<String, (String, String)> = elements(&rels, "Relationship")
        .into_iter()
        .filter_map(|mut a| {
            let target = a.remove("Target").unwrap_or_default();
            let kind = a.remove("Type").unwrap_or_default();
            Some((a.remove("Id")?, (target, kind)))
        })
        .collect();
    let unrecognized = |typ: &'static str, val: String| {
        Error::from(calamine::Error::Xlsx(calamine::XlsxError::Unrecognized {
            typ,
            val,
        }))
    };
    let mut out = Vec::new();
    for sheet in elements(&workbook, "sheet") {
        let visibility = match sheet.get("state").map(String::as_str) {
            None | Some("visible") => SheetVisibility::Visible,
            Some("hidden") => SheetVisibility::Hidden,
            Some("veryHidden") => SheetVisibility::VeryHidden,
            Some(other) => return Err(unrecognized("sheet:state", other.to_owned())),
        };
        let rid = sheet
            .iter()
            .find(|(k, _)| *k == "id" || k.ends_with(":id"))
            .map(|(_, v)| v.as_str())
            .unwrap_or_default();
        let (target, kind) = targets.get(rid).ok_or_else(|| {
            Error::from(calamine::Error::Xlsx(
                calamine::XlsxError::RelationshipNotFound,
            ))
        })?;
        let entry = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("{dir}{target}"),
        };
        if !matches!(
            kind.rsplit('/').next(),
            Some("worksheet" | "chartsheet" | "dialogsheet")
        ) {
            return Err(unrecognized("sheet:type", entry));
        }
        out.push(FileSheet {
            name: sheet.get("name").cloned().unwrap_or_default(),
            visibility,
            entry,
            chart: kind.ends_with("/chartsheet"),
        });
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
