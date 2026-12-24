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
    TableElement, TableLooks, TableStyleDef, TableStyleInfo, TableStyleKept,
};

use crate::Error;
use crate::archive::Archive;
use crate::cells::unescape_excel;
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
                    let plain = |text: String| unescape_excel(&text).into_owned();
                    let mut a = attributes(&e);
                    columns.push(TableColumn {
                        id: a.get("id").and_then(|v| v.parse().ok()).unwrap_or(0),
                        // A line break in a header is `_x000a_` here.
                        name: plain(a.remove("name").unwrap_or_default()),
                        totals_label: a.remove("totalsRowLabel").map(plain),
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

/// The theme's colours and the table and PivotTable styles `styles.xml`
/// defines, which tables are drawn with, and the styles it names for new
/// tables and PivotTables.
pub(crate) fn read_table_looks(archive: &Archive) -> TableLooks {
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = crate::styles::Palette::new(&styles, theme.as_deref());
    let formats = crate::styles::dxf_formats(&styles, &palette);
    // The formats and the root's namespaces as written, to keep what the
    // model has no place for.
    let doc = crate::package::Doc::parse(&styles);
    let written: Vec<String> = doc
        .as_ref()
        .and_then(|d| d.child("dxfs"))
        .map(|d| {
            let formats = crate::package::children(&d.xml);
            formats.into_iter().map(|c| c.xml).collect()
        })
        .unwrap_or_default();
    let namespace = |name: &str| -> String {
        let prefix = name.split_once(':').map_or("", |(p, _)| p);
        let declared = format!("xmlns:{prefix}");
        let attrs = doc.as_ref().map(|d| d.root.attrs.as_slice());
        let found = attrs.and_then(|a| a.iter().find(|(k, _)| *k == declared));
        found.map(|(_, uri)| uri.clone()).unwrap_or_default()
    };
    let mut custom: Vec<TableStyleDef> = Vec::new();
    let mut defaults: (Option<String>, Option<String>) = (None, None);
    let mut reader = Reader::from_str(&styles);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "tableStyles" => {
                    let a = attributes(&e);
                    defaults = (
                        a.get("defaultTableStyle").cloned(),
                        a.get("defaultPivotStyle").cloned(),
                    );
                }
                "tableStyle" => {
                    let a = attributes(&e);
                    // Offered for both unless the file says not.
                    let offered = |key: &str| a.get(key).is_none_or(|v| v != "0");
                    let mut kept = TableStyleKept::default();
                    for attribute in e.attributes().flatten() {
                        let name = attribute.key.as_ref().to_owned();
                        if ["name", "table", "pivot", "count"].contains(&name.as_str()) {
                            continue;
                        }
                        let value = attribute.value.to_string();
                        let uri = namespace(&name);
                        kept.attributes.push((name, value, uri));
                    }
                    custom.push(TableStyleDef {
                        name: a.get("name").cloned().unwrap_or_default(),
                        elements: Vec::new(),
                        for_tables: offered("table"),
                        for_pivots: offered("pivot"),
                        kept,
                    });
                }
                "tableStyleElement" => {
                    let a = attributes(&e);
                    let kind = a.get("type").and_then(|t| TableElement::from_name(t));
                    let size = a.get("size").and_then(|v| v.parse().ok()).unwrap_or(1);
                    let id = a.get("dxfId").and_then(|d| d.parse::<usize>().ok());
                    let format = id.and_then(|d| formats.get(d)).copied();
                    let format = format.unwrap_or_default();
                    if let (Some(kind), Some(style)) = (kind, custom.last_mut()) {
                        style.elements.push((kind, size, format));
                        if let Some(text) = id.and_then(|d| written.get(d)) {
                            let text = std::sync::Arc::from(text.as_str());
                            style.kept.formats.push((kind, format, text));
                        }
                    }
                }
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    custom.retain(|s| !s.name.is_empty());
    // Excel's own default is no name of the file's, unless the file has
    // a style of its own called so.
    let named = |name: Option<String>, excels: &str| {
        name.filter(|n| !n.eq_ignore_ascii_case(excels) || custom.iter().any(|s| s.name == *n))
    };
    TableLooks {
        theme: theme
            .as_deref()
            .map(crate::styles::theme_colors)
            .unwrap_or_default(),
        default_table: named(defaults.0, zcel_core::DEFAULT_TABLE_STYLE),
        default_pivot: named(defaults.1, zcel_core::DEFAULT_PIVOT_STYLE),
        custom,
    }
}

/// A root element's start tag, for the namespaces it declares.
struct Namespaces(crate::package::Tag);

impl Namespaces {
    /// Whether an attribute called `name`, whose prefix stood for `uri`
    /// where it was read, means the same here: one with no prefix does,
    /// and a prefix the root does not know is declared on it, as
    /// something a reader may ignore where the root lists those.
    fn speaks(&mut self, name: &str, uri: &str) -> bool {
        let Some((prefix, _)) = name.split_once(':') else {
            return true;
        };
        if uri.is_empty() {
            return false;
        }
        let declared = format!("xmlns:{prefix}");
        let attrs = &mut self.0.attrs;
        if let Some((_, is)) = attrs.iter().find(|(k, _)| *k == declared) {
            return is == uri;
        }
        attrs.push((declared, uri.to_owned()));
        if let Some((_, ignored)) = attrs.iter_mut().find(|(k, _)| k == "mc:Ignorable") {
            ignored.push(' ');
            ignored.push_str(prefix);
        }
        true
    }
}

/// The finished `package` with the book's own table and PivotTable
/// styles and its default styles in the stylesheet, as Excel writes
/// them: the styles in the order of their names, each one's elements in
/// Excel's order with their formats among the differential formats, the
/// last element's first.
pub(crate) fn with_table_styles(package: &[u8], book: &zcel_core::Book) -> Result<Vec<u8>, Error> {
    use crate::package::{
        Doc, STYLES, STYLES_ORDER, children, escape, merge_children, rewrite_zip,
    };
    let zip_error = |e: zip::result::ZipError| Error::Xlsx(e.to_string());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(package)).map_err(zip_error)?;
    let mut styles = String::new();
    match zip.by_name(STYLES) {
        Ok(mut part) => std::io::Read::read_to_string(&mut part, &mut styles)?,
        Err(_) => return Ok(package.to_vec()),
    };
    let Some(doc) = Doc::parse(&styles) else {
        return Ok(package.to_vec());
    };
    let looks = book.table_looks();
    let mut root = Namespaces(doc.root.clone());
    let mut dxfs: Vec<String> = doc
        .child("dxfs")
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    let mut own: Vec<&TableStyleDef> = looks.custom.iter().collect();
    own.sort_by_key(|s| s.name.to_lowercase());
    let mut out = format!(
        r#"<tableStyles count="{}" defaultTableStyle="{}" defaultPivotStyle="{}""#,
        own.len(),
        escape(book.default_table_style()),
        escape(book.default_pivot_style()),
    );
    out.push_str(if own.is_empty() { "/>" } else { ">" });
    for style in &own {
        let elements = style.in_order();
        // The formats go in from the last element to the first.
        let first = dxfs.len();
        // An element's format as the file had it, while it is that one.
        dxfs.extend(elements.iter().rev().map(|e| match style.kept_format(e.0) {
            Some(written) => written.to_owned(),
            None => crate::styles::dxf_xml(&e.2),
        }));
        out.push_str(&format!(r#"<tableStyle name="{}""#, escape(&style.name)));
        for (key, offered) in [("pivot", style.for_pivots), ("table", style.for_tables)] {
            if !offered {
                out.push_str(&format!(r#" {key}="0""#));
            }
        }
        out.push_str(&format!(r#" count="{}""#, elements.len()));
        for (name, value, uri) in &style.kept.attributes {
            if root.speaks(name, uri) {
                out.push_str(&format!(r#" {name}="{value}""#));
            }
        }
        out.push_str(if elements.is_empty() { "/>" } else { ">" });
        for (i, (kind, size, _)) in elements.iter().enumerate() {
            out.push_str(&format!(r#"<tableStyleElement type="{}""#, kind.name()));
            if *size > 1 {
                out.push_str(&format!(r#" size="{size}""#));
            }
            let id = first + elements.len() - 1 - i;
            out.push_str(&format!(r#" dxfId="{id}"/>"#));
        }
        if !elements.is_empty() {
            out.push_str("</tableStyle>");
        }
    }
    if !own.is_empty() {
        out.push_str("</tableStyles>");
    }
    let dxfs = if dxfs.is_empty() {
        r#"<dxfs count="0"/>"#.to_owned()
    } else {
        format!(r#"<dxfs count="{}">{}</dxfs>"#, dxfs.len(), dxfs.concat())
    };
    let mut replace: std::collections::BTreeMap<&str, Vec<String>> =
        std::collections::BTreeMap::new();
    replace.insert("dxfs", vec![dxfs]);
    replace.insert("tableStyles", vec![out]);
    let body = merge_children(&doc.children, &replace, STYLES_ORDER);
    let finished = format!("{}{}", doc.prolog, root.0.to_xml(&body.concat()));
    if finished == styles {
        return Ok(package.to_vec());
    }
    let mut replaced = HashMap::new();
    replaced.insert(STYLES.to_owned(), finished.into_bytes());
    rewrite_zip(
        &mut zip,
        replaced,
        &std::collections::HashSet::new(),
        Vec::new(),
    )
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
