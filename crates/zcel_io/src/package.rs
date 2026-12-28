//! Saving into the package a book was loaded from. The writer builds a
//! fresh package holding what the book models; this module puts those
//! parts into the original package in place of the ones they supersede and
//! carries every other part through byte for byte: drawings, charts,
//! pictures, comments, tables, pivot caches, the VBA project, document
//! properties, printer settings and extensions zcel does not know.
//!
//! Three kinds of part are involved. Parts zcel owns outright, the shared
//! strings, styles and cell metadata, are taken from the generated package.
//! Parts with content from both sides, the workbook and each worksheet, are
//! merged element by element: the generated side wins for the elements the
//! book models and the original is kept for the rest. Everything else is
//! copied as it was, along with the relationships and content types that
//! bind it in.
//!
//! Sheets are matched by the `sheetId` the file gave them, which the book
//! remembers, so a sheet keeps its drawings and tables through a rename.
//! A sheet the book no longer has loses its part; a sheet made in zcel gets
//! a new one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read, Write};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

use zcel_core::{
    AutoFilter, CellRange, CellRef, Color, ColumnFilter, CommentMeta, Condition, Criteria,
    FilterOp, Hyperlink, LinkTarget, NoButton, Note, Person, SheetView, SortBy, SortState,
};

use crate::archive::Archive;
use crate::encryption::{self, Password};
use crate::{Error, Format};

mod tables;
pub(crate) use tables::{header_text, with_tables};

pub(crate) mod background;
pub(crate) mod cell_pictures;
pub(crate) mod chart_parts;
pub(crate) mod chart_sheets;
pub(crate) mod controls;
pub(crate) mod damage;
pub(crate) mod drawings;
mod equations;
pub(crate) mod grafts;
pub(crate) mod header_pictures;
mod linked_pictures;
pub(crate) mod links;
pub(crate) mod mend;
mod objects;
mod pivot_filters;
mod pivot_formats;
mod pivot_options;
pub(crate) mod pivots;
mod privacy;
pub(crate) mod properties;
pub(crate) mod shapes;
pub(crate) mod signature_lines;
pub(crate) mod signatures;
pub(crate) mod slicers;
pub(crate) mod sparklines;
pub(crate) mod themes;
pub(crate) mod threads;
pub(crate) mod timelines;
mod vml;

type Zip<'a> = ZipArchive<Cursor<&'a [u8]>>;

const WORKSHEET_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";
const WORKSHEET_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
const XLSX_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const XLSM_MAIN: &str = "application/vnd.ms-excel.sheet.macroEnabled.main+xml";
const XLTX_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml";
const XLTM_MAIN: &str = "application/vnd.ms-excel.template.macroEnabled.main+xml";
pub(crate) const WORKBOOK: &str = "xl/workbook.xml";
const WORKBOOK_RELS: &str = "xl/_rels/workbook.xml.rels";
pub(crate) const CONTENT_TYPES: &str = "[Content_Types].xml";
pub(crate) const STYLES: &str = "xl/styles.xml";
const SHARED_STRINGS: &str = "xl/sharedStrings.xml";
const METADATA: &str = "xl/metadata.xml";
pub(crate) const THEME: &str = "xl/theme/theme1.xml";
/// The Office 2013 - 2022 theme, as Excel 365 writes it for a book given
/// that theme (`Workbook.ApplyTheme`): the theme zcel draws a new book in
/// (`zcel_core::OFFICE_THEME`, Calibri).
pub(crate) const OFFICE_2013_THEME: &str = include_str!("package/office-2013-theme.xml");
const CALC_CHAIN: &str = "xl/calcChain.xml";
const VBA_PROJECT: &str = "xl/vbaProject.bin";

/// How deep elements may be nested in a part that is read as a tree. What
/// Excel writes stays far below it; a part past it was made to use up the
/// stack, and is one zcel cannot read.
pub(crate) const MAX_NESTING: usize = 128;

/// Worksheet elements the book models, which the generated sheet supplies.
const OWNED_SHEET_ELEMENTS: &[&str] = &[
    "dimension",
    "sheetProtection",
    "protectedRanges",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "autoFilter",
    "sortState",
    "mergeCells",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "customSheetViews",
    "cellWatches",
    "scenarios",
];

/// Worksheet extensions the book models: x14 conditional formatting, x14
/// data validations and sparklines, by their `uri`.
const OWNED_SHEET_EXTENSIONS: &[&str] = &[
    "{78C0D931-6437-407D-A8EE-F0AAD7539E65}",
    "{CCE6A557-97BC-4B89-ADB6-D9C93CAAB3DF}",
    sparklines::URI,
];

/// The order the schema gives a worksheet's children.
pub(crate) const WORKSHEET_ORDER: &[&str] = &[
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// The order the schema gives the workbook's children.
pub(crate) const WORKBOOK_ORDER: &[&str] = &[
    "fileVersion",
    "fileSharing",
    "workbookPr",
    "workbookProtection",
    "bookViews",
    "sheets",
    "functionGroups",
    "externalReferences",
    "definedNames",
    "calcPr",
    "oleSize",
    "customWorkbookViews",
    "pivotCaches",
    "smartTagPr",
    "smartTagTypes",
    "webPublishing",
    "fileRecoveryPr",
    "webPublishObjects",
    "extLst",
];

/// The order the schema gives the stylesheet's children.
pub(crate) const STYLES_ORDER: &[&str] = &[
    "numFmts",
    "fonts",
    "fills",
    "borders",
    "cellStyleXfs",
    "cellXfs",
    "cellStyles",
    "dxfs",
    "tableStyles",
    "colors",
    "extLst",
];

/// [`has_macros`] of the file at `path`, of which only the list of parts
/// is read, unless it is encrypted, which takes its `password`. A file
/// that cannot be read has none to keep.
pub fn file_has_macros(path: &std::path::Path, password: Option<&Password>) -> bool {
    if let Some(bytes) = encryption::compound_file(path) {
        return has_macros(&bytes, password);
    }
    std::fs::File::open(path)
        .ok()
        .and_then(|f| ZipArchive::new(std::io::BufReader::new(f)).ok())
        .is_some_and(|mut zip| zip.by_name(VBA_PROJECT).is_ok())
}

/// The content type of the workbook part in a file of `format`, which is
/// what makes a package a workbook or a template, with macros or without.
fn main_type(format: Format) -> &'static str {
    match format {
        Format::Xlsm => XLSM_MAIN,
        Format::Xltx => XLTX_MAIN,
        Format::Xltm => XLTM_MAIN,
        _ => XLSX_MAIN,
    }
}

/// `package` as a file of `format`.
pub(crate) fn of_format(package: &[u8], format: Format) -> Result<Vec<u8>, Error> {
    crate::patched(package, |name, xml| {
        if name != CONTENT_TYPES {
            return None;
        }
        let mut types = Types::parse(xml)?;
        types.set_type(WORKBOOK, main_type(format));
        Some(types.to_xml())
    })
}

/// `package` with the parts a save goes by under the names Excel gives them,
/// where another program wrote those in another case or with backslashes:
/// loading finds them so, and they are no less there for a save.
pub(crate) fn with_usual_names(package: Vec<u8>) -> Result<Vec<u8>, Error> {
    let Ok(mut zip) = ZipArchive::new(Cursor::new(&package[..])) else {
        return Ok(package);
    };
    let names: Vec<Option<String>> = (0..zip.len())
        .map(|i| Some(zip.name_for_index(i)?.ok()?.into_owned()))
        .collect();
    let there: HashSet<&str> = names.iter().flatten().map(|n| &**n).collect();
    let usual = |name: &String| {
        let plain = name.replace('\\', "/");
        let known = [WORKBOOK, WORKBOOK_RELS, CONTENT_TYPES, mend::PACKAGE_RELS];
        let known = known.iter().find(|k| k.eq_ignore_ascii_case(&plain));
        let usual = known.map_or(plain, |k| (*k).to_owned());
        (usual != *name && !there.contains(&*usual)).then_some(usual)
    };
    let mut given: HashSet<String> = HashSet::new();
    let renamed: Vec<Option<String>> = (names.iter())
        .map(|name| usual(name.as_ref()?).filter(|usual| given.insert(usual.clone())))
        .collect();
    if given.is_empty() {
        drop(zip);
        return Ok(package);
    }
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (i, usual) in renamed.into_iter().enumerate() {
        // One that is damaged so far that it cannot be copied leaves the
        // package as it is, for `Damage::of` to say so.
        let Ok(entry) = zip.by_index_raw(i) else {
            drop(zip);
            return Ok(package);
        };
        match usual {
            Some(usual) => out.raw_copy_file_rename(entry, usual),
            None => out.raw_copy_file(entry),
        }
        .map_err(zip_error)?;
    }
    Ok(out.finish().map_err(zip_error)?.into_inner())
}

/// Whether `bytes` are an xlsx package: a zip with a workbook part.
pub(crate) fn is_package(bytes: &[u8]) -> bool {
    ZipArchive::new(Cursor::new(bytes)).is_ok_and(|mut zip| zip.by_name(WORKBOOK).is_ok())
}

/// Whether the package or the .xls workbook in `bytes`, which may be encrypted under
/// `password`, holds a VBA project. A macro-enabled file may hold none.
pub fn has_macros(bytes: &[u8], password: Option<&Password>) -> bool {
    // An .xls is a compound file as an encrypted package is.
    if bytes.starts_with(&encryption::COMPOUND_FILE) && crate::binary::xls_has_macros(bytes) {
        return true;
    }
    ZipArchive::new(Cursor::new(encryption::package_of(bytes, password)))
        .is_ok_and(|mut zip| zip.by_name(VBA_PROJECT).is_ok())
}

/// Each sheet's name and `sheetId` as the package has them, in tab order.
/// Empty if the workbook part cannot be read.
pub(crate) fn sheet_file_ids(archive: &Archive) -> Vec<(String, u32)> {
    let Some(workbook) = archive
        .read_entry(WORKBOOK)
        .and_then(|xml| Doc::parse(&xml))
    else {
        return Vec::new();
    };
    workbook
        .child("sheets")
        .map(|sheets| children(&sheets.xml))
        .unwrap_or_default()
        .iter()
        .filter_map(|sheet| {
            let tag = Tag::parse(&sheet.xml)?;
            Some((tag.get("name")?, tag.get("sheetId")?.parse().ok()?))
        })
        .collect()
}

/// `generated`, which goes into no file, with the numbers `file_ids` the
/// book's sheets have from theirs in place of its own: a workbook read from
/// it, as from a recovery copy, may be saved into that file yet, or this be
/// saved into for a book of that file, and neither is to take one sheet for
/// another.
pub(crate) fn numbered(generated: Vec<u8>, file_ids: &[Option<u32>]) -> Result<Vec<u8>, Error> {
    if file_ids.iter().all(Option::is_none) {
        return Ok(generated);
    }
    let mut next = zcel_core::free_number(file_ids.iter().flatten().copied());
    let mut taken = HashSet::new();
    let ids: Vec<u32> = (file_ids.iter())
        .map(|id| {
            let own = id.filter(|&id| id > 0 && taken.insert(id));
            own.unwrap_or_else(|| {
                next += 1;
                next - 1
            })
        })
        .collect();
    // The writer numbers them by their order, from 1.
    let of = |was: u32| ids.get((was as usize).checked_sub(1)?).copied();
    crate::patched(&generated, |name, xml| {
        if name != WORKBOOK {
            return None;
        }
        let mut doc = Doc::parse(xml)?;
        for child in &mut doc.children {
            match local(&child.name) {
                "sheets" => {
                    let sheets = children(&child.xml).into_iter().map(|sheet| {
                        let mut tag = Tag::parse(&sheet.xml)?;
                        let id = of(tag.get("sheetId")?.parse().ok()?)?;
                        tag.set("sheetId", id.to_string());
                        Some(tag.to_xml(""))
                    });
                    let sheets = sheets.collect::<Option<String>>()?;
                    child.xml = format!("<sheets>{sheets}</sheets>");
                }
                "customWorkbookViews" => {
                    child.xml = crate::custom_views::renumbered(&child.xml, of);
                }
                _ => {}
            }
        }
        Some(doc.to_xml())
    })
}

/// The `original` package with the parts of `generated` the book models
/// merged in. `file_ids` gives, for each of the book's sheets in tab order
/// (the order the generated package has them), the `sheetId` the original
/// gave it, or `None` for a sheet made since; `keep_notes` marks the sheets
/// whose comments, threads and their drawing stay as the original has them,
/// the book's notes there being unchanged. `target` decides whether the
/// result is macro-enabled; a VBA project the original has is dropped for
/// a plain `.xlsx` or `.xltx`.
pub(crate) fn merge(
    original: &[u8],
    generated: &[u8],
    file_ids: &[Option<u32>],
    keep_notes: &[bool],
    target: Format,
) -> Result<Vec<u8>, Error> {
    let mut orig = ZipArchive::new(Cursor::new(original)).map_err(zip_error)?;
    let mut built = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let orig_names: Vec<String> = entry_names(&mut orig)?;
    let has = |names: &[String], part: &str| names.iter().any(|n| n == part);

    let orig_workbook = parse_part(&mut orig, WORKBOOK)?;
    let gen_workbook = parse_part(&mut built, WORKBOOK)?;
    let mut rels = Rels::parse(&required(&mut orig, WORKBOOK_RELS)?)
        .ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let gen_rels = Rels::parse(&required(&mut built, WORKBOOK_RELS)?)
        .ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut types = Types::parse(&required(&mut orig, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let gen_types = Types::parse(&required(&mut built, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;

    let orig_sheets = sheet_entries(&orig_workbook, &rels);
    let gen_sheets = sheet_entries(&gen_workbook, &gen_rels);
    if gen_sheets.len() != file_ids.len() {
        return Err(Error::Xlsx(format!(
            "the writer produced {} sheets for {} in the book",
            gen_sheets.len(),
            file_ids.len()
        )));
    }

    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut removed: HashSet<String> = HashSet::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();

    // Where each of the book's sheets goes: its original part, or a new one.
    let mut taken: HashSet<String> = orig_names.iter().cloned().collect();
    let mut matched: HashSet<u32> = HashSet::new();
    let mut shared: HashSet<&str> = HashSet::new();
    let mut next_sheet_id = zcel_core::free_number(orig_sheets.iter().map(|s| s.sheet_id));
    // Counted on from here: working out a free one goes through them all.
    let mut next_rid = u64::from(rels.fresh_number());
    let mut next_part = 1;
    let mut placed: Vec<Placed> = Vec::new();
    for (gen_sheet, file_id) in gen_sheets.iter().zip(file_ids) {
        // Of several sheets that name one part, as Excel opens them, the
        // first keeps it and the others get one of their own.
        let original = file_id.and_then(|id| {
            orig_sheets.iter().position(|o| {
                o.sheet_id == id && !matched.contains(&id) && !shared.contains(&*o.part)
            })
        });
        match original {
            Some(index) => {
                let o = &orig_sheets[index];
                matched.insert(o.sheet_id);
                shared.insert(&o.part);
                placed.push(Placed {
                    tag: gen_sheet.tag.clone(),
                    sheet_id: o.sheet_id,
                    rid: o.rid.clone(),
                    part: o.part.clone(),
                    original: Some(index),
                });
            }
            None => {
                let part = fresh_sheet_part(&mut taken, &mut next_part);
                let rid = format!("rId{next_rid}");
                next_rid += 1;
                rels.add(
                    &rid,
                    WORKSHEET_REL,
                    part.strip_prefix("xl/").unwrap_or(&part),
                );
                types.add_override(
                    &part,
                    &gen_types
                        .type_of(&gen_sheet.part)
                        .unwrap_or_else(|| WORKSHEET_TYPE.to_owned()),
                );
                placed.push(Placed {
                    tag: gen_sheet.tag.clone(),
                    sheet_id: next_sheet_id,
                    rid,
                    part,
                    original: None,
                });
                next_sheet_id += 1;
            }
        }
    }
    let kept_sheets: HashSet<usize> = placed.iter().filter_map(|p| p.original).collect();
    let kept_ids: HashSet<&str> = placed.iter().map(|p| &*p.rid).collect();
    let mut dropped: HashSet<&str> = HashSet::new();
    for (index, o) in orig_sheets.iter().enumerate() {
        if kept_sheets.contains(&index) {
            continue;
        }
        if !kept_ids.contains(&*o.rid) {
            dropped.insert(&o.rid);
        }
        if shared.contains(&*o.part) {
            continue;
        }
        // Its drawing and charts go with it.
        for part in drawing_parts(&mut orig, &o.part) {
            removed.insert(rels_part(&part));
            types.remove_part(&part);
            removed.insert(part);
        }
        removed.insert(o.part.clone());
        removed.insert(rels_part(&o.part));
        types.remove_part(&o.part);
    }
    if !dropped.is_empty() {
        rels.remove(|r| dropped.contains(&*r.id));
    }

    // Differential formats: the original's that something kept still refers
    // to (table and pivot formats, table styles) stay, renumbered to the
    // front; the generated ones, which conditional formats refer to, follow.
    let orig_styles = text(&mut orig, STYLES).and_then(|xml| Doc::parse(&xml));
    let orig_dxfs: Vec<String> = orig_styles
        .as_ref()
        .and_then(|s| s.child("dxfs"))
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    let is_sheet_part = |name: &str| orig_sheets.iter().any(|s| s.part == *name);
    let owned_part = |name: &str| {
        [WORKBOOK, STYLES, SHARED_STRINGS, METADATA, CALC_CHAIN].contains(&name)
            || is_sheet_part(name)
            || name.ends_with(".rels")
            || !name.ends_with(".xml")
            || !name.starts_with("xl/")
    };
    let mut referenced: Vec<u32> = Vec::new();
    let mut scan = |xml: &str| {
        for_each_dxf_id(xml, |n| {
            referenced.push(n);
            None
        });
    };
    for name in orig_names.iter().filter(|n| !owned_part(n)) {
        if let Some(xml) = text(&mut orig, name) {
            scan(&xml);
        }
    }
    let mut orig_sheet_docs: HashMap<String, Doc> = HashMap::new();
    for p in placed.iter().filter(|p| p.original.is_some()) {
        if let Some(doc) = text(&mut orig, &p.part).and_then(|xml| Doc::parse(&xml)) {
            for child in &doc.children {
                if !OWNED_SHEET_ELEMENTS.contains(&local(&child.name)) {
                    scan(&child.xml);
                }
            }
            orig_sheet_docs.insert(p.part.clone(), doc);
        }
    }
    // The table styles are the book's, written from it afterwards
    // (`tables::with_table_styles`) with formats of their own.
    if let Some(styles) = &orig_styles
        && let Some(child) = styles.child("extLst")
    {
        scan(&child.xml);
    }
    referenced.retain(|&n| (n as usize) < orig_dxfs.len());
    referenced.sort_unstable();
    referenced.dedup();
    let kept_dxf: HashMap<u32, u32> = referenced
        .iter()
        .enumerate()
        .map(|(new, &old)| (old, new as u32))
        .collect();
    let kept_dxfs: Vec<String> = referenced
        .iter()
        .map(|&old| orig_dxfs[old as usize].clone())
        .collect();
    let renumber = |xml: &str| for_each_dxf_id(xml, |n| kept_dxf.get(&n).copied());
    let offset = kept_dxfs.len() as u32;
    if !kept_dxf.is_empty() {
        for name in orig_names.iter().filter(|n| !owned_part(n)) {
            if let Some(xml) = text(&mut orig, name) {
                let renumbered = renumber(&xml);
                if renumbered != xml {
                    replaced.insert(name.clone(), renumbered.into_bytes());
                }
            }
        }
    }

    // The sheets.
    for ((p, gen_sheet), &keep) in placed.iter().zip(&gen_sheets).zip(keep_notes) {
        let gen_xml = required(&mut built, &gen_sheet.part)?;
        let gen_xml = for_each_dxf_id(&gen_xml, |n| Some(n + offset));
        match p.original {
            Some(index) if orig_sheets[index].kind.ends_with("/worksheet") => {
                let orig_doc = orig_sheet_docs
                    .remove(&p.part)
                    .ok_or_else(|| malformed(&p.part))?;
                // The sheet's relationships: the original's, minus those of
                // the elements the generated sheet brings, plus its own.
                let rels_name = rels_part(&p.part);
                let had_rels = has(&orig_names, &rels_name);
                let mut orig_rels = text(&mut orig, &rels_name);
                // The pictures of a header go with the last of its text.
                let picture = header_picture(&orig_doc, &gen_xml);
                if let Some(id) = &picture {
                    orig_rels = orig_rels.map(|xml| without_rel(&xml, id));
                }
                let mut gen_rels = match text(&mut built, &rels_part(&gen_sheet.part)) {
                    Some(xml) => Some(Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?),
                    None => None,
                };
                // Notes and threads: the sheet's comments, threaded comments
                // and the drawing of the notes are the book's to write.
                let has_rel = |suffix: &str| {
                    orig_rels
                        .as_deref()
                        .is_some_and(|xml| xml.contains(&format!("{suffix}\"")))
                };
                // A sheet whose notes did not change keeps them as they were,
                // with whatever else their drawing holds.
                let owns_notes = !keep
                    && (gen_xml.contains("<legacyDrawing ")
                        || has_rel("/comments")
                        || has_rel("/threadedComment"));
                // The notes' drawing may hold form controls and other shapes
                // too, which are kept: put into the drawing written for the
                // notes, or, with no notes left, kept in the original's. The
                // drawing is read as loosely as Excel reads it; one that
                // cannot be read even so is not replaced, since what it
                // holds would go with it: the save fails instead.
                let mut vml_others: Option<(String, Doc)> = None;
                if owns_notes
                    && let Some(part) = legacy_drawing_part(&orig_doc, orig_rels.as_deref())
                    && has(&orig_names, &part)
                {
                    let others = String::from_utf8(bytes_of(&mut orig, &part)?)
                        .map_or(vml::Others::Unreadable, |xml| vml::others(&xml));
                    match others {
                        vml::Others::Kept(doc) => vml_others = Some((part, doc)),
                        vml::Others::None => {}
                        vml::Others::Unreadable => {
                            let sheet = p.tag.get("name").unwrap_or_default();
                            return Err(Error::Xlsx(format!(
                                "the drawing of the notes on sheet \"{sheet}\" ({part}) \
                                 could not be read, and saving the changed notes would \
                                 lose whatever else it holds, such as form controls"
                            )));
                        }
                    }
                }
                let gen_has_vml = gen_xml.contains("<legacyDrawing ");
                let keep_vml = vml_others.is_some() && !gen_has_vml;
                let mut owned_types = vec!["/hyperlink"];
                // Header and footer pictures sit in a VML drawing of their
                // own, related by the same type as the notes' drawing; it is
                // not the notes', so it stays whatever happens to them.
                let kept_ids: Vec<String> = orig_doc
                    .child("legacyDrawingHF")
                    .and_then(|c| Tag::parse(&c.xml))
                    .and_then(|t| t.get("r:id"))
                    .into_iter()
                    .collect();
                // Tables are the book's; `tables::prepare` sorts them out.
                let mut also_owned: Vec<&str> = vec!["tableParts"];
                if picture.is_some() {
                    also_owned.push("legacyDrawingHF");
                }
                if owns_notes {
                    owned_types.extend(["/comments", "/threadedComment"]);
                    if !keep_vml {
                        owned_types.push("/vmlDrawing");
                        also_owned.push("legacyDrawing");
                    }
                }
                if keep_vml && let Some((part, doc)) = vml_others.take() {
                    replaced.insert(part, vml::without_notes(&doc).into_bytes());
                }
                if let Some(xml) = orig_rels.as_deref().and_then(Rels::parse) {
                    for rel in xml.all() {
                        if owned_types.iter().any(|t| rel.kind.ends_with(t))
                            && !kept_ids.contains(&rel.id)
                            && rel.target_mode_internal()
                        {
                            let part = rel.part("xl/worksheets");
                            types.remove_part(&part);
                            removed.insert(part);
                        }
                    }
                }
                let mut gen_xml = gen_xml;
                let (orig_rels, sheet_tables) = tables::prepare(
                    &mut tables::Merge {
                        orig: &mut orig,
                        built: &mut built,
                        taken: &mut taken,
                        replaced: &mut replaced,
                        removed: &mut removed,
                        added: &mut added,
                        types: &mut types,
                        renumber: &renumber,
                        offset,
                    },
                    orig_rels.as_deref(),
                    gen_rels.as_mut(),
                    &mut gen_xml,
                )?;
                if let Some(gen_rels) = &mut gen_rels {
                    bring_sheet_parts(
                        gen_rels, &mut built, &gen_types, &mut taken, &removed, &mut types,
                        &mut added,
                    )?;
                    if let Some((orig_part, doc)) = vml_others
                        && let Some(rel) = gen_rels
                            .all()
                            .into_iter()
                            .find(|r| r.kind.ends_with("/vmlDrawing"))
                    {
                        let name = rel.part("xl/worksheets");
                        if let Some((_, bytes)) = added.iter_mut().find(|(n, _)| *n == name) {
                            let generated = String::from_utf8_lossy(bytes).into_owned();
                            *bytes = vml::merge(&doc, &generated)
                                .ok_or_else(|| malformed(&name))?
                                .into_bytes();
                        }
                        // What the kept shapes refer to, under the new name.
                        let orig_vml_rels = rels_part(&orig_part);
                        if name != orig_part && has(&orig_names, &orig_vml_rels) {
                            let bytes = bytes_of(&mut orig, &orig_vml_rels)?;
                            removed.insert(orig_vml_rels);
                            added.push((rels_part(&name), bytes));
                        }
                    }
                }
                let (gen_xml, rels_xml, _) = merge_sheet_rels(
                    orig_rels.as_deref(),
                    gen_rels.as_ref(),
                    &gen_xml,
                    &owned_types,
                    &kept_ids,
                )?;
                let (gen_xml, rels_xml) = tables::finish(sheet_tables, gen_xml, rels_xml)?;
                match (rels_xml, had_rels) {
                    (Some(xml), true) => {
                        replaced.insert(rels_name, xml.into_bytes());
                    }
                    (Some(xml), false) => added.push((rels_name, xml.into_bytes())),
                    (None, true) => {
                        removed.insert(rels_name);
                    }
                    (None, false) => {}
                }
                let merged = merge_sheet(&orig_doc, &gen_xml, &also_owned, &renumber)?;
                replaced.insert(p.part.clone(), merged.into_bytes());
            }
            Some(index) if orig_sheets[index].kind.ends_with("/chartsheet") => {
                if let Some(orig_doc) = orig_sheet_docs.remove(&p.part) {
                    let made = Doc::parse(&gen_xml).ok_or_else(|| malformed(&gen_sheet.part))?;
                    let picture = header_picture(&orig_doc, &gen_xml);
                    let xml = chart_sheets::merged(&orig_doc, &made, picture.is_some());
                    replaced.insert(p.part.clone(), xml.into_bytes());
                    let rels_name = rels_part(&p.part);
                    if let Some(id) = picture
                        && let Some(xml) = text(&mut orig, &rels_name)
                    {
                        replaced.insert(rels_name, without_rel(&xml, &id).into_bytes());
                    }
                }
            }
            // A dialog sheet has no cells; it stays as it is.
            Some(_) => {}
            None => {
                let mut gen_xml = gen_xml;
                let mut rels_xml = None;
                if let Some(xml) = text(&mut built, &rels_part(&gen_sheet.part)) {
                    let mut gen_rels = Rels::parse(&xml).ok_or_else(|| malformed(&p.part))?;
                    let (_, sheet_tables) = tables::prepare(
                        &mut tables::Merge {
                            orig: &mut orig,
                            built: &mut built,
                            taken: &mut taken,
                            replaced: &mut replaced,
                            removed: &mut removed,
                            added: &mut added,
                            types: &mut types,
                            renumber: &renumber,
                            offset,
                        },
                        None,
                        Some(&mut gen_rels),
                        &mut gen_xml,
                    )?;
                    bring_sheet_parts(
                        &mut gen_rels,
                        &mut built,
                        &gen_types,
                        &mut taken,
                        &removed,
                        &mut types,
                        &mut added,
                    )?;
                    let rels = (!gen_rels.doc.children.is_empty()).then(|| gen_rels.to_xml());
                    (gen_xml, rels_xml) = tables::finish(sheet_tables, gen_xml, rels)?;
                }
                added.push((p.part.clone(), gen_xml.into_bytes()));
                if let Some(xml) = rels_xml {
                    added.push((rels_part(&p.part), xml.into_bytes()));
                }
            }
        }
    }

    // The workbook.
    let rid_key = orig_sheets
        .first()
        .and_then(|s| {
            s.tag
                .attrs
                .iter()
                .map(|(k, _)| k.clone())
                .find(|k| k.ends_with(":id"))
        })
        .unwrap_or_else(|| "r:id".to_owned());
    let sheets_xml: String = placed
        .iter()
        .map(|p| {
            let mut tag = p.tag.clone();
            tag.set("sheetId", p.sheet_id.to_string());
            tag.remove("r:id");
            tag.set(&rid_key, p.rid.clone());
            tag.to_xml("")
        })
        .collect();
    let mut names: Vec<String> = gen_workbook
        .child("definedNames")
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    let place = |index| placed.iter().position(|p| p.original == Some(index));
    keep_name_kinds(&mut names, &orig_workbook, place, target.keeps_macros());
    // Built-in names are the original's to keep, except the filter range,
    // an advanced filter's ranges, print areas and print titles, which the
    // book writes itself.
    for child in orig_workbook
        .children_named("definedNames")
        .flat_map(|d| children(&d.xml))
    {
        let Some((mut tag, inner)) = split_element(&child.xml) else {
            continue;
        };
        let name = tag.get("name").unwrap_or_default();
        if !name.starts_with("_xlnm.")
            || name == "_xlnm._FilterDatabase"
            || crate::advanced_filter_name(&name).is_some()
            || crate::print::is_print_name(&name)
        {
            continue;
        }
        match tag.get("localSheetId") {
            Some(index) => {
                let Some(index) = index.parse::<usize>().ok() else {
                    continue;
                };
                let Some(now) = placed.iter().position(|p| p.original == Some(index)) else {
                    continue;
                };
                tag.set("localSheetId", now.to_string());
                names.push(tag.to_xml(inner));
            }
            None => names.push(child.xml.clone()),
        }
    }
    let defined_names = if names.is_empty() {
        Vec::new()
    } else {
        vec![format!("<definedNames>{}</definedNames>", names.concat())]
    };
    let dates_1904 = gen_workbook
        .child("workbookPr")
        .and_then(|pr| Tag::parse(&pr.xml))
        .and_then(|tag| tag.get("date1904"))
        .is_some_and(|v| v == "1" || v == "true");
    let workbook_pr = match (
        orig_workbook.child("workbookPr"),
        gen_workbook.child("workbookPr"),
    ) {
        (Some(o), _) => {
            let (mut tag, inner) = split_element(&o.xml).ok_or_else(|| malformed(WORKBOOK))?;
            if dates_1904 {
                tag.set("date1904", "1");
            } else {
                tag.remove("date1904");
            }
            vec![tag.to_xml(inner)]
        }
        (None, Some(g)) => vec![g.xml.clone()],
        (None, None) => Vec::new(),
    };
    let active_tab = gen_workbook
        .child("bookViews")
        .map(|v| children(&v.xml))
        .and_then(|views| views.first().and_then(|v| Tag::parse(&v.xml)))
        .and_then(|tag| tag.get_raw("activeTab"));
    let book_views = match (
        orig_workbook.child("bookViews"),
        gen_workbook.child("bookViews"),
    ) {
        (Some(o), _) => {
            let mut views = children(&o.xml);
            if let Some(first) = views.first_mut()
                && let Some((mut tag, inner)) = split_element(&first.xml)
            {
                match &active_tab {
                    Some(tab) => tag.set("activeTab", tab.clone()),
                    None => tag.remove("activeTab"),
                }
                let first_sheet = tag.get("firstSheet").and_then(|s| s.parse::<usize>().ok());
                if first_sheet.is_some_and(|i| i >= placed.len()) {
                    tag.remove("firstSheet");
                }
                first.xml = tag.to_xml(inner);
            }
            let xml: String = views.into_iter().map(|v| v.xml).collect();
            vec![format!("<bookViews>{xml}</bookViews>")]
        }
        (None, Some(g)) => vec![g.xml.clone()],
        (None, None) => Vec::new(),
    };
    // Excel recalculates on open, since the values written are zcel's. The
    // calculation options are the book's, as the generated part has them.
    let calc_pr = match (orig_workbook.child("calcPr"), gen_workbook.child("calcPr")) {
        (Some(o), generated) => {
            let (mut tag, inner) = split_element(&o.xml).ok_or_else(|| malformed(WORKBOOK))?;
            tag.set("fullCalcOnLoad", "1");
            let generated = generated.and_then(|g| Tag::parse(&g.xml));
            for attr in CALC_ATTRIBUTES {
                match generated.as_ref().and_then(|g| g.get(attr)) {
                    Some(v) => tag.set(attr, v),
                    None => tag.remove(attr),
                }
            }
            vec![tag.to_xml(inner)]
        }
        (None, Some(g)) => vec![g.xml.clone()],
        (None, None) => Vec::new(),
    };
    let mut workbook_replacements: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    workbook_replacements.insert("sheets", vec![format!("<sheets>{sheets_xml}</sheets>")]);
    workbook_replacements.insert("definedNames", defined_names);
    workbook_replacements.insert("workbookPr", workbook_pr);
    workbook_replacements.insert("bookViews", book_views);
    workbook_replacements.insert("calcPr", calc_pr);
    // Custom views are the book's too; the sheet each has in front goes
    // by the file's numbers.
    let file_number = |number: u32| {
        let at = gen_sheets.iter().position(|s| s.sheet_id == number)?;
        Some(placed[at].sheet_id)
    };
    workbook_replacements.insert(
        "customWorkbookViews",
        gen_workbook
            .child("customWorkbookViews")
            .map(|c| crate::custom_views::renumbered(&c.xml, file_number))
            .into_iter()
            .collect(),
    );
    // Protection is the book's, as the generated part has it.
    workbook_replacements.insert(
        "workbookProtection",
        gen_workbook
            .children_named("workbookProtection")
            .map(|c| c.xml.clone())
            .collect(),
    );
    let mut root = orig_workbook.root.clone();
    add_namespaces(&mut root, &gen_workbook.root);
    let body = merge_children(
        &orig_workbook.children,
        &workbook_replacements,
        WORKBOOK_ORDER,
    );
    replaced.insert(
        WORKBOOK.to_owned(),
        format!("{}{}", orig_workbook.prolog, root.to_xml(&body.concat())).into_bytes(),
    );

    // The calculation chain lists formula cells that may no longer be
    // there; Excel rebuilds it.
    if has(&orig_names, CALC_CHAIN) {
        removed.insert(CALC_CHAIN.to_owned());
        rels.remove(|r| r.kind.ends_with("/calcChain"));
        types.remove_part(CALC_CHAIN);
    }
    if !target.keeps_macros() && has(&orig_names, VBA_PROJECT) {
        removed.insert(VBA_PROJECT.to_owned());
        rels.remove(|r| r.kind.ends_with("/vbaProject"));
        types.remove_part(VBA_PROJECT);
    }
    types.set_type(WORKBOOK, main_type(target));

    // Parts the book models outright come from the generated package. The
    // theme stays the original's, as its colours are what the cells meant.
    let gen_names = entry_names(&mut built)?;
    for part in [SHARED_STRINGS, STYLES, METADATA, THEME] {
        let in_orig = has(&orig_names, part);
        let in_gen = has(&gen_names, part);
        let bytes = match part {
            STYLES => {
                let gen_styles = required(&mut built, STYLES)?;
                Some(
                    merge_styles(orig_styles.as_ref(), &gen_styles, &kept_dxfs, &renumber)?
                        .into_bytes(),
                )
            }
            _ if in_gen => Some(bytes_of(&mut built, part)?),
            _ => None,
        };
        match (bytes, in_orig) {
            (Some(bytes), true) if part != THEME => {
                replaced.insert(part.to_owned(), bytes);
            }
            (Some(_), true) => {}
            (Some(bytes), false) => {
                let relative = part.strip_prefix("xl/").unwrap_or(part);
                if let Some(rel) = gen_rels.all().into_iter().find(|r| r.part("xl") == part) {
                    let id = rels.fresh_id();
                    rels.add(&id, &rel.kind, relative);
                }
                if let Some(content_type) = gen_types.type_of(part) {
                    types.add_override(part, &content_type);
                }
                added.push((part.to_owned(), bytes));
            }
            // Shared strings the cells no longer refer to go; metadata the
            // generated package has no need of is left as it was.
            (None, true) if part == SHARED_STRINGS => {
                removed.insert(part.to_owned());
                rels.remove(|r| r.kind.ends_with("/sharedStrings"));
                types.remove_part(part);
            }
            (None, _) => {}
        }
    }

    // The persons threads are by: the book's, as the generated package
    // lists them when it wrote threads, or else the original's.
    if let Some(rel) = gen_rels
        .all()
        .into_iter()
        .find(|r| r.kind.ends_with("/person"))
    {
        for rel in rels
            .all()
            .into_iter()
            .filter(|r| r.kind.ends_with("/person"))
        {
            let part = rel.part("xl");
            types.remove_part(&part);
            removed.insert(part);
        }
        rels.remove(|r| r.kind.ends_with("/person"));
        let part = rel.part("xl");
        let bytes = bytes_of(&mut built, &part)?;
        let id = rels.fresh_id();
        rels.add(&id, &rel.kind, part.strip_prefix("xl/").unwrap_or(&part));
        if let Some(content_type) = gen_types.type_of(&part) {
            types.add_override(&part, &content_type);
        }
        if has(&orig_names, &part) {
            removed.remove(&part);
            replaced.insert(part, bytes);
        } else {
            added.push((part, bytes));
        }
    }

    replaced.insert(WORKBOOK_RELS.to_owned(), rels.to_xml().into_bytes());
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());

    // The original's entries in their order, then the new ones.
    rewrite_zip(&mut orig, replaced, &removed, added)
}

/// Where one of the book's sheets ends up in the merged package.
struct Placed {
    /// The generated `<sheet>` element, with the name and state zcel has.
    tag: Tag,
    sheet_id: u32,
    rid: String,
    part: String,
    /// Index into the original's sheets, for one the original had.
    original: Option<usize>,
}

/// A `<sheet>` of a workbook part, with the part it refers to.
struct SheetEntry {
    name: String,
    sheet_id: u32,
    rid: String,
    part: String,
    /// The relationship type: worksheet, chartsheet, dialogsheet.
    kind: String,
    tag: Tag,
}

fn sheet_entries(workbook: &Doc, rels: &Rels) -> Vec<SheetEntry> {
    let by_id = rels.by_ids();
    workbook
        .child("sheets")
        .map(|s| children(&s.xml))
        .unwrap_or_default()
        .iter()
        .filter_map(|sheet| {
            let tag = Tag::parse(&sheet.xml)?;
            let name = tag.get("name")?;
            let sheet_id = tag.get("sheetId")?.parse().ok()?;
            let rid = tag
                .attrs
                .iter()
                .find(|(k, _)| k == "r:id" || k.ends_with(":id"))
                .map(|(_, v)| unescape(v))?;
            let rel = by_id.get(&rid)?;
            Some(SheetEntry {
                name,
                sheet_id,
                rid,
                part: rel.part("xl"),
                kind: rel.kind.clone(),
                tag,
            })
        })
        .collect()
}

/// A worksheet part with the generated sheet's cells, layout, filter,
/// merges, conditional formats and validations in place of the original's,
/// and everything else as the original had it. `renumber` maps the
/// differential format ids the kept elements refer to.
fn merge_sheet(
    orig: &Doc,
    gen_xml: &str,
    also_owned: &[&str],
    renumber: &dyn Fn(&str) -> String,
) -> Result<String, Error> {
    let built = Doc::parse(gen_xml).ok_or_else(|| malformed("a generated worksheet"))?;
    let mut root = orig.root.clone();
    add_namespaces(&mut root, &built.root);
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for name in OWNED_SHEET_ELEMENTS.iter().chain(also_owned) {
        replace.insert(
            name,
            built.children_named(name).map(|c| c.xml.clone()).collect(),
        );
    }
    replace.insert(
        "sheetPr",
        merge_sheet_pr(orig.child("sheetPr"), built.child("sheetPr")),
    );
    for (name, elements) in crate::print::merge_elements(orig, &built) {
        replace.insert(name, elements);
    }
    replace.insert(
        "ignoredErrors",
        crate::ignored_errors::merge(
            orig.child("ignoredErrors").map(|c| c.xml.as_str()),
            built.child("ignoredErrors").map(|c| c.xml.as_str()),
        ),
    );
    replace.insert(
        "sheetViews",
        merge_sheet_views(orig.child("sheetViews"), built.child("sheetViews")),
    );
    replace.insert(
        "extLst",
        merge_extensions(orig.child("extLst"), built.child("extLst")),
    );
    replace.insert(
        "customSheetViews",
        crate::custom_views::merge(orig.child("customSheetViews"), &built),
    );
    // Consolidate's settings are the book's when it has them; a source in
    // another file leaves the original's.
    if let Some(c) = built.child("dataConsolidate") {
        replace.insert("dataConsolidate", vec![c.xml.clone()]);
    }
    // The sheet's phonetic font, like each string's, is the writer's
    // first: the original's numbering of fonts is not kept.
    if let Some(p) = orig.child("phoneticPr") {
        replace.insert("phoneticPr", vec![crate::rich::with_first_font(&p.xml)]);
    }
    let kept: Vec<Child> = orig
        .children
        .iter()
        .map(|c| Child {
            name: c.name.clone(),
            xml: renumber(&c.xml),
        })
        .collect();
    let body = merge_children(&kept, &replace, WORKSHEET_ORDER);
    Ok(format!("{}{}", orig.prolog, root.to_xml(&body.concat())))
}

/// The original's sheet properties (code name, tab colour, outline and
/// page setup properties) with the generated filter mode, sides of the
/// outline's summary lines and fit to page.
fn merge_sheet_pr(orig: Option<&Child>, built: Option<&Child>) -> Vec<String> {
    match (orig, built) {
        (None, None) => Vec::new(),
        (None, Some(g)) => vec![g.xml.clone()],
        (Some(o), built) => {
            let Some((mut tag, inner)) = split_element(&o.xml) else {
                return vec![o.xml.clone()];
            };
            let filter_mode = built
                .and_then(|g| Tag::parse(&g.xml))
                .and_then(|t| t.get_raw("filterMode"));
            match filter_mode {
                Some(v) => tag.set("filterMode", v),
                None => tag.remove("filterMode"),
            }
            let fit = built.is_some_and(|g| g.xml.contains("fitToPage=\"1\""));
            let sides = built
                .map(|g| children(&g.xml))
                .unwrap_or_default()
                .iter()
                .find(|c| local(&c.name) == "outlinePr")
                .and_then(|c| Tag::parse(&c.xml));
            let inner = crate::outline::with_summary_sides(inner, sides.as_ref());
            let inner = crate::print::with_fit_to_page(&inner, fit);
            if inner.is_empty() && tag.attrs.is_empty() {
                return Vec::new();
            }
            vec![tag.to_xml(&inner)]
        }
    }
}

/// The first view with the original's direction and other settings
/// under the generated gridlines, headings, zeros, formulas, view, zooms,
/// tab and pane; the original's
/// selection stays while the panes are as they were.
fn merge_sheet_views(orig: Option<&Child>, built: Option<&Child>) -> Vec<String> {
    let gen_views = built.map(|g| children(&g.xml)).unwrap_or_default();
    let orig_views = orig.map(|o| children(&o.xml)).unwrap_or_default();
    let Some(first_gen) = gen_views.first() else {
        return orig.map(|o| vec![o.xml.clone()]).unwrap_or_default();
    };
    let Some((gen_tag, _)) = split_element(&first_gen.xml) else {
        return vec![built.map(|g| g.xml.clone()).unwrap_or_default()];
    };
    let gen_children = children(&first_gen.xml);
    let (mut tag, orig_children) = match orig_views.first().and_then(|o| split_element(&o.xml)) {
        Some((tag, _)) => (tag, children(&orig_views[0].xml)),
        None => (gen_tag.clone(), Vec::new()),
    };
    for (k, v) in &gen_tag.attrs {
        tag.set(k, v.clone());
    }
    for k in [
        "showGridLines",
        "showFormulas",
        "showZeros",
        "showRowColHeaders",
        "rightToLeft",
        "showRuler",
        "showWhiteSpace",
        "showOutlineSymbols",
        "tabSelected",
        "topLeftCell",
        "view",
        "zoomScale",
        "zoomScaleNormal",
        "zoomScaleSheetLayoutView",
        "zoomScalePageLayoutView",
    ] {
        if !gen_tag.has(k) {
            tag.remove(k);
        }
    }
    let has_pane = |cs: &[Child]| cs.iter().any(|c| local(&c.name) == "pane");
    // Frozen and split panes are the book's.
    let inner = if !gen_children.is_empty() {
        gen_children
    } else if has_pane(&orig_children) {
        // Unfrozen: the selections referred to panes that are gone.
        Vec::new()
    } else {
        orig_children
    };
    let inner: String = inner.into_iter().map(|c| c.xml).collect();
    let mut views = vec![tag.to_xml(&inner)];
    views.extend(orig_views.into_iter().skip(1).map(|v| v.xml));
    vec![format!("<sheetViews>{}</sheetViews>", views.concat())]
}

/// The original's extensions other than those the book models, then the
/// generated ones.
fn merge_extensions(orig: Option<&Child>, built: Option<&Child>) -> Vec<String> {
    let mut exts: Vec<String> = orig
        .map(|o| children(&o.xml))
        .unwrap_or_default()
        .into_iter()
        .filter(|ext| {
            let uri = Tag::parse(&ext.xml)
                .and_then(|t| t.get("uri"))
                .unwrap_or_default()
                .to_uppercase();
            !OWNED_SHEET_EXTENSIONS.contains(&uri.as_str())
        })
        .map(|ext| ext.xml)
        .collect();
    exts.extend(
        built
            .map(|g| children(&g.xml))
            .unwrap_or_default()
            .into_iter()
            .map(|ext| ext.xml),
    );
    if exts.is_empty() {
        Vec::new()
    } else {
        vec![format!("<extLst>{}</extLst>", exts.concat())]
    }
}

/// The generated stylesheet with the kept differential formats in front of
/// its own, and the original's colours and extensions.
fn merge_styles(
    orig: Option<&Doc>,
    gen_xml: &str,
    kept_dxfs: &[String],
    renumber: &dyn Fn(&str) -> String,
) -> Result<String, Error> {
    let gen_xml = match orig {
        Some(orig) => with_normal_font(orig, gen_xml),
        None => gen_xml.to_owned(),
    };
    let built = Doc::parse(&gen_xml).ok_or_else(|| malformed(STYLES))?;
    let mut dxfs: Vec<String> = kept_dxfs.to_vec();
    if let Some(d) = built.child("dxfs") {
        dxfs.extend(children(&d.xml).into_iter().map(|c| c.xml));
    }
    let dxfs_xml = if dxfs.is_empty() {
        r#"<dxfs count="0"/>"#.to_owned()
    } else {
        format!(r#"<dxfs count="{}">{}</dxfs>"#, dxfs.len(), dxfs.concat())
    };
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    replace.insert("dxfs", vec![dxfs_xml]);
    let mut root = built.root.clone();
    if let Some(orig) = orig {
        add_namespaces(&mut root, &orig.root);
        for name in ["colors", "extLst"] {
            if let Some(child) = orig.child(name) {
                replace.insert(name, vec![renumber(&child.xml)]);
            }
        }
        // Named cell styles, with what they refer to.
        for (name, elements) in merge_named_styles(orig, &built) {
            replace.insert(name, elements);
        }
    }
    let body = merge_children(&built.children, &replace, STYLES_ORDER);
    Ok(format!("{}{}", built.prolog, root.to_xml(&body.concat())))
}

/// The generated stylesheet with its first font, the default one, as the
/// original wrote it when it is the same family and size: what the writer
/// leaves out (the theme's `scheme`, a `charset`) stays.
fn with_normal_font(orig: &Doc, gen_xml: &str) -> String {
    let first = |fonts: Option<&Child>| {
        fonts.and_then(|f| children(&f.xml).into_iter().next().map(|c| c.xml))
    };
    let font_of = |font: &str| {
        crate::styles::default_font(&format!("<styleSheet><fonts>{font}</fonts></styleSheet>"))
    };
    let Some(built) = Doc::parse(gen_xml) else {
        return gen_xml.to_owned();
    };
    match (first(orig.child("fonts")), first(built.child("fonts"))) {
        // An unprefixed font, which the generated stylesheet can hold.
        (Some(o), Some(g)) if o != g && o.starts_with("<font") && font_of(&o) == font_of(&g) => {
            gen_xml.replacen(&g, &o, 1)
        }
        _ => gen_xml.to_owned(),
    }
}

/// `original`'s children with those named in `replace` swapped for the
/// given elements (none to drop them), in place of the first original of
/// that name or, when there was none, at the place `order` gives the name.
/// Children `order` does not know stay where they were.
pub(crate) fn merge_children(
    original: &[Child],
    replace: &BTreeMap<&str, Vec<String>>,
    order: &[&str],
) -> Vec<String> {
    let rank = |name: &str| order.iter().position(|n| *n == name);
    let mut pending: Vec<(usize, &str)> = replace
        .keys()
        .filter(|name| !original.iter().any(|c| local(&c.name) == **name))
        .filter_map(|name| Some((rank(name)?, *name)))
        .collect();
    pending.sort_unstable();
    let mut pending = pending.into_iter().peekable();
    let mut out = Vec::new();
    let mut done: HashSet<&str> = HashSet::new();
    for child in original {
        let name = local(&child.name);
        if let Some(r) = rank(name) {
            while let Some(&(pr, pname)) = pending.peek() {
                if pr >= r {
                    break;
                }
                out.extend(replace[pname].iter().cloned());
                pending.next();
            }
        }
        if let Some((key, replacement)) = replace.get_key_value(name) {
            if done.insert(key) {
                out.extend(replacement.iter().cloned());
            }
            continue;
        }
        out.push(child.xml.clone());
    }
    for (_, name) in pending {
        out.extend(replace[name].iter().cloned());
    }
    out
}

/// Adds to `tag` the namespace declarations `from` has that it lacks, and
/// the ignorable prefixes.
fn add_namespaces(tag: &mut Tag, from: &Tag) {
    for (k, v) in &from.attrs {
        if k.starts_with("xmlns") && !tag.has(k) {
            tag.attrs.push((k.clone(), v.clone()));
        }
    }
    if let Some(theirs) = from.get_raw("mc:Ignorable") {
        let mut ours: Vec<String> = tag
            .get_raw("mc:Ignorable")
            .unwrap_or_default()
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        for prefix in theirs.split_whitespace() {
            if !ours.iter().any(|p| p == prefix) {
                ours.push(prefix.to_owned());
            }
        }
        tag.set("mc:Ignorable", ours.join(" "));
    }
}

/// `xml` with every `dxfId`-like attribute value (`dxfId`, `dataDxfId`,
/// `headerRowDxfId` and so on) passed through `map`, replaced where it
/// returns a new id.
fn for_each_dxf_id(xml: &str, mut map: impl FnMut(u32) -> Option<u32>) -> String {
    const NEEDLE: &str = "xfId=\"";
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    loop {
        let found = rest
            .match_indices(NEEDLE)
            .find(|(i, _)| *i > 0 && matches!(rest.as_bytes()[i - 1], b'd' | b'D'));
        let Some((i, _)) = found else {
            out.push_str(rest);
            return out;
        };
        let value_start = i + NEEDLE.len();
        let Some(len) = rest[value_start..].find('"') else {
            out.push_str(rest);
            return out;
        };
        let digits = &rest[value_start..value_start + len];
        out.push_str(&rest[..value_start]);
        match digits.parse::<u32>().ok().and_then(&mut map) {
            Some(n) => out.push_str(&n.to_string()),
            None => out.push_str(digits),
        }
        rest = &rest[value_start + len..];
    }
}

/// A worksheet part's name that is not `taken`, from the number `next` on.
fn fresh_sheet_part(taken: &mut HashSet<String>, next: &mut usize) -> String {
    loop {
        let name = format!("xl/worksheets/sheet{next}.xml");
        *next += 1;
        if !is_taken(taken, &name) {
            taken.insert(name.clone());
            return name;
        }
    }
}

/// The relationships part of `part`: `xl/worksheets/sheet1.xml` has
/// `xl/worksheets/_rels/sheet1.xml.rels`.
fn rels_part(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// The part a relationship target names, relative to the part in `base`.
/// Some programs write backslashes, which lead to the same part.
pub(crate) fn resolve(base: &str, target: &str) -> String {
    let target = &*target.replace('\\', "/");
    if let Some(absolute) = target.strip_prefix('/') {
        return absolute.to_owned();
    }
    let mut segments: Vec<&str> = base.split('/').filter(|s| !s.is_empty()).collect();
    for segment in target.split('/') {
        match segment {
            ".." => {
                segments.pop();
            }
            "" | "." => {}
            s => segments.push(s),
        }
    }
    segments.join("/")
}

// ---- Relationships and content types -----------------------------------

#[derive(Clone)]
struct Rel {
    id: String,
    kind: String,
    target: String,
    /// The target is outside the package (`TargetMode="External"`).
    external: bool,
}

impl Rel {
    /// The part the relationship points at, from a part in `base`.
    fn part(&self, base: &str) -> String {
        resolve(base, &self.target)
    }

    fn target_mode_internal(&self) -> bool {
        !self.external
    }
}

struct Rels {
    doc: Doc,
    /// What [`Self::by_ids`] gives, made when an id is first asked for: a
    /// file may name a relationship once for each of very many. It is kept
    /// in step with `doc`, which only the methods here change.
    ids: std::cell::OnceCell<HashMap<String, Rel>>,
}

/// The id for a number format beside those that have `used`: a file's own
/// start at 164.
pub(crate) fn free_format(used: impl Iterator<Item = u32>) -> u32 {
    let past = used.filter_map(|id| id.checked_sub(163));
    163 + zcel_core::free_number(past)
}

impl Rels {
    fn parse(xml: &str) -> Option<Self> {
        Doc::parse(xml).map(|doc| Self {
            doc,
            ids: Default::default(),
        })
    }

    /// A relationships part with nothing in it yet.
    fn empty() -> Self {
        Self {
            doc: Doc {
                prolog: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
                    .to_owned(),
                root: Tag {
                    name: "Relationships".to_owned(),
                    attrs: vec![("xmlns".to_owned(), PACKAGE_RELS_NS.to_owned())],
                },
                children: Vec::new(),
            },
            ids: Default::default(),
        }
    }

    fn all(&self) -> Vec<Rel> {
        self.doc
            .children_named("Relationship")
            .filter_map(|c| {
                let tag = Tag::parse(&c.xml)?;
                Some(Rel {
                    id: tag.get("Id")?,
                    kind: tag.get("Type")?,
                    target: tag.get("Target")?,
                    external: tag.get("TargetMode").as_deref() == Some("External"),
                })
            })
            .collect()
    }

    /// All of them by id, the first where several have the same.
    fn by_ids(&self) -> HashMap<String, Rel> {
        let mut out = HashMap::new();
        for rel in self.all() {
            out.entry(rel.id.clone()).or_insert(rel);
        }
        out
    }

    fn by_id(&self, id: &str) -> Option<Rel> {
        self.ids.get_or_init(|| self.by_ids()).get(id).cloned()
    }

    fn fresh_id(&self) -> String {
        format!("rId{}", self.fresh_number())
    }

    fn fresh_number(&self) -> u32 {
        let all = self.all();
        let used = all
            .iter()
            .filter_map(|r| r.id.strip_prefix("rId")?.parse::<u32>().ok());
        zcel_core::free_number(used)
    }

    /// The elements, to change them.
    fn children_mut(&mut self) -> &mut Vec<Child> {
        self.ids.take();
        &mut self.doc.children
    }

    /// Puts one that is added in the list by id, if that is made.
    fn list(&mut self, id: &str, kind: &str, target: &str, external: bool) {
        if let Some(ids) = self.ids.get_mut() {
            ids.entry(id.to_owned()).or_insert_with(|| Rel {
                id: id.to_owned(),
                kind: kind.to_owned(),
                target: target.to_owned(),
                external,
            });
        }
    }

    fn add(&mut self, id: &str, kind: &str, target: &str) {
        self.list(id, kind, target, false);
        self.doc.children.push(Child {
            name: "Relationship".to_owned(),
            xml: format!(
                r#"<Relationship Id="{}" Type="{}" Target="{}"/>"#,
                escape(id),
                escape(kind),
                escape(target)
            ),
        });
    }

    /// Adds a relationship to something outside the package.
    fn add_external(&mut self, id: &str, kind: &str, target: &str) {
        self.list(id, kind, target, true);
        self.doc.children.push(Child {
            name: "Relationship".to_owned(),
            xml: format!(
                r#"<Relationship Id="{}" Type="{}" Target="{}" TargetMode="External"/>"#,
                escape(id),
                escape(kind),
                escape(target)
            ),
        });
    }

    fn remove(&mut self, drop: impl Fn(&Rel) -> bool) {
        self.children_mut().retain(|c| {
            let Some(tag) = Tag::parse(&c.xml) else {
                return true;
            };
            let rel = Rel {
                id: tag.get("Id").unwrap_or_default(),
                kind: tag.get("Type").unwrap_or_default(),
                target: tag.get("Target").unwrap_or_default(),
                external: tag.get("TargetMode").as_deref() == Some("External"),
            };
            !drop(&rel)
        });
    }

    fn to_xml(&self) -> String {
        self.doc.to_xml()
    }
}

struct Types {
    doc: Doc,
}

/// The content types of a package by what they are given to.
#[derive(Default)]
struct TypesByPart {
    /// By the part's name, with a slash before it.
    overrides: HashMap<String, Option<String>>,
    /// By the extension in lower case.
    defaults: HashMap<String, Option<String>>,
}

impl TypesByPart {
    /// The content type of `part`, as [`Types::type_of`] gives it.
    fn type_of(&self, part: &str) -> Option<String> {
        if let Some(found) = self.overrides.get(&format!("/{part}")) {
            return found.clone();
        }
        let extension = part.rsplit('.').next()?.to_ascii_lowercase();
        self.defaults.get(&extension).cloned().flatten()
    }
}

impl Types {
    /// A list with nothing in it yet.
    fn empty() -> Self {
        Self {
            doc: Doc {
                prolog: "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
                    .to_owned(),
                root: Tag {
                    name: "Types".to_owned(),
                    attrs: vec![(
                        "xmlns".to_owned(),
                        "http://schemas.openxmlformats.org/package/2006/content-types".to_owned(),
                    )],
                },
                children: Vec::new(),
            },
        }
    }

    fn parse(xml: &str) -> Option<Self> {
        Doc::parse(xml).map(|doc| Self { doc })
    }

    /// Whether `child` could be the `Override` of the part called `name`: a
    /// name is written as it is but for entities. Going through all of a
    /// long list for each part, reading only those is what bounds the time.
    fn may_name(child: &Child, name: &str) -> bool {
        child.xml.contains(name) || child.xml.contains('&')
    }

    /// The content type of `part`, by override or by extension.
    fn type_of(&self, part: &str) -> Option<String> {
        if let Some(tag) = self.override_tag(part) {
            return tag.get("ContentType");
        }
        let extension = part.rsplit('.').next()?;
        (self.doc.children.iter())
            .filter(|c| local(&c.name) == "Default")
            .filter_map(|c| Tag::parse(&c.xml))
            .find(|t| {
                t.get("Extension")
                    .is_some_and(|e| e.eq_ignore_ascii_case(extension))
            })
            .and_then(|t| t.get("ContentType"))
    }

    /// The first `Override` for `part`.
    fn override_tag(&self, part: &str) -> Option<Tag> {
        let name = format!("/{part}");
        (self.doc.children.iter())
            .filter(|c| local(&c.name) == "Override" && Self::may_name(c, &name))
            .filter_map(|c| Tag::parse(&c.xml))
            .find(|t| t.get("PartName").as_deref() == Some(&name))
    }

    /// All of them, for one who asks after many parts: [`Self::type_of`]
    /// goes through the whole list.
    fn by_part(&self) -> TypesByPart {
        let mut out = TypesByPart::default();
        for tag in self.doc.children.iter().filter_map(|c| Tag::parse(&c.xml)) {
            let (key, types) = match local(&tag.name) {
                "Override" => (tag.get("PartName"), &mut out.overrides),
                "Default" => (
                    tag.get("Extension").map(|e| e.to_ascii_lowercase()),
                    &mut out.defaults,
                ),
                _ => continue,
            };
            if let Some(key) = key {
                types.entry(key).or_insert_with(|| tag.get("ContentType"));
            }
        }
        out
    }

    /// The content type an `Override` gives `part`, if one does.
    fn override_of(&self, part: &str) -> Option<String> {
        self.override_tag(part)?.get("ContentType")
    }

    fn add_default(&mut self, extension: &str, content_type: &str) {
        // Defaults come before overrides in the parts Excel writes.
        let at = self
            .doc
            .children
            .iter()
            .position(|c| local(&c.name) == "Override")
            .unwrap_or(self.doc.children.len());
        self.doc.children.insert(
            at,
            Child {
                name: "Default".to_owned(),
                xml: format!(
                    r#"<Default Extension="{}" ContentType="{}"/>"#,
                    escape(extension),
                    escape(content_type)
                ),
            },
        );
    }

    fn remove_part(&mut self, part: &str) {
        let name = format!("/{part}");
        self.doc.children.retain(|c| {
            !Self::may_name(c, &name)
                || Tag::parse(&c.xml)
                    .and_then(|t| t.get("PartName"))
                    .is_none_or(|p| p != name)
        });
    }

    fn add_override(&mut self, part: &str, content_type: &str) {
        self.remove_part(part);
        self.doc.children.push(Child {
            name: "Override".to_owned(),
            xml: format!(
                r#"<Override PartName="/{}" ContentType="{}"/>"#,
                escape(part),
                escape(content_type)
            ),
        });
    }

    fn set_type(&mut self, part: &str, content_type: &str) {
        let name = format!("/{part}");
        for child in &mut self.doc.children {
            if Self::may_name(child, &name)
                && let Some((mut tag, inner)) = split_element(&child.xml)
                && tag.get("PartName").as_deref() == Some(&name)
            {
                tag.set("ContentType", escape(content_type));
                child.xml = tag.to_xml(inner);
                return;
            }
        }
        self.add_override(part, content_type);
    }

    fn to_xml(&self) -> String {
        self.doc.to_xml()
    }
}

// ---- XML ---------------------------------------------------------------

/// A start tag: the element's name and its attributes with their values as
/// written, escapes and all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tag {
    pub(crate) name: String,
    pub(crate) attrs: Vec<(String, String)>,
}

impl Tag {
    fn from_start(e: &BytesStart<'_>) -> Option<Self> {
        let name = e.name().as_ref().to_owned();
        let attrs = e
            .attributes()
            .flatten()
            .map(|a| (a.key.as_ref().to_owned(), a.value.into_owned()))
            .collect();
        Some(Self { name, attrs })
    }

    /// The start tag of the element `xml` holds.
    pub(crate) fn parse(xml: &str) -> Option<Self> {
        let mut reader = Reader::from_str(xml);
        loop {
            match reader.read_event().ok()? {
                Event::Start(e) | Event::Empty(e) => return Self::from_start(&e),
                Event::Eof => return None,
                _ => {}
            }
        }
    }

    pub(crate) fn has(&self, key: &str) -> bool {
        self.attrs.iter().any(|(k, _)| k == key)
    }

    /// The value as written.
    fn get_raw(&self, key: &str) -> Option<String> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }

    /// The value with escapes resolved.
    pub(crate) fn get(&self, key: &str) -> Option<String> {
        self.get_raw(key).map(|v| unescape(&v))
    }

    /// Sets the value as written: already escaped.
    pub(crate) fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attrs.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.attrs.push((key.to_owned(), value)),
        }
    }

    pub(crate) fn remove(&mut self, key: &str) {
        self.attrs.retain(|(k, _)| k != key);
    }

    /// The element with `inner` as its content; empty content gives a
    /// self-closing tag.
    pub(crate) fn to_xml(&self, inner: &str) -> String {
        let mut out = format!("<{}", self.name);
        for (k, v) in &self.attrs {
            out.push(' ');
            out.push_str(k);
            out.push_str("=\"");
            out.push_str(v);
            out.push('"');
        }
        if inner.is_empty() {
            out.push_str("/>");
        } else {
            out.push('>');
            out.push_str(inner);
            out.push_str("</");
            out.push_str(&self.name);
            out.push('>');
        }
        out
    }
}

/// One child element of a parsed element, as written.
#[derive(Debug, Clone)]
pub(crate) struct Child {
    /// The qualified name, prefix included.
    pub(crate) name: String,
    pub(crate) xml: String,
}

/// An XML part split into what comes before the root element, the root's
/// start tag and the root's children, each as written.
#[derive(Debug, Clone)]
pub(crate) struct Doc {
    pub(crate) prolog: String,
    pub(crate) root: Tag,
    pub(crate) children: Vec<Child>,
}

impl Doc {
    pub(crate) fn parse(xml: &str) -> Option<Self> {
        // The reader does not count a byte order mark in its places.
        let xml = xml.strip_prefix('\u{feff}').unwrap_or(xml);
        let mut reader = Reader::from_str(xml);
        let mut depth = 0usize;
        let mut prolog_end = 0;
        let mut root = None;
        let mut children = Vec::new();
        let mut child_start = 0;
        let mut child_name = String::new();
        loop {
            let start = usize::try_from(reader.buffer_position()).ok()?;
            let event = reader.read_event().ok()?;
            let end = usize::try_from(reader.buffer_position()).ok()?;
            match event {
                Event::Eof => break,
                Event::Start(e) => {
                    if depth == 0 {
                        prolog_end = start;
                        root = Some(Tag::from_start(&e)?);
                    } else if depth == 1 {
                        child_start = start;
                        child_name = e.name().as_ref().to_owned();
                    }
                    depth += 1;
                }
                Event::Empty(e) => {
                    if depth == 0 {
                        prolog_end = start;
                        root = Some(Tag::from_start(&e)?);
                    } else if depth == 1 {
                        children.push(Child {
                            name: e.name().as_ref().to_owned(),
                            xml: xml[start..end].to_owned(),
                        });
                    }
                }
                Event::End(_) => {
                    depth = depth.checked_sub(1)?;
                    if depth == 1 {
                        children.push(Child {
                            name: std::mem::take(&mut child_name),
                            xml: xml[child_start..end].to_owned(),
                        });
                    }
                }
                _ => {}
            }
        }
        Some(Self {
            prolog: xml[..prolog_end].to_owned(),
            root: root?,
            children,
        })
    }

    /// The first child with the local name `name`.
    pub(crate) fn child(&self, name: &str) -> Option<&Child> {
        self.children_named(name).next()
    }

    pub(crate) fn children_named<'a>(&'a self, name: &str) -> impl Iterator<Item = &'a Child> + 'a {
        let name = name.to_owned();
        self.children.iter().filter(move |c| local(&c.name) == name)
    }

    pub(crate) fn to_xml(&self) -> String {
        let inner: String = self.children.iter().map(|c| c.xml.as_str()).collect();
        format!("{}{}", self.prolog, self.root.to_xml(&inner))
    }
}

/// The children of the element `xml` holds.
pub(crate) fn children(xml: &str) -> Vec<Child> {
    Doc::parse(xml).map(|d| d.children).unwrap_or_default()
}

/// The start tag of the element `xml` holds, and its content as written.
pub(crate) fn split_element(xml: &str) -> Option<(Tag, &str)> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                let tag = Tag::from_start(&e)?;
                let start_end = usize::try_from(reader.buffer_position()).ok()?;
                let end = xml.rfind("</")?;
                return Some((tag, xml.get(start_end..end)?));
            }
            Event::Empty(e) => return Some((Tag::from_start(&e)?, "")),
            Event::Eof => return None,
            _ => {}
        }
    }
}

/// The local part of a qualified name.
pub(crate) fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn unescape(raw: &str) -> String {
    quick_xml::escape::unescape(raw).map_or_else(|_| raw.to_owned(), |v| v.into_owned())
}

pub(crate) fn escape(text: &str) -> String {
    quick_xml::escape::escape(text).into_owned()
}

// ---- Zip ---------------------------------------------------------------

fn zip_error(e: zip::result::ZipError) -> Error {
    Error::Xlsx(e.to_string())
}

fn malformed(part: &str) -> Error {
    Error::Xlsx(format!("{part} could not be read"))
}

fn entry_names(zip: &mut Zip<'_>) -> Result<Vec<String>, Error> {
    (0..zip.len())
        .map(|i| {
            let entry = zip.by_index(i).map_err(zip_error)?;
            Ok(entry.name().map_err(zip_error)?.into_owned())
        })
        .collect()
}

fn bytes_of(zip: &mut Zip<'_>, name: &str) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    zip.by_name(name)
        .map_err(zip_error)?
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Part `name` as text, read as loading read it: bad UTF-8 replaced.
fn text(zip: &mut Zip<'_>, name: &str) -> Option<String> {
    let mut bytes = Vec::new();
    zip.by_name(name).ok()?.read_to_end(&mut bytes).ok()?;
    Some(crate::archive::lenient(bytes).0)
}

fn required(zip: &mut Zip<'_>, name: &str) -> Result<String, Error> {
    text(zip, name).ok_or_else(|| Error::Xlsx(format!("the package has no {name}")))
}

fn parse_part(zip: &mut Zip<'_>, name: &str) -> Result<Doc, Error> {
    Doc::parse(&required(zip, name)?).ok_or_else(|| malformed(name))
}

// ---- Theme colours -----------------------------------------------------

/// The generated package with colours the book named by theme named so
/// again. The writer puts every colour down as rgb; here each `rgb`
/// attribute in the stylesheet and the worksheets whose value stands
/// for another colour (`color_marks`) becomes that colour: `theme` and
/// `tint` attributes, or the value another colour's stood in for.
pub(crate) fn with_theme_colors(
    generated: &[u8],
    themes: &HashMap<u32, zcel_core::Color>,
) -> Result<Vec<u8>, Error> {
    if themes.is_empty() {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let names = entry_names(&mut zip)?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for name in names {
        let is_sheet = name.starts_with("xl/worksheets/") && name.ends_with(".xml");
        if name != STYLES && !is_sheet {
            continue;
        }
        let Some(xml) = text(&mut zip, &name) else {
            continue;
        };
        let themed = name_by_theme(&xml, themes);
        if themed != xml {
            replaced.insert(name, themed.into_bytes());
        }
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// `xml` with each `rgb="AARRGGBB"` attribute whose value `themes` knows
/// replaced by the colour it stands for.
fn name_by_theme(xml: &str, themes: &HashMap<u32, zcel_core::Color>) -> String {
    const NEEDLE: &str = " rgb=\"";
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(i) = rest.find(NEEDLE) {
        let value_start = i + NEEDLE.len();
        let Some(len) = rest[value_start..].find('"') else {
            break;
        };
        let hex = &rest[value_start..value_start + len];
        let rgb = u32::from_str_radix(hex, 16).ok().map(|v| v & 0xff_ffff);
        out.push_str(&rest[..i]);
        match rgb.and_then(|rgb| themes.get(&rgb)).map(|c| (c, c.theme())) {
            Some((_, Some((index, tint)))) => {
                out.push_str(&format!(" theme=\"{index}\""));
                if tint != 0. {
                    out.push_str(&format!(" tint=\"{tint}\""));
                }
            }
            Some((color, None)) => out.push_str(&format!(" rgb=\"FF{:06X}\"", color.to_rgb())),
            None => out.push_str(&rest[i..value_start + len + 1]),
        }
        rest = &rest[value_start + len + 1..];
    }
    out.push_str(rest);
    out
}

/// The named cell styles of the original (`cellStyleXfs` and `cellStyles`)
/// carried into the generated stylesheet, with the fonts, fills, borders
/// and number formats they refer to appended after the generated ones.
/// Returns the elements to replace, or nothing when the original has only
/// the Normal style.
fn merge_named_styles(orig: &Doc, built: &Doc) -> Vec<(&'static str, Vec<String>)> {
    let list = |doc: &Doc, name: &str| -> Vec<String> {
        doc.child(name)
            .map(|c| children(&c.xml).into_iter().map(|k| k.xml).collect())
            .unwrap_or_default()
    };
    let orig_xfs = list(orig, "cellStyleXfs");
    let orig_styles = list(orig, "cellStyles");
    if orig_xfs.len() <= 1 || orig_styles.len() <= 1 {
        return Vec::new();
    }
    let mut fonts = list(built, "fonts");
    let mut fills = list(built, "fills");
    let mut borders = list(built, "borders");
    let mut num_fmts = list(built, "numFmts");
    let (orig_fonts, orig_fills, orig_borders) = (
        list(orig, "fonts"),
        list(orig, "fills"),
        list(orig, "borders"),
    );
    let orig_num_fmts = list(orig, "numFmts");
    let fmt_id = |xml: &str| Tag::parse(xml).and_then(|t| t.get("numFmtId")?.parse::<u32>().ok());
    // The code as written, escapes and all: both lists are XML.
    let fmt_code = |xml: &str| Tag::parse(xml).and_then(|t| t.get_raw("formatCode"));
    // Where each of the original's custom formats is in the new list.
    let mut fmt_map: HashMap<u32, u32> = HashMap::new();
    let mut maps: [HashMap<usize, usize>; 3] = Default::default();
    let mut xfs = Vec::new();
    for xf in &orig_xfs {
        let Some((mut tag, inner)) = split_element(xf) else {
            continue;
        };
        let lists: [(&str, &Vec<String>, &mut Vec<String>); 3] = [
            ("fontId", &orig_fonts, &mut fonts),
            ("fillId", &orig_fills, &mut fills),
            ("borderId", &orig_borders, &mut borders),
        ];
        for ((key, from, into), map) in lists.into_iter().zip(maps.iter_mut()) {
            let Some(old) = tag.get(key).and_then(|v| v.parse::<usize>().ok()) else {
                continue;
            };
            let Some(element) = from.get(old) else {
                continue;
            };
            let new = *map.entry(old).or_insert_with(|| {
                into.push(element.clone());
                into.len() - 1
            });
            tag.set(key, new.to_string());
        }
        // A custom number format is found by its code, not its id: the
        // generated stylesheet numbers its own formats from 164 too, so
        // the original's id may be another format's there. Ids below 164
        // are built in and mean the same everywhere.
        if let Some(id) = tag.get("numFmtId").and_then(|v| v.parse::<u32>().ok())
            && id >= 164
            && let Some(code) = orig_num_fmts
                .iter()
                .find(|f| fmt_id(f) == Some(id))
                .and_then(|f| fmt_code(f))
        {
            let new = *fmt_map.entry(id).or_insert_with(|| {
                let same = num_fmts
                    .iter()
                    .find(|f| fmt_code(f).as_ref() == Some(&code))
                    .and_then(|f| fmt_id(f));
                same.unwrap_or_else(|| {
                    // The original's id where it is free, else a new one.
                    let taken = num_fmts.iter().any(|f| fmt_id(f) == Some(id));
                    let new = if taken {
                        free_format(num_fmts.iter().filter_map(|f| fmt_id(f)))
                    } else {
                        id
                    };
                    num_fmts.push(format!(r#"<numFmt numFmtId="{new}" formatCode="{code}"/>"#));
                    new
                })
            });
            tag.set("numFmtId", new.to_string());
        }
        xfs.push(tag.to_xml(inner));
    }
    let wrap = |name: &str, items: &[String]| {
        vec![format!(
            "<{name} count=\"{}\">{}</{name}>",
            items.len(),
            items.concat()
        )]
    };
    let mut out = vec![
        ("fonts", wrap("fonts", &fonts)),
        ("fills", wrap("fills", &fills)),
        ("borders", wrap("borders", &borders)),
        ("cellStyleXfs", wrap("cellStyleXfs", &xfs)),
        ("cellStyles", wrap("cellStyles", &orig_styles)),
    ];
    if !num_fmts.is_empty() {
        out.push(("numFmts", wrap("numFmts", &num_fmts)));
    }
    out
}

// ---- AutoFilter --------------------------------------------------------

/// The generated package with each sheet's AutoFilter written in full:
/// the writer puts in the range, and this adds the columns' criteria of
/// every kind, the last sort, the filter mode and the formats colour
/// filters refer to. Beside each filter goes the last sort of a block of
/// the sheet apart from it.
pub(crate) fn with_filters(
    generated: &[u8],
    filters: &[(Option<&AutoFilter>, Option<&SortState>)],
) -> Result<Vec<u8>, Error> {
    let wanted = |f: &&AutoFilter| {
        !f.columns.is_empty() || f.sort_state.is_some() || !f.buttonless.is_empty()
    };
    if !filters
        .iter()
        .any(|(f, sort)| sort.is_some() || f.filter(wanted).is_some())
    {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let styles = parse_part(&mut zip, STYLES)?;
    let mut dxfs: Vec<String> = styles
        .child("dxfs")
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    let dxfs_before = dxfs.len();
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for (sheet, (filter, sort)) in sheet_entries(&workbook, &rels).iter().zip(filters) {
        let filter = filter.filter(wanted);
        if filter.is_none() && sort.is_none() {
            continue;
        }
        let doc = parse_part(&mut zip, &sheet.part)?;
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        if let Some(sort) = sort {
            replace.insert("sortState", vec![sort_xml(sort, &mut dxfs)]);
        }
        let mut filtering = false;
        if let Some(filter) = filter {
            replace.insert("autoFilter", vec![filter_xml(filter, true, &mut dxfs)]);
            filtering = !filter.columns.is_empty();
        }
        if filtering {
            let pr = match doc.child("sheetPr").and_then(|c| split_element(&c.xml)) {
                Some((mut tag, inner)) => {
                    tag.set("filterMode", "1");
                    tag.to_xml(inner)
                }
                None => r#"<sheetPr filterMode="1"/>"#.to_owned(),
            };
            replace.insert("sheetPr", vec![pr]);
        }
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(sheet.part.clone(), xml.into_bytes());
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
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// The `<autoFilter>` for `filter`, with its last sort inside when `sorted`,
/// adding the formats its colour filters refer to to `dxfs`.
pub(crate) fn filter_xml(filter: &AutoFilter, sorted: bool, dxfs: &mut Vec<String>) -> String {
    let mut inner = String::new();
    let columns: std::collections::BTreeSet<u32> = filter
        .columns
        .keys()
        .chain(filter.buttonless.keys())
        .copied()
        .collect();
    for col in columns {
        let content = filter
            .columns
            .get(&col)
            .and_then(|f| filter_column_xml(f, dxfs));
        let button = match filter.buttonless.get(&col) {
            Some(NoButton::Hidden) => r#" hiddenButton="1""#,
            Some(NoButton::Merged) => r#" showButton="0""#,
            None if content.is_none() => continue,
            None => "",
        };
        inner.push_str(&format!(
            r#"<filterColumn colId="{}"{button}>{}</filterColumn>"#,
            col - filter.range.start.col,
            content.unwrap_or_default()
        ));
    }
    if let Some(sort) = filter.sort_state.as_ref().filter(|_| sorted) {
        inner.push_str(&sort_xml(sort, dxfs));
    }
    if inner.is_empty() {
        format!(r#"<autoFilter ref="{}"/>"#, filter.range)
    } else {
        format!(r#"<autoFilter ref="{}">{inner}</autoFilter>"#, filter.range)
    }
}

/// What Excel puts before the icons of Excel 2010, by which it filters and
/// sorts too: one it finds where the older ones go makes it refuse the
/// whole file.
const NEWER_ICONS: &str = r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><mc:Choice Requires="x14"><x14:"#;

/// The `<sortState>` for `sort`, adding the formats keys by colour refer to
/// to `dxfs`.
pub(crate) fn sort_xml(sort: &SortState, dxfs: &mut Vec<String>) -> String {
    let mut out = String::from("<sortState");
    if sort.left_to_right {
        out.push_str(r#" columnSort="1""#);
    }
    if sort.case_sensitive {
        out.push_str(r#" caseSensitive="1""#);
    }
    if let Some(method) = &sort.method {
        out.push_str(&format!(r#" sortMethod="{}""#, escape(method)));
    }
    out.push_str(&format!(r#" ref="{}">"#, sort.range));
    for key in &sort.keys {
        let newer = matches!(key.by, SortBy::Icon { style, index: Some(_) } if style.is_x14());
        out.push_str(if newer { NEWER_ICONS } else { "<" });
        out.push_str("sortCondition");
        if key.descending {
            out.push_str(r#" descending="1""#);
        }
        match key.by {
            SortBy::Value => {}
            SortBy::Color { font, .. } => out.push_str(if font {
                r#" sortBy="fontColor""#
            } else {
                r#" sortBy="cellColor""#
            }),
            SortBy::Icon { .. } => out.push_str(r#" sortBy="icon""#),
        }
        out.push_str(&format!(r#" ref="{}""#, key.range));
        if let Some(list) = &key.custom_list {
            out.push_str(&format!(r#" customList="{}""#, escape(list)));
        }
        match key.by {
            SortBy::Value => {}
            SortBy::Color { color, font } => {
                dxfs.push(match font {
                    true => font_color_dxf(color),
                    false => color_dxf(color, false),
                });
                out.push_str(&format!(r#" dxfId="{}""#, dxfs.len() - 1));
            }
            // By no icon Excel names no set.
            SortBy::Icon { index: None, .. } => {}
            SortBy::Icon {
                style,
                index: Some(index),
            } => out.push_str(&format!(r#" iconSet="{}" iconId="{index}""#, style.name())),
        }
        out.push_str("/>");
        if newer {
            out.push_str("</mc:Choice></mc:AlternateContent>");
        }
    }
    out.push_str("</sortState>");
    out
}

/// The format a sort by font colour refers to. Unlike a filter's it is a
/// font: a fill Excel reads as black, whatever its colour.
fn font_color_dxf(color: Option<Color>) -> String {
    let color = color.map_or(r#"<color auto="1"/>"#.to_owned(), crate::styles::color_xml);
    format!("<dxf><font>{color}</font></dxf>")
}

/// The format a filter by colour or a sort by fill refers to, as Excel
/// writes it: the colour, a font's too, as a solid fill's foreground over
/// white; no fill as no pattern, the automatic font colour as an automatic
/// foreground.
fn color_dxf(color: Option<Color>, font: bool) -> String {
    match (color, font) {
        (Some(c), _) => format!(
            r#"<dxf><fill><patternFill patternType="solid">{}<bgColor rgb="FFFFFFFF"/></patternFill></fill></dxf>"#,
            crate::styles::color_xml(c).replacen("color", "fgColor", 1)
        ),
        (None, false) => r#"<dxf><fill><patternFill patternType="none"><fgColor indexed="64"/><bgColor indexed="65"/></patternFill></fill></dxf>"#.to_owned(),
        (None, true) => r#"<dxf><fill><patternFill patternType="solid"><fgColor auto="1"/><bgColor indexed="65"/></patternFill></fill></dxf>"#.to_owned(),
    }
}

/// The content of a `<filterColumn>` for `filter`, adding the format a
/// colour filter refers to; `None` for a filter that shows everything.
fn filter_column_xml(filter: &ColumnFilter, dxfs: &mut Vec<String>) -> Option<String> {
    let Some(criteria) = &filter.criteria else {
        if filter.values.is_empty() && filter.dates.is_empty() && !filter.blanks {
            return None;
        }
        let mut xml = String::from(if filter.blanks {
            r#"<filters blank="1">"#
        } else {
            "<filters>"
        });
        for value in &filter.values {
            xml.push_str(&format!(r#"<filter val="{}"/>"#, escape(value)));
        }
        for date in &filter.dates {
            xml.push_str(&format!(r#"<dateGroupItem year="{}""#, date.year));
            let levels = zcel_core::DateGroup::LEVELS;
            for (part, n) in levels[1..].iter().zip(date.within()) {
                xml.push_str(&format!(r#" {part}="{n}""#));
            }
            let level = levels[date.level()];
            xml.push_str(&format!(r#" dateTimeGrouping="{level}"/>"#));
        }
        xml.push_str("</filters>");
        return Some(xml);
    };
    Some(match criteria {
        Criteria::Custom { first, second, and } => {
            // Excel leaves out the operator when it is "equal".
            let condition = |c: &Condition| match c.op {
                FilterOp::Equal => format!(r#"<customFilter val="{}"/>"#, escape(&c.value)),
                op => format!(
                    r#"<customFilter operator="{}" val="{}"/>"#,
                    op.name(),
                    escape(&c.value)
                ),
            };
            let mut xml = String::from(if *and {
                r#"<customFilters and="1">"#
            } else {
                "<customFilters>"
            });
            xml.push_str(&condition(first));
            if let Some(second) = second {
                xml.push_str(&condition(second));
            }
            xml.push_str("</customFilters>");
            xml
        }
        Criteria::Top {
            top,
            percent,
            count,
        } => format!(
            r#"<top10{}{} val="{count}"{}/>"#,
            if *top { "" } else { r#" top="0""# },
            if *percent { r#" percent="1""# } else { "" },
            filter
                .bounds
                .map_or_else(String::new, |b| format!(r#" filterVal="{}""#, b.val))
        ),
        Criteria::Dynamic(kind) => {
            let mut attrs = String::new();
            if let Some(b) = filter.bounds {
                attrs.push_str(&format!(r#" val="{}""#, b.val));
                if let Some(max) = b.max {
                    attrs.push_str(&format!(r#" maxVal="{max}""#));
                }
            }
            format!(r#"<dynamicFilter type="{}"{attrs}/>"#, kind.name())
        }
        Criteria::Color { color, font } => {
            dxfs.push(color_dxf(*color, *font));
            format!(
                r#"<colorFilter dxfId="{}"{}/>"#,
                dxfs.len() - 1,
                if *font { r#" cellColor="0""# } else { "" }
            )
        }
        // By no icon Excel names the first set there is.
        Criteria::Icon { index: None, .. } => r#"<iconFilter iconSet="3Arrows"/>"#.to_owned(),
        Criteria::Icon {
            style,
            index: Some(index),
        } => {
            let icon = format!(
                r#"iconFilter iconSet="{}" iconId="{index}"/>"#,
                style.name()
            );
            if style.is_x14() {
                // As Excel writes it, with a filter for programs that do
                // not know the icons, which shows every row.
                format!(
                    r#"{NEWER_ICONS}{icon}</mc:Choice><mc:Fallback><customFilters><customFilter val=""/><customFilter operator="notEqual" val=" "/></customFilters></mc:Fallback></mc:AlternateContent>"#
                )
            } else {
                format!("<{icon}")
            }
        }
    })
}

// ---- Notes -------------------------------------------------------------

/// Notes and threads read from a package.
pub(crate) struct ReadNotes {
    /// Each worksheet's notes and threads, by sheet name.
    pub(crate) sheets: HashMap<String, Vec<(CellRef, Note)>>,
    /// Who the threads are by.
    pub(crate) persons: Vec<Person>,
}

/// The notes of every worksheet in the package: legacy comments as notes,
/// threaded comments with their replies, and the persons the threads are
/// by. A thread's placeholder note, which Excel writes for versions that
/// cannot read threads, is not a note of its own. `None` if the package
/// cannot be read.
pub(crate) fn read_notes(archive: &Archive) -> Option<ReadNotes> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let persons = threads::read_persons(
        rels.all()
            .into_iter()
            .filter(|r| r.kind.ends_with("/person"))
            .filter_map(|r| archive.read_entry(&r.part("xl"))),
    );
    let mut sheets = HashMap::new();
    for sheet in sheet_entries(&workbook, &rels) {
        let Some(sheet_rels) = archive
            .read_entry(&rels_part(&sheet.part))
            .and_then(|x| Rels::parse(&x))
        else {
            continue;
        };
        let part_of = |suffix: &str| {
            sheet_rels
                .all()
                .into_iter()
                .find(|r| r.kind.ends_with(suffix))
                .map(|r| r.part("xl/worksheets"))
        };
        let mut notes = part_of("/threadedComment")
            .and_then(|part| archive.read_entry(&part))
            .map_or_else(Vec::new, |xml| threads::read_threads(&xml, &persons));
        if let Some(xml) = part_of("/comments").and_then(|part| archive.read_entry(&part)) {
            let threaded: HashSet<CellRef> = notes.iter().map(|(at, _)| *at).collect();
            notes.extend(legacy_notes(&xml).into_iter().filter(|(at, note)| {
                !threaded.contains(at)
                    && !note.author.as_deref().is_some_and(|a| a.starts_with("tc="))
            }));
        }
        // Each note's box, from the sheet's drawings (a header picture's
        // drawing has no notes).
        if !notes.is_empty() {
            let boxes: HashMap<CellRef, zcel_core::NoteBox> = sheet_rels
                .all()
                .into_iter()
                .filter(|r| r.kind.ends_with("/vmlDrawing"))
                .filter_map(|r| archive.read_entry(&r.part("xl/worksheets")))
                .flat_map(|xml| vml::note_boxes(&xml))
                .collect();
            for (at, note) in &mut notes {
                note.shape = boxes.get(at).copied();
            }
        }
        if !notes.is_empty() {
            sheets.insert(sheet.name, notes);
        }
    }
    Some(ReadNotes { sheets, persons })
}

/// Notes from a comments part. Excel writes the author in bold as the
/// first run, "Author:" and a line break; that prefix is taken off. Each
/// note keeps its runs as the file had them (see [`CommentMeta::kept`]).
fn legacy_notes(xml: &str) -> Vec<(CellRef, Note)> {
    let Some(doc) = Doc::parse(xml) else {
        return Vec::new();
    };
    let authors: Vec<String> = doc
        .child("authors")
        .map(|a| children(&a.xml))
        .unwrap_or_default()
        .iter()
        .map(|a| inner_text(&a.xml))
        .collect();
    doc.child("commentList")
        .map(|l| children(&l.xml))
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            let tag = Tag::parse(&c.xml)?;
            let at: CellRef = tag.get("ref")?.parse().ok()?;
            let author = tag
                .get("authorId")
                .and_then(|i| i.parse::<usize>().ok())
                .and_then(|i| authors.get(i))
                .filter(|a| !a.is_empty())
                .cloned();
            let element = children(&c.xml)
                .into_iter()
                .find(|t| local(&t.name) == "text");
            // Excel breaks lines with CR LF; the book keeps LF.
            let mut text = element
                .as_ref()
                .map(|t| runs_text(&t.xml).replace("\r\n", "\n"))
                .unwrap_or_default();
            if let Some(a) = &author
                && let Some(rest) = text.strip_prefix(&format!("{a}:"))
            {
                text = rest.strip_prefix('\n').unwrap_or(rest).to_owned();
            }
            // The runs as the file has them, written back while the text
            // stays as read: a note Excel wrote with no author line, or
            // in fonts of its own, keeps them. Only runs in the default
            // namespace fit the part the writer makes.
            let runs = element
                .filter(|t| t.name == "text")
                .and_then(|t| split_element(&t.xml).map(|(_, inner)| inner.to_owned()))
                .filter(|runs| !runs.is_empty())
                .unwrap_or_default();
            let meta = CommentMeta {
                kept_text: if runs.is_empty() {
                    String::new()
                } else {
                    text.clone()
                },
                kept: runs,
                ..CommentMeta::default()
            };
            Some((
                at,
                Note {
                    author,
                    meta,
                    ..Note::new(text, None)
                },
            ))
        })
        .collect()
}

/// The text of every `<t>` in a rich text element, run after run.
fn runs_text(xml: &str) -> String {
    let mut out = String::new();
    let mut reader = Reader::from_str(xml);
    // Where the text begins, inside a `<t>`.
    let mut text = None;
    loop {
        let before = reader.buffer_position() as usize;
        match reader.read_event() {
            Ok(Event::Start(e)) if text.is_none() && e.local_name().as_ref() == "t" => {
                text = Some(reader.buffer_position() as usize);
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "t" => {
                if let Some(raw) = text.take().and_then(|from| xml.get(from..before)) {
                    out.push_str(&unescape(raw));
                }
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// The text content of an element with no child elements.
pub(crate) fn inner_text(xml: &str) -> String {
    split_element(xml).map_or_else(String::new, |(_, inner)| unescape(inner))
}

/// Brings the parts a generated sheet's relationships point at into the
/// output under names that collide with nothing kept, rewriting the
/// relationship targets to match, with their content types.
#[allow(clippy::too_many_arguments)]
fn bring_sheet_parts(
    gen_rels: &mut Rels,
    built: &mut Zip<'_>,
    gen_types: &Types,
    taken: &mut HashSet<String>,
    removed: &HashSet<String>,
    types: &mut Types,
    added: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), Error> {
    for child in gen_rels.children_mut() {
        let Some((mut tag, inner)) = split_element(&child.xml) else {
            continue;
        };
        if tag.get("TargetMode").as_deref() == Some("External") {
            continue;
        }
        let Some(target) = tag.get("Target") else {
            continue;
        };
        let part = resolve("xl/worksheets", &target);
        let name = if is_taken(taken, &part) && !removed.contains(&part) {
            fresh_part(&part, taken)
        } else {
            part.clone()
        };
        taken.insert(name.clone());
        added.push((name.clone(), bytes_of(built, &part)?));
        if name != part {
            let relative = format!("../{}", name.strip_prefix("xl/").unwrap_or(&name));
            tag.set("Target", escape(&relative));
            child.xml = tag.to_xml(inner);
        }
        match gen_types.override_of(&part) {
            Some(content_type) => types.add_override(&name, &content_type),
            None => {
                if let Some(extension) = name.rsplit('.').next()
                    && types.type_of(&name).is_none()
                    && let Some(content_type) = gen_types.type_of(&part)
                {
                    types.add_default(extension, &content_type);
                }
            }
        }
    }
    Ok(())
}

/// The parts a worksheet's drawing is made of: the drawing part and what
/// it refers to in turn (charts, their styles and colours), but not
/// images, which another sheet's drawing may show too.
fn drawing_parts(zip: &mut Zip<'_>, sheet_part: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut from = vec![sheet_part.to_owned()];
    while let Some(part) = from.pop() {
        let Some(rels) = text(zip, &rels_part(&part)).and_then(|x| Rels::parse(&x)) else {
            continue;
        };
        let dir = part.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
        for rel in rels.all() {
            // From the sheet, only its drawing; from there, everything.
            if rel.external || (part == sheet_part && !rel.kind.ends_with("/drawing")) {
                continue;
            }
            let target = rel.part(&dir);
            if target.starts_with("xl/media/") || parts.contains(&target) {
                continue;
            }
            parts.push(target.clone());
            from.push(target);
        }
    }
    parts
}

/// The relationship of the pictures in the header and footer of the sheet
/// `orig`, when the sheet written for the book, `gen_xml`, has lost the
/// header and footer the file had.
fn header_picture(orig: &Doc, gen_xml: &str) -> Option<String> {
    let id = Tag::parse(&orig.child("legacyDrawingHF")?.xml)?.get("r:id")?;
    let said = |sheet: &Doc| {
        let text = sheet.child("headerFooter").map(|h| inner_text(&h.xml));
        text.is_some_and(|t| !t.trim().is_empty())
    };
    (said(orig) && !said(&Doc::parse(gen_xml)?)).then_some(id)
}

/// The relationships part `xml` without the relationship `id`.
fn without_rel(xml: &str, id: &str) -> String {
    Rels::parse(xml).map_or_else(
        || xml.to_owned(),
        |mut rels| {
            rels.remove(|r| r.id == id);
            rels.to_xml()
        },
    )
}

/// The VML part a worksheet's `legacyDrawing` refers to, the drawing its
/// notes are in.
fn legacy_drawing_part(sheet: &Doc, rels: Option<&str>) -> Option<String> {
    let id = Tag::parse(&sheet.child("legacyDrawing")?.xml)?.get("r:id")?;
    let rel = Rels::parse(rels?)?.by_id(&id)?;
    rel.target_mode_internal()
        .then(|| rel.part("xl/worksheets"))
}

/// A part name like `part` not in `taken`: the number before its extension
/// (added if there is none) counted up.
fn fresh_part(part: &str, taken: &HashSet<String>) -> String {
    let (stem, extension) = part.rsplit_once('.').unwrap_or((part, ""));
    let digits = stem.len() - stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let base = &stem[..stem.len() - digits];
    (1..)
        .map(|n| format!("{base}{n}.{extension}"))
        .find(|name| !is_taken(taken, name))
        .expect("some number is free")
}

/// Whether a part called `name` is among `taken`. Names that differ in case
/// alone are one: Excel calls a package with both damaged.
fn is_taken(taken: &HashSet<String>, name: &str) -> bool {
    taken.contains(name) || taken.iter().any(|t| t.eq_ignore_ascii_case(name))
}

// ---- Advanced filters --------------------------------------------------

/// The hidden name Excel keeps a sheet's filtered list under.
pub(crate) const FILTER_DATABASE: &str = "_xlnm._FilterDatabase";

/// The range a name such as `Sheet1!$A$1:$B$6` refers to.
pub(crate) fn name_range(formula: &str) -> Option<zcel_core::CellRange> {
    let cells = formula.rsplit('!').next()?.replace('$', "");
    let (a, b) = cells.split_once(':').unwrap_or((&cells, &cells));
    Some(zcel_core::CellRange::new(a.parse().ok()?, b.parse().ok()?))
}

/// A sheet's advanced filter, for [`with_advanced_filters`].
pub(crate) struct AdvancedFilterEntry {
    /// Where the sheet is among the book's sheets.
    pub index: usize,
    /// The sheet's name as a formula writes it.
    pub sheet: String,
    pub filter: zcel_core::AdvancedFilter,
}

/// The generated package with each sheet's advanced filter: the list as
/// the sheet's hidden `_xlnm._FilterDatabase`, and `filterMode` on the
/// sheet while the filter hides rows, without which Excel offers no way
/// to clear it.
pub(crate) fn with_advanced_filters(
    generated: &[u8],
    filters: &[AdvancedFilterEntry],
) -> Result<Vec<u8>, Error> {
    if filters.is_empty() {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let entries = sheet_entries(&workbook, &rels);
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut names: Vec<String> = workbook
        .child("definedNames")
        .map(|d| children(&d.xml).into_iter().map(|c| c.xml).collect())
        .unwrap_or_default();
    for entry in filters {
        let range = entry.filter.range;
        let cell =
            |at: zcel_core::CellRef| format!("${}${}", zcel_core::column_name(at.col), at.row + 1);
        names.push(format!(
            r#"<definedName name="{FILTER_DATABASE}" localSheetId="{}" hidden="1">{}!{}:{}</definedName>"#,
            entry.index,
            // In text, as Excel writes it: quotes stay as they are.
            entry
                .sheet
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;"),
            cell(range.start),
            cell(range.end),
        ));
        let Some(sheet) = entries.get(entry.index).filter(|_| entry.filter.active) else {
            continue;
        };
        let doc = parse_part(&mut zip, &sheet.part)?;
        let pr = match doc.child("sheetPr").and_then(|c| split_element(&c.xml)) {
            Some((mut tag, inner)) => {
                tag.set("filterMode", "1");
                tag.to_xml(inner)
            }
            None => r#"<sheetPr filterMode="1"/>"#.to_owned(),
        };
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert("sheetPr", vec![pr]);
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(sheet.part.clone(), xml.into_bytes());
    }
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    replace.insert(
        "definedNames",
        vec![format!("<definedNames>{}</definedNames>", names.concat())],
    );
    let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
    let xml = format!(
        "{}{}",
        workbook.prolog,
        workbook.root.to_xml(&body.concat())
    );
    replaced.insert(WORKBOOK.to_owned(), xml.into_bytes());
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// The generated package with an element called `name` on some sheets, by
/// their places among the book's.
pub(crate) fn with_sheet_element(
    generated: &[u8],
    name: &str,
    elements: &[(usize, String)],
) -> Result<Vec<u8>, Error> {
    if elements.is_empty() {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let entries = sheet_entries(&workbook, &rels);
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for (index, element) in elements {
        let Some(sheet) = entries.get(*index) else {
            continue;
        };
        let doc = parse_part(&mut zip, &sheet.part)?;
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(name, vec![element.clone()]);
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(sheet.part.clone(), xml.into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

// ---- Defined names -----------------------------------------------------

/// What a file says of a name that zcel does not go by: that it is a
/// macro or a function, how it is run and what is told of it.
const NAME_KINDS: [&str; 11] = [
    "customMenu",
    "description",
    "help",
    "statusBar",
    "function",
    "vbProcedure",
    "xlm",
    "functionGroupId",
    "shortcutKey",
    "publishToServer",
    "workbookParameter",
];

/// Gives the `names` written what the original workbook says of those of
/// the same name; `place` is where a sheet of the original is now. Excel
/// opens no file without `macros` that says a name is one.
fn keep_name_kinds(
    names: &mut [String],
    original: &Doc,
    place: impl Fn(usize) -> Option<usize>,
    macros: bool,
) {
    // By the name, and the sheet it is of.
    type Kinds<'a> = HashMap<(String, Option<usize>), Vec<(&'a str, String)>>;
    let mut kinds = Kinds::new();
    for child in original
        .children_named("definedNames")
        .flat_map(|d| children(&d.xml))
    {
        let Some(tag) = Tag::parse(&child.xml) else {
            continue;
        };
        let said: Vec<(&str, String)> = NAME_KINDS
            .into_iter()
            .filter(|key| macros || *key != "xlm")
            .filter_map(|key| Some((key, tag.get_raw(key)?)))
            .collect();
        let sheet = tag.get("localSheetId").map(|i| i.parse().ok());
        let sheet = match sheet {
            None => None,
            Some(index) => match index.and_then(&place) {
                Some(now) => Some(now),
                None => continue,
            },
        };
        if let (Some(name), false) = (tag.get("name"), said.is_empty()) {
            kinds.insert((name.to_lowercase(), sheet), said);
        }
    }
    if kinds.is_empty() {
        return;
    }
    for name in names {
        let Some((mut tag, inner)) = split_element(name) else {
            continue;
        };
        let sheet = tag.get("localSheetId").and_then(|i| i.parse().ok());
        let key = (tag.get("name").unwrap_or_default().to_lowercase(), sheet);
        if let Some(said) = kinds.get(&key) {
            for (key, value) in said {
                tag.set(key, value.clone());
            }
            let xml = tag.to_xml(inner);
            *name = xml;
        }
    }
}

/// What the writer cannot put on a `<definedName>`: whether it is hidden
/// and its comment.
pub(crate) struct NameDetails {
    pub name: String,
    /// The index of the sheet the name belongs to, or `None` for the book.
    pub sheet: Option<usize>,
    pub hidden: bool,
    pub comment: Option<String>,
}

/// The generated package with hidden flags and comments on its names.
pub(crate) fn with_name_details(
    generated: &[u8],
    details: &[NameDetails],
) -> Result<Vec<u8>, Error> {
    if details.is_empty() {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let Some(names) = workbook.child("definedNames") else {
        return Ok(generated.to_vec());
    };
    let detailed: String = children(&names.xml)
        .into_iter()
        .map(|c| {
            let Some((mut tag, inner)) = split_element(&c.xml) else {
                return c.xml;
            };
            let name = tag.get("name").unwrap_or_default();
            let sheet = tag
                .get("localSheetId")
                .and_then(|i| i.parse::<usize>().ok());
            let Some(d) = details
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(&name) && d.sheet == sheet)
            else {
                return c.xml;
            };
            if d.hidden {
                tag.set("hidden", "1");
            }
            if let Some(comment) = &d.comment {
                tag.set("comment", escape(comment));
            }
            tag.to_xml(inner)
        })
        .collect();
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    replace.insert(
        "definedNames",
        vec![format!("<definedNames>{detailed}</definedNames>")],
    );
    let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
    let xml = format!(
        "{}{}",
        workbook.prolog,
        workbook.root.to_xml(&body.concat())
    );
    let mut replaced = HashMap::new();
    replaced.insert(WORKBOOK.to_owned(), xml.into_bytes());
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// The attributes of `<calcPr>` that carry the calculation options.
const CALC_ATTRIBUTES: [&str; 6] = [
    "calcMode",
    "iterate",
    "iterateCount",
    "iterateDelta",
    "fullPrecision",
    "refMode",
];

/// Sets the calculation options on a `<calcPr>` tag, leaving out what
/// matches the defaults.
fn set_calc_attributes(tag: &mut Tag, book: &zcel_core::Book) {
    let settings = book.calc_settings();
    if book.precision_as_displayed() {
        tag.set("fullPrecision", "0");
    } else {
        tag.remove("fullPrecision");
    }
    if book.reference_style() == zcel_core::RefStyle::R1C1 {
        tag.set("refMode", "R1C1");
    } else {
        tag.remove("refMode");
    }
    let defaults = zcel_core::CalcSettings::default();
    match (settings.automatic, settings.tables_on_request) {
        (false, _) => tag.set("calcMode", "manual"),
        (true, true) => tag.set("calcMode", "autoNoTable"),
        (true, false) => tag.remove("calcMode"),
    }
    if settings.iterative {
        tag.set("iterate", "1");
    } else {
        tag.remove("iterate");
    }
    if settings.max_iterations != defaults.max_iterations || settings.iterative {
        tag.set("iterateCount", settings.max_iterations.to_string());
    } else {
        tag.remove("iterateCount");
    }
    if settings.max_change != defaults.max_change || settings.iterative {
        tag.set(
            "iterateDelta",
            zcel_core::format_general(settings.max_change),
        );
    } else {
        tag.remove("iterateDelta");
    }
}

/// The generated package with the book's calculation options on its
/// `<calcPr>`.
pub(crate) fn with_calc_settings(
    generated: &[u8],
    book: &zcel_core::Book,
) -> Result<Vec<u8>, Error> {
    if book.calc_settings() == zcel_core::CalcSettings::default()
        && !book.precision_as_displayed()
        && book.reference_style() == zcel_core::RefStyle::A1
    {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let calc_pr = match workbook.child("calcPr") {
        Some(c) => {
            let (mut tag, inner) = split_element(&c.xml).ok_or_else(|| malformed(WORKBOOK))?;
            set_calc_attributes(&mut tag, book);
            tag.to_xml(inner)
        }
        None => {
            let mut tag = Tag {
                name: "calcPr".to_owned(),
                attrs: Vec::new(),
            };
            set_calc_attributes(&mut tag, book);
            tag.to_xml("")
        }
    };
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    replace.insert("calcPr", vec![calc_pr]);
    let body = merge_children(&workbook.children, &replace, WORKBOOK_ORDER);
    let xml = format!(
        "{}{}",
        workbook.prolog,
        workbook.root.to_xml(&body.concat())
    );
    let mut replaced = HashMap::new();
    replaced.insert(WORKBOOK.to_owned(), xml.into_bytes());
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

// ---- Sheet views -------------------------------------------------------

/// The generated package with each first sheet view's active cell where
/// the book has it, and every area of a selection of several. The writer
/// puts the active cell at the selection's first cell and knows one
/// area; a selection made upwards or leftwards has the cell elsewhere.
pub(crate) fn with_views(
    generated: &[u8],
    views: &[Option<SheetView>],
    areas: &[&[CellRange]],
) -> Result<Vec<u8>, Error> {
    let moved =
        |v: &SheetView, areas: &[CellRange]| v.active != v.selection.start || areas.len() > 1;
    let several = |i: usize| areas.get(i).copied().unwrap_or_default();
    let changed = |(i, v): (usize, &Option<SheetView>)| v.is_some_and(|v| moved(&v, several(i)));
    if !views.iter().enumerate().any(changed) {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for (i, (sheet, view)) in sheet_entries(&workbook, &rels)
        .iter()
        .zip(views)
        .enumerate()
    {
        let areas = several(i);
        let Some(view) = view.filter(|v| moved(v, areas)) else {
            continue;
        };
        let doc = parse_part(&mut zip, &sheet.part)?;
        let Some(views_element) = doc.child("sheetViews") else {
            continue;
        };
        let mut sheet_views = children(&views_element.xml);
        let Some(first) = sheet_views.first_mut() else {
            continue;
        };
        let Some((tag, _)) = split_element(&first.xml) else {
            continue;
        };
        let (sqref, active) = (view.selection.to_string(), view.active.to_string());
        let corners = sqref_area(&view.selection);
        let kids: String = children(&first.xml)
            .into_iter()
            .map(|c| match split_element(&c.xml) {
                Some((mut t, _))
                    if local(&c.name) == "selection"
                        && t.get("sqref").is_some_and(|s| s == sqref || s == corners) =>
                {
                    t.set("activeCell", active.clone());
                    // As Excel writes several areas: all of them, and
                    // which one the active cell is in.
                    if areas.len() > 1 {
                        let at = areas.iter().position(|a| *a == view.selection);
                        if let Some(at) = at.filter(|at| *at > 0) {
                            t.set("activeCellId", at.to_string());
                        }
                        let all: Vec<String> = areas.iter().map(sqref_area).collect();
                        t.set("sqref", all.join(" "));
                    }
                    t.to_xml("")
                }
                _ => c.xml,
            })
            .collect();
        first.xml = tag.to_xml(&kids);
        let all: String = sheet_views.into_iter().map(|v| v.xml).collect();
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "sheetViews",
            vec![format!("<sheetViews>{all}</sheetViews>")],
        );
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(sheet.part.clone(), xml.into_bytes());
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// An area as `sqref` lists it: one cell by itself, else its corners.
fn sqref_area(area: &CellRange) -> String {
    if area.is_single() {
        area.start.to_string()
    } else {
        format!("{}:{}", area.start, area.end)
    }
}

// ---- Hyperlinks --------------------------------------------------------

const HYPERLINK_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
const PACKAGE_RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";

/// The hyperlinks of every worksheet in the package, by sheet name: the
/// cells each covers and where it goes. `None` if the package cannot be
/// read.
pub(crate) fn read_hyperlinks(
    archive: &Archive,
) -> Option<HashMap<String, Vec<(CellRange, Hyperlink)>>> {
    let workbook = Doc::parse(&archive.read_entry(WORKBOOK)?)?;
    let rels = Rels::parse(&archive.read_entry(WORKBOOK_RELS)?)?;
    let mut out = HashMap::new();
    for sheet in sheet_entries(&workbook, &rels) {
        let Some(xml) = archive.read_entry(&sheet.part) else {
            continue;
        };
        let Some(doc) = Doc::parse(&xml) else {
            continue;
        };
        let sheet_rels = archive
            .read_entry(&rels_part(&sheet.part))
            .and_then(|xml| Rels::parse(&xml))
            .map(|rels| rels.by_ids())
            .unwrap_or_default();
        let links: Vec<(CellRange, Hyperlink)> = doc
            .children_named("hyperlinks")
            .flat_map(|h| children(&h.xml))
            .filter_map(|link| {
                let tag = Tag::parse(&link.xml)?;
                let range = parse_range(&tag.get("ref")?)?;
                let location = tag.get("location").filter(|l| !l.is_empty());
                let rid = tag
                    .attrs
                    .iter()
                    .find(|(k, _)| k == "r:id" || k.ends_with(":id"))
                    .map(|(_, v)| unescape(v));
                let target = match rid {
                    Some(rid) => {
                        let rel = sheet_rels.get(&rid)?;
                        match location {
                            Some(location) => LinkTarget::Url(format!("{}#{location}", rel.target)),
                            None => LinkTarget::Url(rel.target.clone()),
                        }
                    }
                    None => LinkTarget::Location(location?),
                };
                Some((
                    range,
                    Hyperlink {
                        target,
                        tooltip: tag.get("tooltip").filter(|t| !t.is_empty()),
                    },
                ))
            })
            .collect();
        if !links.is_empty() {
            out.insert(sheet.name, links);
        }
    }
    Some(out)
}

/// A range of a `ref` attribute: `B2`, `B2:D9`, or whole columns or rows.
fn parse_range(text: &str) -> Option<CellRange> {
    crate::validation::parse_range(text)
}

/// The generated package with each sheet's hyperlinks written in:
/// `links[i]` belongs to the i-th sheet of the workbook. Addresses outside
/// the workbook go in the sheet's relationships, places in it in the
/// element itself, as Excel writes them.
pub(crate) fn with_hyperlinks(
    generated: &[u8],
    links: &[&[(CellRange, Hyperlink)]],
) -> Result<Vec<u8>, Error> {
    if links.iter().all(|l| l.is_empty()) {
        return Ok(generated.to_vec());
    }
    let mut zip = ZipArchive::new(Cursor::new(generated)).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let names = entry_names(&mut zip)?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    for (sheet, links) in sheet_entries(&workbook, &rels).iter().zip(links) {
        if links.is_empty() {
            continue;
        }
        let doc = parse_part(&mut zip, &sheet.part)?;
        let rels_name = rels_part(&sheet.part);
        let mut sheet_rels = match text(&mut zip, &rels_name) {
            Some(xml) => Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?,
            None => Rels::empty(),
        };
        let mut elements = String::new();
        for (range, link) in links.iter() {
            let tooltip = link
                .tooltip
                .as_deref()
                .map(|t| format!(r#" tooltip="{}""#, escape(t)))
                .unwrap_or_default();
            let element = match &link.target {
                LinkTarget::Url(url) => {
                    let id = sheet_rels.fresh_id();
                    sheet_rels.add_external(&id, HYPERLINK_REL, url);
                    format!(r#"<hyperlink ref="{range}" r:id="{id}"{tooltip}/>"#)
                }
                LinkTarget::Location(location) => format!(
                    r#"<hyperlink ref="{range}" location="{}"{tooltip}/>"#,
                    escape(location)
                ),
            };
            elements.push_str(&element);
        }
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "hyperlinks",
            vec![format!("<hyperlinks>{elements}</hyperlinks>")],
        );
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(sheet.part.clone(), xml.into_bytes());
        if !sheet_rels.doc.children.is_empty() {
            let xml = sheet_rels.to_xml().into_bytes();
            if names.contains(&rels_name) {
                replaced.insert(rels_name, xml);
            } else {
                added.push((rels_name, xml));
            }
        }
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), added)
}

/// The generated sheet with its relationship ids renumbered after the
/// original's, and the relationships part for the merged sheet: the
/// original's, minus those of elements zcel owns (hyperlinks) other than
/// the ids in `kept`, plus the generated ones. `None` when nothing is left
/// to relate.
fn merge_sheet_rels(
    original: Option<&str>,
    generated: Option<&Rels>,
    sheet_xml: &str,
    owned_types: &[&str],
    kept: &[String],
) -> Result<(String, Option<String>, Vec<String>), Error> {
    let mut rels = match original {
        Some(xml) => Rels::parse(xml).ok_or_else(|| malformed("a worksheet's relationships"))?,
        None => Rels::empty(),
    };
    let owned = |r: &Rel| owned_types.iter().any(|t| r.kind.ends_with(t)) && !kept.contains(&r.id);
    let dropped: Vec<String> = rels
        .all()
        .into_iter()
        .filter(|r| owned(r))
        .map(|r| r.part("xl/worksheets"))
        .collect();
    rels.remove(owned);
    let mut sheet_xml = sheet_xml.to_owned();
    if let Some(generated) = generated {
        let mut renamed: Vec<(String, String)> = Vec::new();
        for child in &generated.doc.children {
            let Some((mut tag, inner)) = split_element(&child.xml) else {
                continue;
            };
            let Some(old) = tag.get("Id") else {
                continue;
            };
            let id = rels.fresh_id();
            tag.set("Id", escape(&id));
            rels.children_mut().push(Child {
                name: child.name.clone(),
                xml: tag.to_xml(inner),
            });
            renamed.push((old, id));
        }
        // Ids are renamed through a stage no id matches, so a swap of two
        // ids cannot catch the same attribute twice.
        for (i, (old, _)) in renamed.iter().enumerate() {
            sheet_xml = sheet_xml.replace(
                &format!(r#"r:id="{}""#, escape(old)),
                &format!(r#"r:id="\0{i}""#),
            );
        }
        for (i, (_, new)) in renamed.iter().enumerate() {
            sheet_xml = sheet_xml.replace(
                &format!(r#"r:id="\0{i}""#),
                &format!(r#"r:id="{}""#, escape(new)),
            );
        }
    }
    let rels_xml = (!rels.doc.children.is_empty()).then(|| rels.to_xml());
    Ok((sheet_xml, rels_xml, dropped))
}

/// The archive with `replaced` entries rewritten, `removed` left out and
/// `added` appended, every other entry copied as it is.
pub(crate) fn rewrite_zip(
    zip: &mut Zip<'_>,
    mut replaced: HashMap<String, Vec<u8>>,
    removed: &HashSet<String>,
    added: Vec<(String, Vec<u8>)>,
) -> Result<Vec<u8>, Error> {
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(zip_error)?;
        let name = entry.name().map_err(zip_error)?.into_owned();
        if removed.contains(&name) {
            continue;
        }
        if let Some(bytes) = replaced.remove(&name) {
            drop(entry);
            out.start_file(name, options).map_err(zip_error)?;
            out.write_all(&bytes)?;
            continue;
        }
        out.raw_copy_file(entry).map_err(zip_error)?;
    }
    for (name, bytes) in replaced.into_iter().chain(added) {
        out.start_file(name, options).map_err(zip_error)?;
        out.write_all(&bytes)?;
    }
    Ok(out.finish().map_err(zip_error)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notes_text_is_read_however_deep_it_is() {
        let runs = "<text><r><rPr><b/></rPr><t>a &amp; </t></r><r><t/></r><r><t xml:space=\"preserve\"> b</t></r></text>";
        assert_eq!(runs_text(runs), "a &  b");
        let depth = 300_000;
        let (open, close) = ("<r>".repeat(depth), "</r>".repeat(depth));
        assert_eq!(
            runs_text(&format!("<text>{open}<t>x</t>{close}</text>")),
            "x"
        );
    }

    /// The custom style "Tally" of `excel-oracle/cell-formats.xlsx` came
    /// back in another format: its id was the original file's, and the
    /// generated stylesheet had given that id to a cell's format.
    #[test]
    fn a_named_style_keeps_its_number_format_when_ids_are_numbered_anew() {
        let merged = |orig: &str, built: &str| -> HashMap<&'static str, String> {
            let (orig, built) = (Doc::parse(orig).unwrap(), Doc::parse(built).unwrap());
            merge_named_styles(&orig, &built)
                .into_iter()
                .map(|(name, xml)| (name, xml.concat()))
                .collect()
        };
        let styles = r#"<cellStyles count="3"><cellStyle name="Normal" xfId="0" builtinId="0"/><cellStyle name="Tally" xfId="1"/><cellStyle name="Weight" xfId="2"/></cellStyles>"#;
        let original = format!(
            r#"<styleSheet><numFmts count="2"><numFmt numFmtId="164" formatCode="0.000"/><numFmt numFmtId="165" formatCode="0&quot; kg&quot;"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellStyleXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0"/><xf numFmtId="165" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>{styles}</styleSheet>"#
        );
        // The save numbered a cell's format 164 and has 0.000 as 165.
        let built = r#"<styleSheet><numFmts count="2"><numFmt numFmtId="164" formatCode="0.0000"/><numFmt numFmtId="165" formatCode="0.000"/></numFmts><fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs></styleSheet>"#;
        let out = merged(&original, built);
        assert_eq!(
            out["numFmts"],
            r#"<numFmts count="3"><numFmt numFmtId="164" formatCode="0.0000"/><numFmt numFmtId="165" formatCode="0.000"/><numFmt numFmtId="166" formatCode="0&quot; kg&quot;"/></numFmts>"#
        );
        // Tally reads 0.000 where the save has it, and both styles in
        // the format with the unit read the one copy added for them.
        assert_eq!(
            out["cellStyleXfs"],
            r#"<cellStyleXfs count="4"><xf numFmtId="0" fontId="1" fillId="1" borderId="1"/><xf numFmtId="165" fontId="1" fillId="1" borderId="1"/><xf numFmtId="166" fontId="1" fillId="1" borderId="1"/><xf numFmtId="166" fontId="1" fillId="1" borderId="1"/></cellStyleXfs>"#
        );
        // A save with no custom format of its own gets the styles' list.
        let none = built.replace(
            r#"<numFmts count="2"><numFmt numFmtId="164" formatCode="0.0000"/><numFmt numFmtId="165" formatCode="0.000"/></numFmts>"#,
            "",
        );
        let out = merged(&original, &none);
        assert_eq!(
            out["numFmts"],
            r#"<numFmts count="2"><numFmt numFmtId="164" formatCode="0.000"/><numFmt numFmtId="165" formatCode="0&quot; kg&quot;"/></numFmts>"#
        );
        assert!(out["cellStyleXfs"].contains(r#"<xf numFmtId="164" fontId="1""#));
    }

    const SHEET: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="xr xr2" xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision"><sheetPr codeName="Budget" filterMode="1"><tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/></sheetPr><dimension ref="A1:B2"/><sheetViews><sheetView tabSelected="1" zoomScale="80" zoomScaleNormal="80" workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="B5" sqref="B5"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="1"><c r="A1"><v>1</v></c></row></sheetData><sheetProtection sheet="1"/><autoFilter ref="A1:B2"><filterColumn colId="0"><customFilters><customFilter operator="greaterThan" val="0"/></customFilters></filterColumn></autoFilter><conditionalFormatting sqref="A1"><cfRule type="cellIs" dxfId="3" priority="1" operator="greaterThan"><formula>0</formula></cfRule></conditionalFormatting><conditionalFormatting sqref="B1"><cfRule type="cellIs" dxfId="0" priority="2" operator="lessThan"><formula>0</formula></cfRule></conditionalFormatting><hyperlinks><hyperlink ref="A1" r:id="rId1"/></hyperlinks><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><pageSetup orientation="landscape" r:id="rId2"/><drawing r:id="rId3"/><legacyDrawing r:id="rId4"/><tableParts count="1"><tablePart r:id="rId5"/></tableParts><extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings/></ext><ext uri="{A8765BA9-456A-4dab-B4F3-ACF838C121DE}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:slicerList/></ext></extLst></worksheet>"#;

    const GENERATED: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac" mc:Ignorable="x14ac"><dimension ref="A1:C3"/><sheetViews><sheetView showGridLines="0" tabSelected="1" workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft"/></sheetView></sheetViews><sheetFormatPr defaultRowHeight="15" x14ac:dyDescent="0.25"/><cols><col min="1" max="1" width="20" customWidth="1"/></cols><sheetData><row r="1"><c r="A1"><v>2</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="B2:C3"/></mergeCells><conditionalFormatting sqref="A1"><cfRule type="cellIs" dxfId="0" priority="1" operator="greaterThan"><formula>1</formula></cfRule></conditionalFormatting><dataValidations count="1"><dataValidation type="whole" sqref="A2"><formula1>1</formula1></dataValidation></dataValidations><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/><extLst><ext uri="{CCE6A557-97BC-4b89-ADB6-D9C93CAAB3DF}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:dataValidations/></ext></extLst></worksheet>"#;

    #[test]
    fn a_document_splits_into_root_and_children_as_written() {
        let doc = Doc::parse(SHEET).unwrap();
        assert!(doc.prolog.starts_with("<?xml"));
        assert_eq!(doc.root.name, "worksheet");
        assert_eq!(doc.root.get("mc:Ignorable").as_deref(), Some("xr xr2"));
        let names: Vec<&str> = doc.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "sheetPr",
                "dimension",
                "sheetViews",
                "sheetFormatPr",
                "sheetData",
                "sheetProtection",
                "autoFilter",
                "conditionalFormatting",
                "conditionalFormatting",
                "hyperlinks",
                "pageMargins",
                "pageSetup",
                "drawing",
                "legacyDrawing",
                "tableParts",
                "extLst"
            ]
        );
        assert_eq!(
            doc.child("drawing").unwrap().xml,
            r#"<drawing r:id="rId3"/>"#
        );
        assert_eq!(doc.to_xml(), SHEET, "nothing changes in a round trip");

        let (tag, inner) = split_element(doc.child("sheetPr").unwrap().xml.as_str()).unwrap();
        assert_eq!(tag.get("codeName").as_deref(), Some("Budget"));
        assert_eq!(
            inner,
            r#"<tabColor rgb="FFFF0000"/><pageSetUpPr fitToPage="1"/>"#
        );
        let escaped = Tag::parse(r#"<sheet name="R&amp;D" sheetId="1"/>"#).unwrap();
        assert_eq!(escaped.get("name").as_deref(), Some("R&D"));
        assert_eq!(escaped.get_raw("name").as_deref(), Some("R&amp;D"));
    }

    #[test]
    fn a_merged_sheet_takes_cells_from_the_book_and_the_rest_from_the_file() {
        let orig = Doc::parse(SHEET).unwrap();
        let renumber = |xml: &str| for_each_dxf_id(xml, |n| (n == 3).then_some(0));
        let merged = merge_sheet(&orig, GENERATED, &[], &renumber).unwrap();
        let doc = Doc::parse(&merged).unwrap();
        let names: Vec<&str> = doc.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "sheetPr",
                "dimension",
                "sheetViews",
                "sheetFormatPr",
                "cols",
                "sheetData",
                "mergeCells",
                "conditionalFormatting",
                "dataValidations",
                "pageMargins",
                "pageSetup",
                "drawing",
                "legacyDrawing",
                "tableParts",
                "extLst"
            ]
        );
        // Hyperlinks are the book's: with none in the generated sheet, the
        // file's go.
        assert!(doc.child("hyperlinks").is_none());
        // The file's namespaces plus the generated one it lacked.
        assert!(doc.root.has("xmlns:xr") && doc.root.has("xmlns:x14ac"));
        assert_eq!(
            doc.root.get("mc:Ignorable").as_deref(),
            Some("xr xr2 x14ac")
        );
        // Sheet properties keep the code name and tab colour; the filter
        // mode goes with the filter, fitting to pages with the book's
        // page setup.
        assert_eq!(
            doc.child("sheetPr").unwrap().xml,
            r#"<sheetPr codeName="Budget"><tabColor rgb="FFFF0000"/></sheetPr>"#
        );
        // The view takes the generated gridlines and pane, and its zoom
        // is the book's: the generated view has none, so the file's goes.
        let views = doc.child("sheetViews").unwrap().xml.clone();
        assert!(!views.contains("zoomScale"), "{views}");
        assert!(views.contains(r#"showGridLines="0""#), "{views}");
        assert!(
            views.contains(r#"<selection pane="bottomLeft"/>"#),
            "{views}"
        );
        // Cells, columns, merges and validations are the generated ones.
        assert!(doc.child("sheetData").unwrap().xml.contains("<v>2</v>"));
        assert!(doc.child("cols").is_some() && doc.child("autoFilter").is_none());
        // The generated conditional format's dxf is used as given; the
        // file's own went with its rules.
        assert_eq!(doc.children_named("conditionalFormatting").count(), 1);
        assert!(
            doc.child("conditionalFormatting")
                .unwrap()
                .xml
                .contains(r#"dxfId="0""#)
        );
        // Extensions: the slicers stay, the old conditional formats go,
        // the generated validations come.
        let ext = doc.child("extLst").unwrap().xml.clone();
        assert!(ext.contains("slicerList"), "{ext}");
        assert!(ext.contains("x14:dataValidations"), "{ext}");
        assert!(!ext.contains("x14:conditionalFormattings"), "{ext}");
        // The page setup is the book's, but its printer settings stay.
        for kept in [
            r#"<pageSetup r:id="rId2"/>"#,
            r#"<drawing r:id="rId3"/>"#,
            r#"<legacyDrawing r:id="rId4"/>"#,
            r#"<tableParts count="1"><tablePart r:id="rId5"/></tableParts>"#,
        ] {
            assert!(merged.contains(kept), "{kept}");
        }
        // Protection is the book's: the generated sheet has none.
        assert!(!merged.contains("sheetProtection"));
    }

    #[test]
    fn unfreezing_drops_selections_that_named_panes() {
        let orig = Doc::parse(SHEET).unwrap();
        let built = GENERATED.replace(
            r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft"/>"#,
            "",
        );
        let merged = merge_sheet(&orig, &built, &[], &|xml: &str| xml.to_owned()).unwrap();
        let doc = Doc::parse(&merged).unwrap();
        assert_eq!(
            doc.child("sheetViews").unwrap().xml,
            r#"<sheetViews><sheetView tabSelected="1" workbookViewId="0" showGridLines="0"/></sheetViews>"#
        );
    }

    #[test]
    fn missing_elements_are_inserted_in_schema_order() {
        let original = children(
            r#"<w><fileVersion/><workbookPr/><xr:revisionPtr/><bookViews/><sheets/><calcPr/><extLst/></w>"#,
        );
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert("definedNames", vec!["<definedNames/>".to_owned()]);
        replace.insert("sheets", vec!["<sheets>new</sheets>".to_owned()]);
        replace.insert("bookViews", Vec::new());
        let merged = merge_children(&original, &replace, WORKBOOK_ORDER);
        assert_eq!(
            merged.concat(),
            "<fileVersion/><workbookPr/><xr:revisionPtr/><sheets>new</sheets><definedNames/><calcPr/><extLst/>"
        );
    }

    #[test]
    fn dxf_ids_are_found_in_every_attribute_that_holds_one() {
        let xml = r#"<table dataDxfId="2" headerRowDxfId="7"><tableColumn dxfId="0"/><cfRule dxfId="2"/><xf xfId="0"/></table>"#;
        let mut seen = Vec::new();
        for_each_dxf_id(xml, |n| {
            seen.push(n);
            None
        });
        assert_eq!(seen, [2, 7, 0, 2]);
        let shifted = for_each_dxf_id(xml, |n| Some(n + 10));
        assert_eq!(
            shifted,
            r#"<table dataDxfId="12" headerRowDxfId="17"><tableColumn dxfId="10"/><cfRule dxfId="12"/><xf xfId="0"/></table>"#
        );
    }

    #[test]
    fn relationship_targets_resolve_against_their_part() {
        assert_eq!(
            resolve("xl", "worksheets/sheet1.xml"),
            "xl/worksheets/sheet1.xml"
        );
        assert_eq!(
            resolve("xl/worksheets", "../drawings/drawing1.xml"),
            "xl/drawings/drawing1.xml"
        );
        assert_eq!(resolve("xl", "/xl/styles.xml"), "xl/styles.xml");
        assert_eq!(
            rels_part("xl/worksheets/sheet3.xml"),
            "xl/worksheets/_rels/sheet3.xml.rels"
        );
    }

    #[test]
    fn relationships_and_content_types_edit_in_place() {
        let mut rels = Rels::parse(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId3" Type="http://x/styles" Target="styles.xml"/><Relationship Id="rId1" Type="http://x/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
        )
        .unwrap();
        assert_eq!(rels.fresh_id(), "rId4");
        // Asked for before and after each change.
        assert!(rels.by_id("rId4").is_none());
        rels.add("rId4", WORKSHEET_REL, "worksheets/sheet2.xml");
        assert!(rels.by_id("rId4").is_some() && rels.by_id("rId3").is_some());
        rels.remove(|r| r.kind.ends_with("/styles"));
        assert!(rels.by_id("rId3").is_none());
        rels.add_external("rId5", "http://x/hyperlink", "http://x/");
        assert!(rels.by_id("rId5").unwrap().external);
        rels.remove(|r| r.id == "rId5");
        rels.children_mut()[0].xml =
            r#"<Relationship Id="rId9" Type="t" Target="t.xml"/>"#.to_owned();
        assert!(rels.by_id("rId9").is_some() && rels.by_id("rId1").is_none());
        rels.children_mut()[0].xml =
            r#"<Relationship Id="rId1" Type="http://x/worksheet" Target="worksheets/sheet1.xml"/>"#
                .to_owned();
        let ids: Vec<String> = rels.all().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, ["rId1", "rId4"]);
        assert_eq!(
            rels.by_id("rId1").unwrap().part("xl"),
            "xl/worksheets/sheet1.xml"
        );

        let mut types = Types::parse(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/></Types>"#,
        )
        .unwrap();
        types.remove_part(CALC_CHAIN);
        types.set_type(WORKBOOK, XLSM_MAIN);
        types.add_override("xl/worksheets/sheet2.xml", WORKSHEET_TYPE);
        assert_eq!(types.type_of(WORKBOOK).as_deref(), Some(XLSM_MAIN));
        assert_eq!(
            types.type_of(CALC_CHAIN).as_deref(),
            Some("application/xml")
        );
        assert_eq!(
            types.type_of("xl/worksheets/sheet2.xml").as_deref(),
            Some(WORKSHEET_TYPE)
        );
        assert!(!types.to_xml().contains("calcChain"));
    }

    /// A relationship asked for by each of thousands of elements is found
    /// without reading the thousands of others each time.
    #[test]
    fn a_relationship_is_found_among_very_many() {
        let many: String = (0..8000)
            .map(|i| format!(r#"<Relationship Id="a{i}" Type="t" Target="p{i}.xml"/>"#))
            .collect();
        let rels = Rels::parse(&format!(
            r#"<Relationships xmlns="{PACKAGE_RELS_NS}">{many}<Relationship Id="x&amp;y" Type="t" Target="q.xml"/></Relationships>"#
        ))
        .unwrap();
        let started = std::time::Instant::now();
        for i in 0..8000 {
            assert!(rels.by_id(&format!("none{i}")).is_none());
        }
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        assert_eq!(rels.by_id("a7999").unwrap().target, "p7999.xml");
        assert_eq!(rels.by_id("a7").unwrap().target, "p7.xml");
        assert_eq!(rels.by_id("x&y").unwrap().target, "q.xml");
    }
}
