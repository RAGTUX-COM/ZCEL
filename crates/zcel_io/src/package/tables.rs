//! Table parts (`xl/tables/tableN.xml`), which the book owns: written from
//! its tables into the generated package, and merged into the package a
//! book was loaded from. A table the book holds as the file had it keeps
//! its part byte for byte; one that changed keeps what zcel does not model
//! (formats, query table links, unique ids) around what it does; one that
//! is gone loses its part; a new one gets a part of its own.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zcel_core::{Book, CellRef, Table, TotalsCell, formula};
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Child, Doc, Rels, STYLES, STYLES_ORDER, Tag, Types, WORKBOOK, WORKBOOK_RELS,
    WORKSHEET_ORDER, Zip, bytes_of, children, entry_names, escape, filter_column_xml, fresh_part,
    local, malformed, merge_children, parse_part, rels_part, required, resolve, rewrite_zip,
    sheet_entries, split_element, text, zip_error,
};
use crate::Error;

const TABLE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/table";
const TABLE_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Attributes of `<table>` the book owns.
const OWNED_TABLE_ATTRS: &[&str] = &[
    "name",
    "displayName",
    "ref",
    "headerRowCount",
    "totalsRowCount",
    "totalsRowShown",
];

/// Children of `<table>` the book owns.
const OWNED_TABLE_ELEMENTS: &[&str] =
    &["autoFilter", "sortState", "tableColumns", "tableStyleInfo"];

/// The order the schema gives a table's children.
const TABLE_ORDER: &[&str] = &[
    "autoFilter",
    "sortState",
    "tableColumns",
    "tableStyleInfo",
    "extLst",
];

/// Attributes of `<tableColumn>` the book owns.
const OWNED_COLUMN_ATTRS: &[&str] = &["name", "totalsRowLabel", "totalsRowFunction"];

/// The order the schema gives a table column's children.
const COLUMN_ORDER: &[&str] = &[
    "calculatedColumnFormula",
    "totalsRowFormula",
    "xmlColumnPr",
    "extLst",
];

/// Whether the formula of the calculated column `index` computes arrays, as
/// seen in the first cell that holds it: near the top, if any does.
fn column_computes_arrays(book: &Book, table: &Table, index: usize) -> bool {
    let Some(data) = table.data_range() else {
        return false;
    };
    let col = data.start.col + index as u32;
    (data.start.row..=data.end.row)
        .take(100)
        .map(|row| CellRef::new(row, col))
        .find(|&at| {
            let own = book.calculated_input(table, index, at.row);
            own.is_some() && book.input(table.sheet, at).as_deref() == own.as_deref()
        })
        .is_some_and(|at| book.is_array_formula(table.sheet, at))
}

/// `table` with what files say about its columns filled in from the
/// cells: the totals row's labels and functions (remembered ones while it
/// is hidden), and calculated columns.
fn as_saved(book: &Book, table: &Table) -> Table {
    let mut t = table.clone();
    for i in 0..t.columns.len() {
        let totals = (t.totals_rows > 0).then(|| book.totals_cell(table, i));
        let c = &mut t.columns[i];
        if let Some(f) = &mut c.calculated_formula {
            // Read without implicit intersection, or rows Excel adds would
            // get an `@` their column does not have.
            c.calculated_array |= book.legacy_formula(table.sheet, f).is_some()
                || column_computes_arrays(book, table, i);
            *f = book.tables_to_file(f);
        }
        if let Some(totals) = totals {
            c.totals_label = None;
            c.totals_function = None;
            c.totals_formula = None;
            match totals {
                TotalsCell::Empty => {}
                TotalsCell::Label(l) => c.totals_label = Some(l),
                TotalsCell::Function(f) => c.totals_function = Some(f.file_name().into()),
                TotalsCell::Custom(f) => {
                    c.totals_function = Some("custom".into());
                    c.totals_formula = Some(book.tables_to_file(&f));
                }
            }
        }
    }
    t
}

/// A formula as a table part stores it.
fn file_formula(src: &str, table: &str) -> String {
    crate::arrays::to_file(&formula::structured_to_file(src, Some(table)))
}

/// The part for `table`, as zcel writes it. Formats colour filters refer
/// to are added to `dxfs`.
pub(super) fn render(table: &Table, dxfs: &mut Vec<String>) -> String {
    let t = table;
    let mut out = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<table xmlns="{MAIN_NS}" id="{}" name="{}" displayName="{}" ref="{}""#,
        t.id,
        escape(&t.name),
        escape(&t.display_name),
        t.range
    );
    if t.header_rows == 0 {
        out.push_str(r#" headerRowCount="0""#);
    }
    if t.totals_rows > 0 {
        out.push_str(r#" totalsRowCount="1""#);
    } else {
        out.push_str(r#" totalsRowShown="0""#);
    }
    out.push('>');
    if let Some(f) = t.filter.as_ref().filter(|_| t.header_rows > 0) {
        let mut columns = String::new();
        for (col, c) in &f.columns {
            if let Some(inner) = filter_column_xml(c, dxfs) {
                columns.push_str(&format!(
                    r#"<filterColumn colId="{}">{inner}</filterColumn>"#,
                    col - f.range.start.col
                ));
            }
        }
        if columns.is_empty() {
            out.push_str(&format!(r#"<autoFilter ref="{}"/>"#, f.range));
        } else {
            out.push_str(&format!(
                r#"<autoFilter ref="{}">{columns}</autoFilter>"#,
                f.range
            ));
        }
        if let Some(sort) = &f.sort_state {
            let conditions: String = sort
                .keys
                .iter()
                .map(|(range, descending)| {
                    let d = if *descending {
                        r#" descending="1""#
                    } else {
                        ""
                    };
                    format!(r#"<sortCondition{d} ref="{range}"/>"#)
                })
                .collect();
            out.push_str(&format!(
                r#"<sortState ref="{}">{conditions}</sortState>"#,
                sort.range
            ));
        }
    }
    out.push_str(&format!(r#"<tableColumns count="{}">"#, t.columns.len()));
    let mut ids: HashSet<u32> = HashSet::new();
    let mut next = zcel_core::free_number(t.columns.iter().map(|c| c.id));
    for c in &t.columns {
        let id = if c.id != 0 && ids.insert(c.id) {
            c.id
        } else {
            next += 1;
            ids.insert(next - 1);
            next - 1
        };
        out.push_str(&format!(
            r#"<tableColumn id="{id}" name="{}""#,
            super::pivots::escape(&c.name)
        ));
        if let Some(label) = &c.totals_label {
            out.push_str(&format!(
                r#" totalsRowLabel="{}""#,
                super::pivots::escape(label)
            ));
        }
        if let Some(function) = &c.totals_function {
            out.push_str(&format!(r#" totalsRowFunction="{}""#, escape(function)));
        }
        let mut inner = String::new();
        if let Some(f) = &c.calculated_formula {
            let array = if c.calculated_array {
                r#" array="1""#
            } else {
                ""
            };
            inner.push_str(&format!(
                "<calculatedColumnFormula{array}>{}</calculatedColumnFormula>",
                escape(&file_formula(f, &t.name))
            ));
        }
        if c.totals_function.as_deref() == Some("custom")
            && let Some(f) = &c.totals_formula
        {
            inner.push_str(&format!(
                "<totalsRowFormula>{}</totalsRowFormula>",
                escape(&file_formula(f, &t.name))
            ));
        }
        if inner.is_empty() {
            out.push_str("/>");
        } else {
            out.push_str(&format!(">{inner}</tableColumn>"));
        }
    }
    out.push_str("</tableColumns>");
    if let Some(s) = &t.style {
        let flag = |on: bool| if on { "1" } else { "0" };
        // A table with no style has no name for it.
        let name = if s.name.is_empty() {
            String::new()
        } else {
            format!(r#" name="{}""#, escape(&s.name))
        };
        out.push_str(&format!(
            r#"<tableStyleInfo{} showFirstColumn="{}" showLastColumn="{}" showRowStripes="{}" showColumnStripes="{}"/>"#,
            name,
            flag(s.first_column),
            flag(s.last_column),
            flag(s.row_stripes),
            flag(s.column_stripes),
        ));
    }
    out.push_str("</table>");
    out
}

/// What zcel would write for a table part as a file has it, to tell
/// whether the book still holds the table as it was.
fn canonical(xml: &str) -> Option<String> {
    // The sheet is not part of the part.
    let table = crate::tables::parse_table(xml, Book::new().first_sheet(), &[])?;
    Some(render(&table, &mut Vec::new()))
}

/// A header cell of a table that holds something other than text, which
/// a file stores as the text it shows: headers are column names.
pub(crate) fn header_text(book: &Book, sheet: zcel_core::SheetId, at: CellRef) -> Option<String> {
    let table = book.table_at(sheet, at)?;
    let header = table.header_range()?;
    if !header.contains(at) || matches!(book.get(sheet, at), Some(zcel_core::CellValue::Text(_))) {
        return None;
    }
    book.display(sheet, at)
}

/// The generated package with a part for each of the book's tables, bound
/// to its sheet, and the formats their colour filters refer to.
pub(crate) fn with_tables(generated: &[u8], book: &Book) -> Result<Vec<u8>, Error> {
    if book.tables().is_empty() {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let styles = parse_part(&mut zip, STYLES)?;
    let mut dxfs: Vec<String> = styles
        .child("dxfs")
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    let dxfs_before = dxfs.len();
    let names = entry_names(&mut zip)?;
    let mut taken: HashSet<String> = names.iter().cloned().collect();
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    for (entry, sheet) in sheet_entries(&workbook, &rels).iter().zip(book.sheet_ids()) {
        let tables: Vec<&Table> = book.tables_on(sheet).collect();
        if tables.is_empty() {
            continue;
        }
        let doc = parse_part(&mut zip, &entry.part)?;
        let rels_name = rels_part(&entry.part);
        let mut sheet_rels = match text(&mut zip, &rels_name) {
            Some(xml) => Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?,
            None => Rels::empty(),
        };
        let mut parts = String::new();
        for table in &tables {
            let part = fresh_part("xl/tables/table1.xml", &taken);
            taken.insert(part.clone());
            added.push((
                part.clone(),
                render(&as_saved(book, table), &mut dxfs).into_bytes(),
            ));
            types.add_override(&part, TABLE_TYPE);
            let id = sheet_rels.fresh_id();
            let target = format!("../{}", part.strip_prefix("xl/").unwrap_or(&part));
            sheet_rels.add(&id, TABLE_REL, &target);
            parts.push_str(&format!(r#"<tablePart r:id="{id}"/>"#));
        }
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "tableParts",
            vec![format!(
                r#"<tableParts count="{}">{parts}</tableParts>"#,
                tables.len()
            )],
        );
        let mut root = doc.root.clone();
        if !root.has("xmlns:r") {
            root.attrs.push((
                "xmlns:r".to_owned(),
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships".to_owned(),
            ));
        }
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, root.to_xml(&body.concat()));
        replaced.insert(entry.part.clone(), xml.into_bytes());
        let xml = sheet_rels.to_xml().into_bytes();
        if names.contains(&rels_name) {
            replaced.insert(rels_name, xml);
        } else {
            added.push((rels_name, xml));
        }
    }
    if dxfs.len() > dxfs_before {
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "dxfs",
            vec![format!(
                r#"<dxfs count="{}">{}</dxfs>"#,
                dxfs.len(),
                dxfs.concat()
            )],
        );
        let body = merge_children(&styles.children, &replace, STYLES_ORDER);
        let xml = format!("{}{}", styles.prolog, styles.root.to_xml(&body.concat()));
        replaced.insert(STYLES.to_owned(), xml.into_bytes());
    }
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    rewrite_zip(&mut zip, replaced, &HashSet::new(), added)
}

/// The id a table part gives its table.
fn table_id(xml: &str) -> Option<u32> {
    Doc::parse(xml)?.root.get("id")?.parse().ok()
}

/// How one sheet's tables are being merged: what the generated sheet's
/// `<tablePart>`s are to point at once its relationships are settled.
pub(super) struct SheetTables {
    /// Placeholder ids in the sheet, each with the original relationship
    /// it keeps or the new part it needs one for.
    entries: Vec<(String, Placement)>,
}

enum Placement {
    Keep(String),
    New(String),
}

/// Everything [`prepare`] and [`finish`] change in the merge.
pub(super) struct Merge<'a, 'b> {
    pub orig: &'a mut Zip<'b>,
    pub built: &'a mut Zip<'b>,
    pub taken: &'a mut HashSet<String>,
    pub replaced: &'a mut HashMap<String, Vec<u8>>,
    pub removed: &'a mut HashSet<String>,
    pub added: &'a mut Vec<(String, Vec<u8>)>,
    pub types: &'a mut Types,
    pub renumber: &'a dyn Fn(&str) -> String,
    /// How far the generated differential formats move.
    pub offset: u32,
}

/// Takes a sheet's tables out of the general merge before its
/// relationships are merged: the generated table relationships leave
/// `gen_rels`, original ones of tables the book no longer has leave
/// `orig_rels` (their parts go), and the generated sheet's `<tablePart>`s
/// get placeholders. A table the book still has keeps its original part,
/// as it was when nothing about it changed, merged otherwise; a new one
/// gets a fresh part.
pub(super) fn prepare(
    m: &mut Merge<'_, '_>,
    orig_rels: Option<&str>,
    gen_rels: Option<&mut Rels>,
    gen_xml: &mut String,
) -> Result<(Option<String>, SheetTables), Error> {
    let mut orig_tables: HashMap<u32, (String, String)> = HashMap::new();
    let mut orig_rels = orig_rels.and_then(Rels::parse);
    if let Some(rels) = &orig_rels {
        for rel in rels.all() {
            if rel.kind.ends_with("/table") && !rel.external {
                let part = rel.part("xl/worksheets");
                if let Some(xml) = text(m.orig, &part)
                    && let Some(id) = table_id(&xml)
                {
                    orig_tables.insert(id, (rel.id.clone(), part));
                }
            }
        }
    }
    let mut entries = Vec::new();
    let mut kept: HashSet<String> = HashSet::new();
    if let Some(gen_rels) = gen_rels {
        let tables: Vec<super::Rel> = gen_rels
            .all()
            .into_iter()
            .filter(|r| r.kind.ends_with("/table"))
            .collect();
        gen_rels.remove(|r| r.kind.ends_with("/table"));
        for (n, rel) in tables.iter().enumerate() {
            let gen_part = resolve("xl/worksheets", &rel.target);
            let gen_table = String::from_utf8(bytes_of(m.built, &gen_part)?)
                .map_err(|_| malformed(&gen_part))?;
            let gen_table = super::for_each_dxf_id(&gen_table, |d| Some(d + m.offset));
            let token = format!("zcel-table-{n}");
            *gen_xml = gen_xml.replace(
                &format!(r#"r:id="{}""#, escape(&rel.id)),
                &format!(r#"r:id="{token}""#),
            );
            let original = table_id(&gen_table).and_then(|id| orig_tables.get(&id));
            match original {
                Some((rid, part)) => {
                    let orig_xml = text(m.orig, part).ok_or_else(|| malformed(part))?;
                    let orig_xml = (m.renumber)(&orig_xml);
                    if canonical(&orig_xml).as_deref() != Some(gen_table.as_str()) {
                        let merged = merge_table(&orig_xml, &gen_table)?;
                        m.replaced.insert(part.clone(), merged.into_bytes());
                    }
                    kept.insert(rid.clone());
                    entries.push((token, Placement::Keep(rid.clone())));
                }
                None => {
                    let part = if m.taken.contains(&gen_part) {
                        fresh_part(&gen_part, m.taken)
                    } else {
                        gen_part.clone()
                    };
                    m.taken.insert(part.clone());
                    m.added.push((part.clone(), gen_table.into_bytes()));
                    m.types.add_override(&part, TABLE_TYPE);
                    entries.push((token, Placement::New(part)));
                }
            }
        }
    }
    // Tables the book no longer has go, with what only they related to.
    for (rid, part) in orig_tables.values() {
        if kept.contains(rid) {
            continue;
        }
        let table_rels = rels_part(part);
        if let Some(rels) = text(m.orig, &table_rels).and_then(|x| Rels::parse(&x)) {
            for rel in rels.all().into_iter().filter(|r| !r.external) {
                let target = rel.part("xl/tables");
                m.types.remove_part(&target);
                m.replaced.remove(&target);
                m.removed.insert(target);
            }
            m.replaced.remove(&table_rels);
            m.removed.insert(table_rels);
        }
        m.types.remove_part(part);
        m.replaced.remove(part);
        m.removed.insert(part.clone());
        if let Some(rels) = &mut orig_rels {
            rels.remove(|r| r.id == *rid);
        }
    }
    let orig_rels = orig_rels
        .filter(|r| !r.doc.children.is_empty())
        .map(|r| r.to_xml());
    Ok((orig_rels, SheetTables { entries }))
}

/// Settles the placeholders [`prepare`] left in the merged sheet: kept
/// tables point at their original relationships, new ones get theirs.
pub(super) fn finish(
    tables: SheetTables,
    sheet_xml: String,
    rels_xml: Option<String>,
) -> Result<(String, Option<String>), Error> {
    if tables.entries.is_empty() {
        return Ok((sheet_xml, rels_xml));
    }
    let mut rels = match &rels_xml {
        Some(xml) => Rels::parse(xml).ok_or_else(|| malformed("a worksheet's relationships"))?,
        None => Rels::empty(),
    };
    let mut xml = sheet_xml;
    for (token, placement) in tables.entries {
        let id = match placement {
            Placement::Keep(rid) => rid,
            Placement::New(part) => {
                let id = rels.fresh_id();
                let target = format!("../{}", part.strip_prefix("xl/").unwrap_or(&part));
                rels.add(&id, TABLE_REL, &target);
                id
            }
        };
        xml = xml.replace(
            &format!(r#"r:id="{token}""#),
            &format!(r#"r:id="{}""#, escape(&id)),
        );
    }
    let rels_xml = (!rels.doc.children.is_empty()).then(|| rels.to_xml());
    Ok((xml, rels_xml))
}

/// The original table part with the generated one's name, range, header
/// and totals rows, filter, columns and style in place of its own, and
/// everything else (formats, query table links, unique ids, extensions)
/// as it was. Columns are matched by id.
fn merge_table(orig: &str, generated: &str) -> Result<String, Error> {
    let o = Doc::parse(orig).ok_or_else(|| malformed("a table part"))?;
    let g = Doc::parse(generated).ok_or_else(|| malformed("a generated table part"))?;
    let mut root = o.root.clone();
    for key in OWNED_TABLE_ATTRS {
        match g.root.get_raw(key) {
            Some(v) => root.set(key, v),
            None => root.remove(key),
        }
    }
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for name in OWNED_TABLE_ELEMENTS {
        replace.insert(
            name,
            g.children_named(name).map(|c| c.xml.clone()).collect(),
        );
    }
    if let (Some(oc), Some(gc)) = (o.child("tableColumns"), g.child("tableColumns")) {
        let orig_columns = children(&oc.xml);
        let by_id = |cs: &[Child], id: &str| {
            cs.iter()
                .find(|c| Tag::parse(&c.xml).and_then(|t| t.get("id")).as_deref() == Some(id))
                .cloned()
        };
        let mut columns = Vec::new();
        for column in children(&gc.xml) {
            let tag = Tag::parse(&column.xml).ok_or_else(|| malformed("a table column"))?;
            let id = tag.get("id").unwrap_or_default();
            match by_id(&orig_columns, &id) {
                Some(original) => columns.push(merge_column(&original.xml, &column.xml)?),
                None => columns.push(column.xml),
            }
        }
        let (tag, _) = split_element(&gc.xml).ok_or_else(|| malformed("a table's columns"))?;
        replace.insert("tableColumns", vec![tag.to_xml(&columns.concat())]);
    }
    let body = merge_children(&o.children, &replace, TABLE_ORDER);
    Ok(format!("{}{}", o.prolog, root.to_xml(&body.concat())))
}

fn merge_column(orig: &str, generated: &str) -> Result<String, Error> {
    let (mut tag, _) = split_element(orig).ok_or_else(|| malformed("a table column"))?;
    let (gen_tag, _) = split_element(generated).ok_or_else(|| malformed("a table column"))?;
    for key in OWNED_COLUMN_ATTRS {
        match gen_tag.get_raw(key) {
            Some(v) => tag.set(key, v),
            None => tag.remove(key),
        }
    }
    let kept: Vec<Child> = children(orig);
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let generated_children = children(generated);
    for name in ["calculatedColumnFormula", "totalsRowFormula"] {
        replace.insert(
            name,
            generated_children
                .iter()
                .filter(|c| local(&c.name) == name)
                .map(|c| c.xml.clone())
                .collect(),
        );
    }
    let body = merge_children(&kept, &replace, COLUMN_ORDER);
    Ok(tag.to_xml(&body.concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_table_keeps_what_zcel_does_not_model() {
        let orig = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:xr="x" id="3" xr:uid="{U}" name="Sales" displayName="Sales" ref="A1:B3" headerRowDxfId="2" tableType="queryTable"><autoFilter ref="A1:B3" xr:uid="{F}"/><tableColumns count="2"><tableColumn id="1" uniqueName="1" name="Item" queryTableFieldId="1" dataDxfId="1"><xmlColumnPr mapId="1" xpath="/a"/></tableColumn><tableColumn id="2" name="Q1"/></tableColumns><tableStyleInfo name="TableStyleMedium9" showFirstColumn="0" showLastColumn="0" showRowStripes="1" showColumnStripes="0"/><extLst><ext uri="{E}"/></extLst></table>"#;
        let generated = r#"<table xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" id="3" name="Sales" displayName="Sales" ref="A1:C4" totalsRowCount="1"><autoFilter ref="A1:C3"/><tableColumns count="3"><tableColumn id="1" name="Thing" totalsRowLabel="Total"/><tableColumn id="2" name="Q1" totalsRowFunction="sum"/><tableColumn id="3" name="Q2"><calculatedColumnFormula>Sales[[#This Row],[Q1]]*2</calculatedColumnFormula></tableColumn></tableColumns><tableStyleInfo name="TableStyleLight1" showFirstColumn="0" showLastColumn="0" showRowStripes="0" showColumnStripes="0"/></table>"#;
        let merged = merge_table(orig, generated).unwrap();
        for kept in [
            r#"xr:uid="{U}""#,
            r#"headerRowDxfId="2""#,
            r#"tableType="queryTable""#,
            r#"uniqueName="1""#,
            r#"queryTableFieldId="1""#,
            r#"<xmlColumnPr mapId="1" xpath="/a"/>"#,
            r#"<extLst><ext uri="{E}"/></extLst>"#,
        ] {
            assert!(merged.contains(kept), "{kept} in {merged}");
        }
        for now in [
            r#"ref="A1:C4""#,
            r#"totalsRowCount="1""#,
            r#"name="Thing""#,
            r#"totalsRowLabel="Total""#,
            r#"<autoFilter ref="A1:C3"/>"#,
            r#"<tableColumn id="3" name="Q2"><calculatedColumnFormula>"#,
            r#"name="TableStyleLight1""#,
        ] {
            assert!(merged.contains(now), "{now} in {merged}");
        }
        // The extension stays last, after the style.
        assert!(merged.find("tableStyleInfo") < merged.find("<extLst>"));
    }

    #[test]
    fn a_table_read_back_renders_as_it_was_written() {
        let mut table = Table::new(
            Book::new().first_sheet(),
            "Sales",
            zcel_core::CellRange::new("B2".parse().unwrap(), "C5".parse().unwrap()),
            vec![
                zcel_core::TableColumn {
                    id: 1,
                    name: "A <1>".into(),
                    totals_label: Some("Total".into()),
                    ..Default::default()
                },
                zcel_core::TableColumn {
                    id: 2,
                    name: "B".into(),
                    totals_function: Some("custom".into()),
                    totals_formula: Some("SUM(Sales[B])/2".into()),
                    calculated_formula: Some("[@[A <1>]]*2".into()),
                    ..Default::default()
                },
            ],
        );
        table.id = 4;
        table.totals_rows = 1;
        let xml = render(&table, &mut Vec::new());
        assert!(xml.contains(r#"name="A &lt;1&gt;""#), "{xml}");
        assert!(
            xml.contains("<calculatedColumnFormula>Sales[[#This Row],[A &lt;1&gt;]]*2"),
            "{xml}"
        );
        assert_eq!(canonical(&xml).as_deref(), Some(xml.as_str()));
    }
}
