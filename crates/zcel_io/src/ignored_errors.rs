//! The errors a worksheet says to ignore, `<ignoredErrors>`: read into
//! the book and written from it. The rule the standard has no attribute
//! for (misleading number formats) is written as Excel 365 writes it,
//! in a namespace of its own.

use std::collections::{BTreeMap, HashMap};

use zcel_core::{Book, ErrorCheck, IgnoredError, SheetId};

use crate::Error;
use crate::archive::Archive;
use crate::layout::elements;
use crate::package::{Doc, WORKSHEET_ORDER, merge_children};

const ELEMENT: &str = "ignoredErrors";
/// Excel's attribute for the misleading format rule, and the namespace
/// it declares on the element that has it.
const MISLEADING: &str = "x16r3:misleadingFormat";
const MISLEADING_NS: &str =
    r#"xmlns:x16r3="http://schemas.microsoft.com/office/spreadsheetml/2018/08/main""#;

/// The attribute of an `<ignoredError>` that ignores the rule.
fn attribute(check: ErrorCheck) -> &'static str {
    check.file_attribute().unwrap_or(MISLEADING)
}

/// Reads each sheet's (`sheet_named` gives a sheet by its file name).
pub(crate) fn read(
    archive: &Archive,
    book: &mut Book,
    sheet_named: &dyn Fn(&str) -> Option<SheetId>,
) {
    for (name, entry) in archive.sheet_entries().unwrap_or_default() {
        let (Some(sheet), Some(xml)) = (sheet_named(&name), archive.read_entry(&entry)) else {
            continue;
        };
        // Few sheets have any, and looking through one takes time.
        if !xml.contains(ELEMENT) {
            continue;
        }
        let ignored = parse(&xml);
        if !ignored.is_empty() {
            book.set_ignored_errors(sheet, ignored);
        }
    }
}

fn parse(xml: &str) -> Vec<IgnoredError> {
    elements(xml, "ignoredError")
        .iter()
        .flat_map(|a| {
            let checks: Vec<ErrorCheck> = ErrorCheck::ALL
                .into_iter()
                .filter(|check| {
                    a.get(attribute(*check))
                        .is_some_and(|v| v == "1" || v == "true")
                })
                .collect();
            a.get("sqref")
                .map_or("", String::as_str)
                .split_whitespace()
                .filter(|_| !checks.is_empty())
                .filter_map(crate::validation::parse_range)
                .map(|range| IgnoredError {
                    range,
                    checks: checks.clone(),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A sheet's `<ignoredErrors>`, the ranges next to one another with the
/// same rules in one element; `None` when there is nothing to write.
fn to_xml(ignored: &[IgnoredError]) -> Option<String> {
    let mut groups: Vec<(Vec<&str>, Vec<String>)> = Vec::new();
    for one in ignored {
        let mut names: Vec<&str> = one.checks.iter().map(|c| attribute(*c)).collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            continue;
        }
        let range = one.range.to_string();
        match groups.last_mut() {
            Some((same, ranges)) if *same == names => ranges.push(range),
            _ => groups.push((names, vec![range])),
        }
    }
    if groups.is_empty() {
        return None;
    }
    let mut out = format!("<{ELEMENT}>");
    for (names, ranges) in groups {
        out.push_str(&format!(r#"<ignoredError sqref="{}""#, ranges.join(" ")));
        for name in names {
            if name == MISLEADING {
                out.push_str(&format!(" {MISLEADING_NS}"));
            }
            out.push_str(&format!(r#" {name}="1""#));
        }
        out.push_str("/>");
    }
    out.push_str(&format!("</{ELEMENT}>"));
    Some(out)
}

/// The generated package with what the book's sheets ignore written in.
pub(crate) fn with_ignored_errors(generated: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let parts: HashMap<String, String> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &sheet)| {
            let xml = to_xml(book.ignored_errors(sheet))?;
            Some((format!("xl/worksheets/sheet{}.xml", index + 1), xml))
        })
        .collect();
    if parts.is_empty() {
        return Ok(generated);
    }
    crate::patched(&generated, |name, xml| {
        let replace = BTreeMap::from([(ELEMENT, vec![parts.get(name)?.clone()])]);
        let doc = Doc::parse(xml)?;
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat())))
    })
}

/// The `<ignoredErrors>` of a sheet saved over the file it came from:
/// the book's, with the extensions of the file's, which hold what zcel
/// does not know.
pub(crate) fn merge(original: Option<&str>, built: Option<&str>) -> Vec<String> {
    let Some(built) = built else {
        return Vec::new();
    };
    let extensions = original.and_then(|xml| {
        let start = xml.find("<extLst")?;
        let end = xml.rfind(&format!("</{ELEMENT}"))?;
        xml.get(start..end)
    });
    let close = format!("</{ELEMENT}>");
    vec![match extensions {
        Some(ext) => built.replace(&close, &format!("{ext}{close}")),
        None => built.to_owned(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_ignored_is_read_and_written() {
        let xml = r#"<worksheet><ignoredErrors><ignoredError sqref="A1:A9 C3" numberStoredAsText="1"/><ignoredError sqref="B2" evalError="1" formula="true" unlockedFormula="0"/><ignoredError sqref="D1" mystery="1"/></ignoredErrors></worksheet>"#;
        let ignored = parse(xml);
        let ranges: Vec<String> = ignored.iter().map(|i| i.range.to_string()).collect();
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[0], "A1:A9");
        assert_eq!(
            ignored[2].checks,
            [
                ErrorCheck::EvaluatesToError,
                ErrorCheck::InconsistentFormula
            ]
        );
        let written = to_xml(&ignored).unwrap();
        assert!(
            written.contains(r#"numberStoredAsText="1"/><ignoredError "#),
            "{written}"
        );
        assert_eq!(parse(&written), ignored);
        assert_eq!(to_xml(&[]), None);
        // As Excel 365 wrote it for a misleading number format.
        let excel = r#"<ignoredErrors><ignoredError sqref="G1" xmlns:x16r3="http://schemas.microsoft.com/office/spreadsheetml/2018/08/main" x16r3:misleadingFormat="1"/><ignoredError sqref="H1" numberStoredAsText="1"/></ignoredErrors>"#;
        let ignored = parse(excel);
        assert_eq!(ignored[0].checks, [ErrorCheck::MisleadingFormat]);
        assert_eq!(to_xml(&ignored).as_deref(), Some(excel));
    }

    #[test]
    fn the_files_extensions_are_kept() {
        let original = r#"<ignoredErrors><ignoredError sqref="A1" evalError="1"/><extLst><ext uri="{X}"/></extLst></ignoredErrors>"#;
        let built = r#"<ignoredErrors><ignoredError sqref="B1" evalError="1"/></ignoredErrors>"#;
        assert_eq!(
            merge(Some(original), Some(built)),
            [
                r#"<ignoredErrors><ignoredError sqref="B1" evalError="1"/><extLst><ext uri="{X}"/></extLst></ignoredErrors>"#
            ]
        );
        assert!(merge(Some(original), None).is_empty());
    }
}
