//! The cells a worksheet says the Watch Window lists, `<cellWatches>`:
//! read into the book and written from it, in the order they are kept.

use std::collections::{BTreeMap, HashMap};

use zcel_core::{Book, CellRef, SheetId};

use crate::Error;
use crate::archive::Archive;
use crate::layout::elements;
use crate::package::{Doc, WORKSHEET_ORDER, merge_children};

const ELEMENT: &str = "cellWatches";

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
        let watches = parse(&xml);
        if !watches.is_empty() {
            book.set_watches(sheet, watches);
        }
    }
}

fn parse(xml: &str) -> Vec<CellRef> {
    elements(xml, "cellWatch")
        .iter()
        .filter_map(|a| a.get("r")?.parse().ok())
        .collect()
}

/// A sheet's `<cellWatches>`; `None` when it has none.
fn to_xml(watches: &[CellRef]) -> Option<String> {
    if watches.is_empty() {
        return None;
    }
    let mut out = format!("<{ELEMENT}>");
    for at in watches {
        out.push_str(&format!(r#"<cellWatch r="{at}"/>"#));
    }
    out.push_str(&format!("</{ELEMENT}>"));
    Some(out)
}

/// The generated package with the cells its sheets watch written in.
pub(crate) fn with_watches(generated: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let parts: HashMap<String, String> = book
        .sheet_ids()
        .iter()
        .enumerate()
        .filter_map(|(index, &sheet)| {
            let xml = to_xml(book.watches(sheet))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watches_are_read_and_written_in_their_order() {
        // As Excel 365 wrote two watches.
        let excel = r#"<cellWatches><cellWatch r="A2"/><cellWatch r="A1"/></cellWatches>"#;
        let watches = parse(&format!("<worksheet><sheetData/>{excel}</worksheet>"));
        let cells: Vec<String> = watches.iter().map(ToString::to_string).collect();
        assert_eq!(cells, ["A2", "A1"]);
        assert_eq!(to_xml(&watches).as_deref(), Some(excel));
        assert_eq!(to_xml(&[]), None);
        assert!(parse(r#"<cellWatches><cellWatch r="nowhere"/></cellWatches>"#).is_empty());
    }
}
