//! Tables (`xl/tables/tableN.xml`) and the cached cells of other
//! workbooks (`xl/externalLinks/externalLinkN.xml`), read for structured
//! and external references. Both kinds of part pass through a save
//! unchanged; the book only reads them.

use std::collections::HashMap;
use std::fs::File;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{
    CellRange, CellRef, CellValue, ExternalBook, ExternalSheet, SheetId, Table, TableColumn,
    TableStyleInfo,
};
use zip::ZipArchive;

use crate::layout::{attributes, elements, read_entry, sheet_entries};

/// A table as read from a sheet's table parts.
pub struct FileTable {
    pub table: Table,
}

/// Every table in the package, with the name of the sheet holding it.
pub fn read_tables(path: &Path, sheet_named: &dyn Fn(&str) -> Option<SheetId>) -> Vec<FileTable> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return Vec::new();
    };
    let Some(entries) = sheet_entries(&mut zip) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (sheet_name, entry) in entries {
        let Some(sheet) = sheet_named(&sheet_name) else {
            continue;
        };
        for target in related_parts(&mut zip, &entry, "/table") {
            let Some(xml) = read_entry(&mut zip, &target) else {
                continue;
            };
            if let Some(table) = parse_table(&xml, sheet) {
                out.push(FileTable { table });
            }
        }
    }
    out
}

/// `A3:D7` or `B2` as a range.
fn parse_range(text: &str) -> Option<CellRange> {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    Some(CellRange::new(a.parse().ok()?, b.parse().ok()?))
}

/// The targets of a part's relationships whose type ends in `kind`, as
/// zip entry names.
fn related_parts(zip: &mut ZipArchive<File>, entry: &str, kind: &str) -> Vec<String> {
    let (dir, file) = entry.rsplit_once('/').unwrap_or(("", entry));
    let rels_entry = format!("{dir}/_rels/{file}.rels");
    let Some(rels) = read_entry(zip, &rels_entry) else {
        return Vec::new();
    };
    elements(&rels, "Relationship")
        .into_iter()
        .filter(|a| a.get("Type").is_some_and(|t| t.ends_with(kind)))
        .filter_map(|mut a| a.remove("Target"))
        .map(|target| resolve_target(dir, &target))
        .collect()
}

/// A relationship target as a zip entry name: absolute targets as they
/// are, relative ones from the part's directory, `..` resolved.
fn resolve_target(dir: &str, target: &str) -> String {
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_owned();
    }
    let mut parts: Vec<&str> = dir.split('/').filter(|p| !p.is_empty()).collect();
    for piece in target.split('/') {
        match piece {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/")
}

fn parse_table(xml: &str, sheet: SheetId) -> Option<Table> {
    let mut reader = Reader::from_str(xml);
    let mut table: Option<Table> = None;
    let mut columns = Vec::new();
    let mut style = None;
    let mut in_formula = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "table" => {
                    let mut a = attributes(&e);
                    let range = parse_range(a.get("ref")?)?;
                    let name = a.remove("name")?;
                    let display_name = a.remove("displayName").unwrap_or_else(|| name.clone());
                    let header_rows = a
                        .get("headerRowCount")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);
                    let totals_rows = a
                        .get("totalsRowCount")
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    table = Some(Table {
                        sheet,
                        name,
                        display_name,
                        range,
                        header_rows,
                        totals_rows,
                        columns: Vec::new(),
                        style: None,
                    });
                }
                "tableColumn" => {
                    let mut a = attributes(&e);
                    columns.push(TableColumn {
                        name: a.remove("name").unwrap_or_default(),
                        totals_label: a.remove("totalsRowLabel"),
                        totals_function: a.remove("totalsRowFunction"),
                        calculated_formula: None,
                    });
                }
                "calculatedColumnFormula" => in_formula = true,
                "tableStyleInfo" => {
                    let a = attributes(&e);
                    let flag = |k: &str| a.get(k).is_some_and(|v| v == "1" || v == "true");
                    style = Some(TableStyleInfo {
                        name: a.get("name").cloned().unwrap_or_default(),
                        first_column: flag("showFirstColumn"),
                        last_column: flag("showLastColumn"),
                        row_stripes: flag("showRowStripes"),
                        column_stripes: flag("showColumnStripes"),
                    });
                }
                _ => {}
            },
            Ok(Event::Text(t)) if in_formula => {
                if let Some(column) = columns.last_mut() {
                    let text = t.xml10_content().into_owned();
                    let text = crate::arrays::strip_prefixes(&text);
                    column.calculated_formula = Some(text);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "calculatedColumnFormula" => {
                in_formula = false;
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    let mut table = table?;
    table.columns = columns;
    table.style = style;
    Some(table)
}

/// The other workbooks the package links to, in the order formulas
/// number them (`[1]`, `[2]`), with the cells it cached from them.
pub fn read_external_books(path: &Path) -> Vec<ExternalBook> {
    let Ok(file) = File::open(path) else {
        return Vec::new();
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return Vec::new();
    };
    let Some(workbook) = read_entry(&mut zip, "xl/workbook.xml") else {
        return Vec::new();
    };
    let Some(rels) = read_entry(&mut zip, "xl/_rels/workbook.xml.rels") else {
        return Vec::new();
    };
    let targets: HashMap<String, String> = elements(&rels, "Relationship")
        .into_iter()
        .filter_map(|mut a| Some((a.remove("Id")?, a.remove("Target")?)))
        .collect();
    let mut out = Vec::new();
    for reference in elements(&workbook, "externalReference") {
        let Some(target) = reference
            .iter()
            .find(|(k, _)| k.ends_with(":id"))
            .and_then(|(_, id)| targets.get(id))
        else {
            continue;
        };
        let entry = resolve_target("xl", target);
        let name = external_book_name(&mut zip, &entry).unwrap_or_default();
        let sheets = read_entry(&mut zip, &entry)
            .map(|xml| parse_external_sheets(&xml))
            .unwrap_or_default();
        out.push(ExternalBook { name, sheets });
    }
    out
}

/// The file name of an external link's workbook, from its relationships.
fn external_book_name(zip: &mut ZipArchive<File>, entry: &str) -> Option<String> {
    let (dir, file) = entry.rsplit_once('/')?;
    let rels = read_entry(zip, &format!("{dir}/_rels/{file}.rels"))?;
    let target = elements(&rels, "Relationship")
        .into_iter()
        .find(|a| {
            a.get("Type")
                .is_some_and(|t| t.ends_with("/externalLinkPath"))
        })
        .and_then(|mut a| a.remove("Target"))?;
    let name = target.rsplit('/').next().unwrap_or(&target);
    // Paths come percent-encoded in some files.
    Some(name.replace("%20", " "))
}

fn parse_external_sheets(xml: &str) -> Vec<ExternalSheet> {
    let mut reader = Reader::from_str(xml);
    let mut sheets: Vec<ExternalSheet> = Vec::new();
    let mut current: Option<usize> = None;
    let mut cell: Option<(CellRef, String)> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "sheetName" => {
                    let mut a = attributes(&e);
                    sheets.push(ExternalSheet {
                        name: a.remove("val").unwrap_or_default(),
                        ..ExternalSheet::default()
                    });
                }
                "sheetData" => {
                    let a = attributes(&e);
                    current = a.get("sheetId").and_then(|v| v.parse().ok());
                    if let Some(sheet) = current.and_then(|i| sheets.get_mut(i)) {
                        sheet.missing = a.get("refreshError").is_some_and(|v| v == "1");
                    }
                }
                "cell" => {
                    let a = attributes(&e);
                    cell = a
                        .get("r")
                        .and_then(|r| r.parse().ok())
                        .map(|at| (at, a.get("t").cloned().unwrap_or_default()));
                    text.clear();
                }
                _ => {}
            },
            Ok(Event::Text(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::End(e)) if e.local_name().as_ref() == "cell" => {
                if let (Some((at, kind)), Some(sheet)) =
                    (cell.take(), current.and_then(|i| sheets.get_mut(i)))
                {
                    let value = match kind.as_str() {
                        "str" | "s" | "inlineStr" => CellValue::Text(text.clone()),
                        "b" => CellValue::Bool(text.trim() == "1"),
                        "e" => CellValue::parse_input(text.trim())
                            .filter(|v| matches!(v, CellValue::Error(_)))
                            .unwrap_or(CellValue::Error(zcel_core::CellError::Ref)),
                        _ => match text.trim().parse::<f64>() {
                            Ok(n) => CellValue::Number(n),
                            Err(_) => CellValue::Text(text.clone()),
                        },
                    };
                    sheet.cells.insert(at, value);
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
    }
    sheets
}
