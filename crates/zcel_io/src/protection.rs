//! Sheet and workbook protection in the package: `<sheetProtection>`,
//! `<protectedRanges>` and `<workbookProtection>`, read into the book and
//! written from it, password hashes kept as the file wrote them.

use std::collections::{BTreeMap, HashMap};

use zcel_core::{
    Book, CellRange, PasswordHash, ProtectedRange, SheetId, SheetProtection, WorkbookProtection,
};

use crate::Error;
use crate::archive::Archive;
use crate::layout::elements;

/// The `<sheetProtection>` attributes and, for each, the field it sets
/// and the schema's default. An attribute that is on means that much is
/// protected, so the field (what is allowed) is its opposite.
type Flag = (&'static str, fn(&mut SheetProtection) -> &mut bool, bool);

const FLAGS: [Flag; 15] = [
    ("objects", |p| &mut p.edit_objects, false),
    ("scenarios", |p| &mut p.edit_scenarios, false),
    ("formatCells", |p| &mut p.format_cells, true),
    ("formatColumns", |p| &mut p.format_columns, true),
    ("formatRows", |p| &mut p.format_rows, true),
    ("insertColumns", |p| &mut p.insert_columns, true),
    ("insertRows", |p| &mut p.insert_rows, true),
    ("insertHyperlinks", |p| &mut p.insert_hyperlinks, true),
    ("deleteColumns", |p| &mut p.delete_columns, true),
    ("deleteRows", |p| &mut p.delete_rows, true),
    ("selectLockedCells", |p| &mut p.select_locked_cells, false),
    ("sort", |p| &mut p.sort, true),
    ("autoFilter", |p| &mut p.auto_filter, true),
    ("pivotTables", |p| &mut p.pivot_tables, true),
    (
        "selectUnlockedCells",
        |p| &mut p.select_unlocked_cells,
        false,
    ),
];

fn on(value: Option<&String>, default: bool) -> bool {
    value.map_or(default, |v| v == "1" || v == "true")
}

/// A password hash from attributes named with `prefix` (`""` for a
/// sheet's, `"workbook"` for the workbook's): the legacy `password` (or
/// `workbookPassword`), or the spun hash.
fn password(a: &HashMap<String, String>, prefix: &str) -> Option<PasswordHash> {
    let key = |name: &str| {
        if prefix.is_empty() {
            name.to_owned()
        } else {
            let mut c = name.chars();
            let first = c.next().map(|f| f.to_ascii_uppercase()).unwrap_or_default();
            format!("{prefix}{first}{}", c.as_str())
        }
    };
    if let (Some(algorithm), Some(hash)) = (a.get(&key("algorithmName")), a.get(&key("hashValue")))
    {
        return Some(PasswordHash::Modern {
            algorithm: algorithm.clone(),
            hash: hash.clone(),
            salt: a.get(&key("saltValue")).cloned().unwrap_or_default(),
            spin_count: a
                .get(&key("spinCount"))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        });
    }
    a.get(&key("password"))
        .filter(|p| !p.is_empty())
        .map(|p| PasswordHash::Legacy(p.clone()))
}

fn password_attrs(hash: &PasswordHash, prefix: &str) -> String {
    let key = |name: &str| {
        if prefix.is_empty() {
            name.to_owned()
        } else {
            let mut c = name.chars();
            let first = c.next().map(|f| f.to_ascii_uppercase()).unwrap_or_default();
            format!("{prefix}{first}{}", c.as_str())
        }
    };
    match hash {
        PasswordHash::Legacy(hex) => format!(r#" {}="{}""#, key("password"), escape(hex)),
        PasswordHash::Modern {
            algorithm,
            hash,
            salt,
            spin_count,
        } => format!(
            r#" {}="{}" {}="{}" {}="{}" {}="{spin_count}""#,
            key("algorithmName"),
            escape(algorithm),
            key("hashValue"),
            escape(hash),
            key("saltValue"),
            escape(salt),
            key("spinCount"),
        ),
    }
}

fn escape(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

/// The sheet's protection from a `<sheetProtection>`'s attributes.
fn sheet_protection(a: &HashMap<String, String>) -> SheetProtection {
    let mut p = SheetProtection {
        on: on(a.get("sheet"), false),
        password: password(a, ""),
        ..SheetProtection::default()
    };
    for (name, field, default) in FLAGS {
        *field(&mut p) = !on(a.get(name), default);
    }
    p
}

/// Reads protection into `book`: each sheet's (by file sheet name) and
/// the workbook's.
pub(crate) fn read(
    archive: &Archive,
    book: &mut Book,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) {
    if let Some(workbook) = archive.read_entry("xl/workbook.xml")
        && let Some(a) = elements(&workbook, "workbookProtection").into_iter().next()
    {
        book.set_workbook_protection(Some(WorkbookProtection {
            structure: on(a.get("lockStructure"), false),
            windows: on(a.get("lockWindows"), false),
            password: password(&a, "workbook"),
        }));
    }
    let Some(entries) = archive.sheet_entries() else {
        return;
    };
    for (name, entry) in entries {
        let (Some(sheet), Some(xml)) = (sheet_named(&name), archive.read_entry(&entry)) else {
            continue;
        };
        if let Some(a) = elements(&xml, "sheetProtection").into_iter().next() {
            book.set_sheet_protection(sheet, Some(sheet_protection(&a)));
        }
        let ranges: Vec<ProtectedRange> = elements(&xml, "protectedRange")
            .into_iter()
            .map(|mut a| {
                let ranges = a
                    .get("sqref")
                    .map(|s| s.split_whitespace().filter_map(parse_range).collect())
                    .unwrap_or_default();
                let password = password(&a, "");
                let name = a.remove("name").unwrap_or_default();
                let mut extras: Vec<(String, String)> = a
                    .into_iter()
                    .filter(|(k, _)| {
                        !matches!(
                            k.as_str(),
                            "sqref"
                                | "password"
                                | "algorithmName"
                                | "hashValue"
                                | "saltValue"
                                | "spinCount"
                        )
                    })
                    .collect();
                extras.sort();
                ProtectedRange {
                    name,
                    ranges,
                    password,
                    file_extras: extras,
                    unlocked: false,
                }
            })
            .collect();
        if !ranges.is_empty() {
            book.set_protected_ranges(sheet, ranges);
        }
    }
}

fn parse_range(text: &str) -> Option<CellRange> {
    let text = text.replace('$', "");
    let (a, b) = text.split_once(':').unwrap_or((&text, &text));
    Some(CellRange::new(a.parse().ok()?, b.parse().ok()?))
}

/// A sheet's `<sheetProtection>`, writing only what differs from the
/// schema's defaults.
fn sheet_xml(p: &SheetProtection) -> String {
    let mut out = String::from("<sheetProtection");
    if let Some(hash) = &p.password {
        out.push_str(&password_attrs(hash, ""));
    }
    if p.on {
        out.push_str(r#" sheet="1""#);
    }
    let mut copy = p.clone();
    for (name, field, default) in FLAGS {
        let protected = !*field(&mut copy);
        if protected != default {
            out.push_str(&format!(r#" {name}="{}""#, u8::from(protected)));
        }
    }
    out.push_str("/>");
    out
}

fn ranges_xml(ranges: &[ProtectedRange]) -> String {
    let mut out = String::from("<protectedRanges>");
    for r in ranges {
        let sqref: Vec<String> = r.ranges.iter().map(ToString::to_string).collect();
        out.push_str("<protectedRange");
        if let Some(hash) = &r.password {
            out.push_str(&password_attrs(hash, ""));
        }
        out.push_str(&format!(
            r#" sqref="{}" name="{}""#,
            sqref.join(" "),
            escape(&r.name)
        ));
        for (k, v) in &r.file_extras {
            out.push_str(&format!(r#" {k}="{}""#, escape(v)));
        }
        out.push_str("/>");
    }
    out.push_str("</protectedRanges>");
    out
}

fn workbook_xml(p: &WorkbookProtection) -> String {
    let mut out = String::from("<workbookProtection");
    if let Some(hash) = &p.password {
        out.push_str(&password_attrs(hash, "workbook"));
    }
    if p.structure {
        out.push_str(r#" lockStructure="1""#);
    }
    if p.windows {
        out.push_str(r#" lockWindows="1""#);
    }
    out.push_str("/>");
    out
}

/// The generated package with the book's protection written in.
pub(crate) fn with_protection(generated: &[u8], book: &Book) -> Result<Vec<u8>, Error> {
    use crate::package::{Doc, WORKBOOK_ORDER, WORKSHEET_ORDER, merge_children};
    let sheets = book.sheet_ids();
    let any_sheet = sheets
        .iter()
        .any(|&s| book.sheet_protection(s).is_some() || !book.protected_ranges(s).is_empty());
    if !any_sheet && book.workbook_protection().is_none() {
        return Ok(generated.to_vec());
    }
    let mut parts: HashMap<String, Vec<(&'static str, String)>> = HashMap::new();
    for (index, &sheet) in sheets.iter().enumerate() {
        let mut elements = Vec::new();
        if let Some(p) = book.sheet_protection(sheet) {
            elements.push(("sheetProtection", sheet_xml(p)));
        }
        let ranges = book.protected_ranges(sheet);
        if !ranges.is_empty() {
            elements.push(("protectedRanges", ranges_xml(ranges)));
        }
        if !elements.is_empty() {
            parts.insert(format!("xl/worksheets/sheet{}.xml", index + 1), elements);
        }
    }
    let workbook = book.workbook_protection().map(workbook_xml);
    crate::patched(generated, |name, xml| {
        let replace: BTreeMap<&str, Vec<String>> = if name == "xl/workbook.xml" {
            let mut r = BTreeMap::new();
            r.insert("workbookProtection", workbook.clone().into_iter().collect());
            r
        } else {
            parts
                .get(name)?
                .iter()
                .map(|(n, x)| (*n, vec![x.clone()]))
                .collect()
        };
        if replace.values().all(Vec::is_empty) {
            return None;
        }
        let doc = Doc::parse(xml)?;
        let order = if name == "xl/workbook.xml" {
            WORKBOOK_ORDER
        } else {
            WORKSHEET_ORDER
        };
        let body = merge_children(&doc.children, &replace, order);
        Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat())))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_read_and_write_against_the_schema_defaults() {
        let a: HashMap<String, String> = [
            ("sheet", "1"),
            ("objects", "1"),
            ("scenarios", "1"),
            ("formatCells", "0"),
            ("autoFilter", "0"),
            ("password", "CBEB"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let p = sheet_protection(&a);
        assert!(p.on && p.format_cells && p.auto_filter);
        assert!(!p.edit_objects && !p.insert_rows && p.select_locked_cells);
        assert_eq!(p.password.as_ref().unwrap().verify("test"), Some(true));
        assert_eq!(
            sheet_xml(&p),
            r#"<sheetProtection password="CBEB" sheet="1" objects="1" scenarios="1" formatCells="0" autoFilter="0"/>"#
        );
    }
}
