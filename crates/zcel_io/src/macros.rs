//! The VBA project of an .xlsm file. The book does not model macros, so a
//! save carries the project over from the file the book was loaded from,
//! with the code names that bind it to the workbook and its sheets.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::layout::{attributes, read_entry, sheet_entries};

pub(crate) struct Macros {
    /// `xl/vbaProject.bin`, byte for byte.
    pub project: Vec<u8>,
    /// The workbook's VBA code name, when the file names one.
    pub book_name: Option<String>,
    /// Each sheet's VBA code name, by sheet name.
    pub sheet_names: HashMap<String, String>,
}

/// The macros in the file at `path`, or `None` when it has none (or is not
/// an xlsx package at all).
pub(crate) fn read(path: &Path) -> Option<Macros> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let mut project = Vec::new();
    zip.by_name("xl/vbaProject.bin")
        .ok()?
        .read_to_end(&mut project)
        .ok()?;
    let book_name =
        read_entry(&mut zip, "xl/workbook.xml").and_then(|xml| code_name(&xml, "workbookPr"));
    let mut sheet_names = HashMap::new();
    for (name, entry) in sheet_entries(&mut zip).unwrap_or_default() {
        let Ok(file) = zip.by_name(&entry) else {
            continue;
        };
        if let Some(code) = sheet_code_name(BufReader::new(file)) {
            sheet_names.insert(name, code);
        }
    }
    Some(Macros {
        project,
        book_name,
        sheet_names,
    })
}

/// The `codeName` attribute of the first `tag` element in `xml`.
fn code_name(xml: &str, tag: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == tag => {
                return attributes(&e).remove("codeName");
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

/// `<sheetPr codeName>` comes before the cell data, so reading stops there.
fn sheet_code_name(source: impl BufRead) -> Option<String> {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "sheetPr" => return attributes(&e).remove("codeName"),
                "dimension" | "sheetViews" | "sheetData" => return None,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
        buf.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_names_come_from_workbook_and_sheet_properties() {
        let workbook = r#"<workbook><workbookPr codeName="ThisWorkbook" date1904="0"/></workbook>"#;
        assert_eq!(
            code_name(workbook, "workbookPr").as_deref(),
            Some("ThisWorkbook")
        );
        assert_eq!(
            code_name("<workbook><workbookPr/></workbook>", "workbookPr"),
            None
        );

        let sheet = r#"<worksheet><sheetPr codeName="Budget"><tabColor rgb="FF00FF00"/></sheetPr><dimension ref="A1"/><sheetData/></worksheet>"#;
        assert_eq!(sheet_code_name(sheet.as_bytes()).as_deref(), Some("Budget"));
        let plain = r#"<worksheet><dimension ref="A1"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData></worksheet>"#;
        assert_eq!(sheet_code_name(plain.as_bytes()), None);
    }
}
