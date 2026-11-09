//! Defined names from an xlsx package. calamine lists them without the
//! sheet each one belongs to, so they are read from the workbook part.

use std::fs::File;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zcel_core::{CalcSettings, DateSystem};
use zip::ZipArchive;

use crate::layout::{attributes, read_entry};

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

/// The date system the workbook part declares: `<workbookPr date1904="1"/>`
/// for the 1904 system, else 1900.
pub(crate) fn read_date_system(path: &Path) -> DateSystem {
    let flag = || {
        let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
        let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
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
/// `calcMode="manual"`, `iterate="1"`, `iterateCount` and `iterateDelta`.
/// `None` when the part has no `calcPr`.
pub(crate) fn read_calc_settings(path: &Path) -> Option<CalcSettings> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
    let mut reader = Reader::from_str(&workbook);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "calcPr" => {
                let a = attributes(&e);
                let flag = |v: Option<&String>| v.is_some_and(|v| v == "1" || v == "true");
                let mut settings = CalcSettings::default();
                if a.get("calcMode").map(String::as_str) == Some("manual") {
                    settings.automatic = false;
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
pub(crate) fn read_active_tab(path: &Path) -> Option<usize> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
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

/// Defined names in the package at `path`, or `None` if it cannot be read.
pub fn read_defined_names(path: &Path) -> Option<Vec<FileName>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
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
