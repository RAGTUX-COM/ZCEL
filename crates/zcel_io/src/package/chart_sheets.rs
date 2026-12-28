//! Chart sheets in the package. The writer makes every sheet of the book
//! a worksheet; a chart sheet's becomes a chart sheet part
//! (`xl/chartsheets`), with its tab's colour, its view and how it prints,
//! as Excel writes one, before its drawing is written like any other
//! sheet's. One the file had stays its own part, those things brought up
//! to date.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zcel_core::Book;
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Child, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, children, local,
    malformed, merge_children, rels_part, required, rewrite_zip, sheet_entries, split_element,
    text, zip_error,
};
use crate::Error;

const CHART_SHEET_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet";
const CHART_SHEET_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.chartsheet+xml";

/// The order the schema gives a chart sheet's children.
pub(super) const CHART_SHEET_ORDER: &[&str] = &[
    "sheetPr",
    "sheetViews",
    "sheetProtection",
    "customSheetViews",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "webPublishItems",
    "extLst",
];

/// The elements of a chart sheet that say how it prints.
const PRINT: [&str; 3] = ["pageMargins", "pageSetup", "headerFooter"];

/// `package` with the book's chart sheets that are still worksheets, the
/// ones made in zcel, made chart sheet parts.
pub(crate) fn apply(package: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let sheets = book.sheet_ids();
    if !sheets.iter().any(|s| book.is_chart_sheet(*s)) {
        return Ok(package);
    }
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut taken: HashSet<String> = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().ok()?.into_owned()))
        .collect();
    let mut removed = HashSet::new();
    let mut added = Vec::new();
    for (entry, &sheet) in sheet_entries(&workbook, &rels).iter().zip(&sheets) {
        if !book.is_chart_sheet(sheet) || !entry.kind.ends_with("/worksheet") {
            continue;
        }
        let xml = required(&mut zip, &entry.part)?;
        let made = Doc::parse(&xml).ok_or_else(|| malformed(&entry.part))?;
        let part = (1..)
            .map(|n| format!("xl/chartsheets/sheet{n}.xml"))
            .find(|name| !super::is_taken(&taken, name))
            .expect("some number is free");
        taken.insert(part.clone());
        types.remove_part(&entry.part);
        types.add_override(&part, CHART_SHEET_TYPE);
        rels.remove(|r| r.id == entry.rid);
        rels.add(
            &entry.rid,
            CHART_SHEET_REL,
            part.strip_prefix("xl/").unwrap_or(&part),
        );
        let old_rels = rels_part(&entry.part);
        if text(&mut zip, &old_rels).is_some() {
            removed.insert(old_rels);
        }
        removed.insert(entry.part.clone());
        added.push((part, new_part(&made).into_bytes()));
    }
    if added.is_empty() {
        return Ok(package);
    }
    let replaced = HashMap::from([
        (WORKBOOK_RELS.to_owned(), rels.to_xml().into_bytes()),
        (CONTENT_TYPES.to_owned(), types.to_xml().into_bytes()),
    ]);
    rewrite_zip(&mut zip, replaced, &removed, added)
}

/// The same of a worksheet's part `xml`, but for the drawing, which has
/// the relationship `drawing`.
pub(crate) fn of_worksheet(xml: &str) -> Option<String> {
    let part = new_part(&Doc::parse(xml)?);
    let body = part.strip_suffix("</chartsheet>")?;
    Some(format!(r#"{body}<drawing r:id="drawing"/></chartsheet>"#))
}

/// A chart sheet part with what the worksheet `made` for it says of its
/// tab, its view and its page.
fn new_part(made: &Doc) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push(sheet_pr(None, made).unwrap_or_else(|| "<sheetPr/>".to_owned()));
    let selected = if is_selected(made) {
        r#" tabSelected="1""#
    } else {
        ""
    };
    out.push(format!(
        r#"<sheetViews><sheetView{selected} workbookViewId="0" zoomToFit="1"/></sheetViews>"#
    ));
    out.extend(
        made.child("sheetProtection")
            .and_then(|c| protection(&c.xml)),
    );
    out.extend(custom_views(None, made));
    for name in PRINT {
        match name {
            "pageSetup" => out.push(page_setup(made.child(name).map(|c| c.xml.clone()))),
            _ => out.extend(made.children_named(name).map(|c| c.xml.clone())),
        }
    }
    let root = Tag {
        name: "chartsheet".to_owned(),
        attrs: made
            .root
            .attrs
            .iter()
            .filter(|(k, _)| k == "xmlns" || k == "xmlns:r")
            .cloned()
            .collect(),
    };
    format!("{}{}", made.prolog, root.to_xml(&out.concat()))
}

/// The protection of a chart sheet that a worksheet's says.
fn protection(xml: &str) -> Option<String> {
    let (tag, _) = split_element(xml)?;
    let mut out = Tag {
        name: tag.name.clone(),
        attrs: Vec::new(),
    };
    for (key, value) in &tag.attrs {
        match &**key {
            "sheet" => out.set("content", value.clone()),
            "password" | "objects" => out.set(key, value.clone()),
            _ => {}
        }
    }
    Some(out.to_xml(""))
}

/// The file's chart sheet part `orig` with the tab colour, the selected
/// tab and the page setup of the worksheet `made` for the sheet, and
/// without the pictures of its header when those are `unpictured`.
pub(super) fn merged(orig: &Doc, made: &Doc, unpictured: bool) -> String {
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    if unpictured {
        replace.insert("legacyDrawingHF", Vec::new());
    }
    replace.insert(
        "sheetPr",
        sheet_pr(orig.child("sheetPr"), made).into_iter().collect(),
    );
    if let Some(views) = orig.child("sheetViews") {
        let mut views = children(&views.xml);
        for (i, view) in views.iter_mut().enumerate() {
            if let Some((mut tag, inner)) = split_element(&view.xml) {
                if i == 0 && is_selected(made) {
                    tag.set("tabSelected", "1");
                } else {
                    tag.remove("tabSelected");
                }
                view.xml = tag.to_xml(inner);
            }
        }
        let views: String = views.into_iter().map(|v| v.xml).collect();
        replace.insert(
            "sheetViews",
            vec![format!("<sheetViews>{views}</sheetViews>")],
        );
    }
    replace.insert(
        "customSheetViews",
        custom_views(orig.child("customSheetViews"), made)
            .into_iter()
            .collect(),
    );
    // How it prints stays word for word unless it was changed.
    if crate::print::read_chart_sheet(orig) != crate::print::read_chart_sheet(made) {
        for (name, elements) in crate::print::merge_elements(orig, made) {
            if name == "pageSetup" {
                replace.insert(name, vec![page_setup(elements.into_iter().next())]);
            } else if PRINT.contains(&name) {
                replace.insert(name, elements);
            }
        }
    }
    let body = merge_children(&orig.children, &replace, CHART_SHEET_ORDER);
    format!("{}{}", orig.prolog, orig.root.to_xml(&body.concat()))
}

/// The custom views of the worksheet `made` for a chart sheet, as a chart
/// sheet has them: those the file's `orig` has word for word, and of the
/// others whether the sheet shows and how it prints. A view of the file
/// that is no longer the book's is left out, for Excel finds a file at
/// fault whose sheet has a view the workbook has not.
fn custom_views(orig: Option<&Child>, made: &Doc) -> Option<String> {
    let kept: Vec<(Option<String>, String)> = orig
        .map(|views| children(&views.xml))
        .unwrap_or_default()
        .into_iter()
        .map(|v| (Tag::parse(&v.xml).and_then(|t| t.get("guid")), v.xml))
        .collect();
    let views: String = children(&made.child("customSheetViews")?.xml)
        .iter()
        .filter_map(|view| {
            let (mut tag, _) = split_element(&view.xml)?;
            let id = tag.get("guid");
            if let Some((_, xml)) = kept.iter().find(|(of, _)| *of == id) {
                return Some(xml.clone());
            }
            tag.attrs
                .retain(|(k, _)| ["guid", "state"].contains(&k.as_str()));
            tag.set("zoomToFit", "1");
            let print: String = children(&view.xml)
                .into_iter()
                .filter(|c| PRINT.contains(&local(&c.name)))
                .map(|c| match local(&c.name) {
                    "pageSetup" => page_setup(Some(c.xml)),
                    _ => c.xml,
                })
                .collect();
            Some(tag.to_xml(&print))
        })
        .collect();
    (!views.is_empty()).then(|| format!("<customSheetViews>{views}</customSheetViews>"))
}

/// The page setup `xml` of a worksheet with its orientation said: where a
/// worksheet without one is portrait, a chart sheet is landscape.
fn page_setup(xml: Option<String>) -> String {
    let (mut tag, inner) = xml.as_deref().and_then(split_element).unwrap_or((
        Tag {
            name: "pageSetup".to_owned(),
            attrs: Vec::new(),
        },
        "",
    ));
    if !tag.has("orientation") {
        tag.set("orientation", "portrait");
    }
    tag.to_xml(inner)
}

/// Whether the worksheet `made` for a sheet has its tab selected.
fn is_selected(made: &Doc) -> bool {
    made.child("sheetViews")
        .and_then(|v| children(&v.xml).into_iter().next())
        .and_then(|v| Tag::parse(&v.xml))
        .and_then(|t| t.get("tabSelected"))
        .is_some_and(|v| v == "1" || v == "true")
}

/// The sheet properties `orig` with the tab colour of `made`; `None` for
/// none.
fn sheet_pr(orig: Option<&Child>, made: &Doc) -> Option<String> {
    let color = made
        .child("sheetPr")
        .and_then(|pr| {
            children(&pr.xml)
                .into_iter()
                .find(|c| local(&c.name) == "tabColor")
        })
        .map(|c| c.xml);
    match orig {
        Some(orig) => {
            let (tag, inner) = split_element(&orig.xml)?;
            let kept = children(&format!("<x>{inner}</x>"));
            let rest = kept
                .into_iter()
                .filter(|c| local(&c.name) != "tabColor")
                .map(|c| c.xml);
            Some(tag.to_xml(&color.into_iter().chain(rest).collect::<String>()))
        }
        None => color.map(|c| format!("<sheetPr>{c}</sheetPr>")),
    }
}
