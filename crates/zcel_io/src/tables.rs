//! Tables (`xl/tables/tableN.xml`), the table styles a file defines, and
//! the cached cells of other workbooks
//! (`xl/externalLinks/externalLinkN.xml`), read for structured and
//! external references and for drawing tables. Saving writes the table
//! parts from the book (see `package/tables.rs`); external links pass
//! through unchanged.

use std::collections::HashMap;

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{
    CellRange, CellRef, CellValue, ExternalBook, ExternalSheet, SheetId, Table, TableColumn,
    TableElement, TableLooks, TableStyleDef, TableStyleInfo,
};

use crate::archive::Archive;
use crate::layout::{attributes, elements};

/// A table as read from a sheet's table parts.
pub struct FileTable {
    pub table: Table,
}

/// Every table in the package, with the name of the sheet holding it.
pub(crate) fn read_tables(
    archive: &Archive,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) -> Vec<FileTable> {
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = crate::styles::Palette::new(&styles, theme.as_deref());
    let dxfs = crate::styles::dxf_filter_colors(&styles, &palette);
    let Some(entries) = archive.sheet_entries() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (sheet_name, entry) in entries {
        let Some(sheet) = sheet_named(&sheet_name) else {
            continue;
        };
        for target in related_parts(archive, &entry, "/table") {
            let Some(xml) = archive.read_entry(&target) else {
                continue;
            };
            if let Some(table) = parse_table(&xml, sheet, &dxfs) {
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
fn related_parts(archive: &Archive, entry: &str, kind: &str) -> Vec<String> {
    let (dir, file) = entry.rsplit_once('/').unwrap_or(("", entry));
    let rels_entry = format!("{dir}/_rels/{file}.rels");
    let Some(rels) = archive.read_entry(&rels_entry) else {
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

pub(crate) fn parse_table(
    xml: &str,
    sheet: SheetId,
    dxfs: &[Option<zcel_core::Color>],
) -> Option<Table> {
    let mut reader = Reader::from_str(xml);
    let mut table: Option<Table> = None;
    let mut columns = Vec::new();
    let mut style = None;
    // Inside a column's calculated formula (true) or totals formula, and
    // its text so far.
    let mut in_formula: Option<bool> = None;
    let mut formula_text = String::new();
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
                    let mut t = Table::new(sheet, &name, range, Vec::new());
                    t.id = a.get("id").and_then(|v| v.parse().ok()).unwrap_or(0);
                    t.display_name = display_name;
                    t.header_rows = header_rows;
                    t.totals_rows = totals_rows;
                    table = Some(t);
                }
                "tableColumn" => {
                    let mut a = attributes(&e);
                    columns.push(TableColumn {
                        id: a.get("id").and_then(|v| v.parse().ok()).unwrap_or(0),
                        name: a.remove("name").unwrap_or_default(),
                        totals_label: a.remove("totalsRowLabel"),
                        totals_function: a.remove("totalsRowFunction"),
                        calculated_formula: None,
                        totals_formula: None,
                    });
                }
                "calculatedColumnFormula" => {
                    in_formula = Some(true);
                    formula_text.clear();
                }
                "totalsRowFormula" => {
                    in_formula = Some(false);
                    formula_text.clear();
                }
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
            Ok(Event::Text(t)) if in_formula.is_some() => {
                formula_text.push_str(&t.xml10_content());
            }
            Ok(Event::GeneralRef(r)) if in_formula.is_some() => {
                crate::cells::push_reference(&mut formula_text, &r);
            }
            Ok(Event::End(e))
                if matches!(
                    e.local_name().as_ref(),
                    "calculatedColumnFormula" | "totalsRowFormula"
                ) =>
            {
                if let Some(column) = columns.last_mut() {
                    let text = crate::arrays::strip_prefixes(&formula_text);
                    if in_formula == Some(true) {
                        column.calculated_formula = Some(text);
                    } else {
                        column.totals_formula = Some(text);
                    }
                }
                in_formula = None;
            }
            Ok(Event::Eof) => break,
            Err(_) => return None,
            _ => {}
        }
    }
    let mut table = table?;
    table.columns = columns;
    table.style = style;
    table.filter = crate::layout::table_filter(xml, dxfs);
    Some(table)
}

/// The theme's colours and the table styles `styles.xml` defines, which
/// tables are drawn with.
pub(crate) fn read_table_looks(archive: &Archive) -> TableLooks {
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = crate::styles::Palette::new(&styles, theme.as_deref());
    let formats = crate::styles::dxf_formats(&styles, &palette);
    let mut custom: Vec<TableStyleDef> = Vec::new();
    let mut reader = Reader::from_str(&styles);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "tableStyle" => {
                    let a = attributes(&e);
                    // `table="0"` styles are for pivot tables only.
                    let for_tables = a.get("table").is_none_or(|v| v != "0");
                    custom.push(TableStyleDef {
                        name: a.get("name").cloned().unwrap_or_default(),
                        elements: Vec::new(),
                    });
                    if !for_tables {
                        custom.pop();
                    }
                }
                "tableStyleElement" => {
                    let a = attributes(&e);
                    let kind = a.get("type").and_then(|t| TableElement::from_name(t));
                    let size = a.get("size").and_then(|v| v.parse().ok()).unwrap_or(1);
                    let format = a
                        .get("dxfId")
                        .and_then(|d| d.parse::<usize>().ok())
                        .and_then(|d| formats.get(d))
                        .copied()
                        .unwrap_or_default();
                    if let (Some(kind), Some(style)) = (kind, custom.last_mut()) {
                        style.elements.push((kind, size, format));
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    custom.retain(|s| !s.name.is_empty());
    TableLooks {
        theme: theme
            .as_deref()
            .map(crate::styles::theme_colors)
            .unwrap_or_default(),
        custom,
    }
}

/// The other workbooks the package links to, in the order formulas
/// number them (`[1]`, `[2]`), with the cells it cached from them.
pub(crate) fn read_external_books(archive: &Archive) -> Vec<ExternalBook> {
    let Some(workbook) = archive.read_entry("xl/workbook.xml") else {
        return Vec::new();
    };
    let Some(rels) = archive.read_entry("xl/_rels/workbook.xml.rels") else {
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
        let name = external_book_name(archive, &entry).unwrap_or_default();
        let sheets = archive
            .read_entry(&entry)
            .map(|xml| parse_external_sheets(&xml))
            .unwrap_or_default();
        out.push(ExternalBook { name, sheets });
    }
    out
}

/// The file name of an external link's workbook, from its relationships.
fn external_book_name(archive: &Archive, entry: &str) -> Option<String> {
    let (dir, file) = entry.rsplit_once('/')?;
    let rels = archive.read_entry(&format!("{dir}/_rels/{file}.rels"))?;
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
