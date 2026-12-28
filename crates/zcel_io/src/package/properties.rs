//! The document properties: `docProps/core.xml` (title, author, dates),
//! `docProps/app.xml` (company, the list of sheets and names) and, for a
//! workbook marked as final, `docProps/custom.xml`. A save edits the
//! parts the package has, touching only what changed, so that properties
//! zcel does not know stay; it puts the date and the person of the save
//! and the sheets and names there are now, as Excel does.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zcel_core::{Book, DocProperties};
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Doc, Rels, Tag, Types, WORKBOOK, WORKBOOK_RELS, children, entry_names, escape,
    inner_text, local, malformed, merge_children, privacy, required, rewrite_zip, sheet_entries,
    split_element, text, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::encryption::{self, Password};

const PACKAGE_RELS: &str = "_rels/.rels";
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// One of the three parts: where it goes when the package has none, the
/// relationship that names it, its content type and an empty one.
struct Part {
    name: &'static str,
    relationship: &'static str,
    content_type: &'static str,
    root: &'static str,
}

const CORE: Part = Part {
    name: "docProps/core.xml",
    relationship: "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
    content_type: "application/vnd.openxmlformats-package.core-properties+xml",
    root: r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"/>"#,
};
const APP: Part = Part {
    name: "docProps/app.xml",
    relationship: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
    content_type: "application/vnd.openxmlformats-officedocument.extended-properties+xml",
    root: r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"/>"#,
};
const CUSTOM: Part = Part {
    name: "docProps/custom.xml",
    relationship: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
    content_type: "application/vnd.openxmlformats-officedocument.custom-properties+xml",
    root: r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"/>"#,
};

/// The folder of a package's custom XML data.
const CUSTOM_XML: &str = "customXml/";

/// The property Excel marks a final workbook with.
const FINAL: &str = "_MarkAsFinal";

/// The order Excel writes the elements in.
const CORE_ORDER: &[&str] = &[
    "title",
    "subject",
    "creator",
    "keywords",
    "description",
    "lastModifiedBy",
    "revision",
    "lastPrinted",
    "created",
    "modified",
    "category",
    "contentStatus",
];
const APP_ORDER: &[&str] = &[
    "Template",
    "Application",
    "DocSecurity",
    "ScaleCrop",
    "HeadingPairs",
    "TitlesOfParts",
    "Manager",
    "Company",
    "LinksUpToDate",
    "SharedDoc",
    "HyperlinkBase",
    "HyperlinksChanged",
    "AppVersion",
];

/// The properties the three parts hold; one that is missing or cannot be
/// read holds none.
fn read_parts(core: Option<&Doc>, app: Option<&Doc>, custom: Option<&Doc>) -> DocProperties {
    let of = |doc: Option<&Doc>, name: &str| {
        doc.and_then(|d| d.child(name))
            .map_or_else(String::new, |c| inner_text(&c.xml))
    };
    DocProperties {
        title: of(core, "title"),
        subject: of(core, "subject"),
        author: of(core, "creator"),
        tags: of(core, "keywords"),
        comments: of(core, "description"),
        category: of(core, "category"),
        status: of(core, "contentStatus"),
        manager: of(app, "Manager"),
        company: of(app, "Company"),
        hyperlink_base: of(app, "HyperlinkBase"),
        last_modified_by: of(core, "lastModifiedBy"),
        created: of(core, "created"),
        modified: of(core, "modified"),
        printed: of(core, "lastPrinted"),
        is_final: custom
            .and_then(|d| d.children.iter().find(|c| is_final_mark(&c.xml)))
            .is_some_and(|c| {
                children(&c.xml)
                    .first()
                    .is_some_and(|v| matches!(inner_text(&v.xml).trim(), "true" | "1"))
            }),
        custom: custom.map_or(0, |d| {
            let own = d.children.iter().filter(|c| local(&c.name) == "property");
            own.filter(|c| !is_final_mark(&c.xml)).count()
        }),
        remove_personal: false,
        drop_custom_xml: false,
    }
}

fn is_final_mark(property: &str) -> bool {
    Tag::parse(property).and_then(|t| t.get("name")).as_deref() == Some(FINAL)
}

/// Whether the workbook part says to keep no personal information.
fn is_private(workbook: &Doc) -> bool {
    workbook
        .child("workbookPr")
        .and_then(|pr| Tag::parse(&pr.xml)?.get("filterPrivacy"))
        .is_some_and(|v| v == "1" || v == "true")
}

/// `workbook` saying whether to keep personal information. Told not to,
/// it loses the folder it was last saved in, which often names a person.
fn set_private(workbook: &mut Doc, private: bool) {
    let mut tag = workbook
        .child("workbookPr")
        .and_then(|pr| split_element(&pr.xml).map(|(tag, inner)| (tag, inner.to_owned())))
        .or_else(|| Tag::parse("<workbookPr/>").map(|tag| (tag, String::new())));
    if let Some((tag, inner)) = &mut tag {
        if private {
            tag.set("filterPrivacy", "1");
        } else {
            tag.remove("filterPrivacy");
        }
        let xml = vec![tag.to_xml(inner)];
        let replace = BTreeMap::from([("workbookPr", xml)]);
        rewrite(workbook, &replace, super::WORKBOOK_ORDER);
    }
    if private {
        workbook
            .children
            .retain(|c| !(local(&c.name) == "AlternateContent" && c.xml.contains("absPath")));
    }
}

/// How many parts of each kind a book does not hold the package at
/// `path` has, by their names. An encrypted one takes its `password`.
pub fn package_parts(
    path: &std::path::Path,
    password: Option<&Password>,
) -> zcel_core::PackageParts {
    if let Some(bytes) = encryption::compound_file(path) {
        return package_parts_in(&bytes, password);
    }
    std::fs::File::open(path)
        .ok()
        .and_then(|f| ZipArchive::new(std::io::BufReader::new(f)).ok())
        .map(|zip| count_parts(zip.file_names().flatten()))
        .unwrap_or_default()
}

/// [`package_parts`] of the package in `bytes`.
pub fn package_parts_in(bytes: &[u8], password: Option<&Password>) -> zcel_core::PackageParts {
    ZipArchive::new(Cursor::new(encryption::package_of(bytes, password)))
        .map(|zip| count_parts(zip.file_names().flatten()))
        .unwrap_or_default()
}

fn count_parts<S: AsRef<str>>(names: impl Iterator<Item = S>) -> zcel_core::PackageParts {
    let mut parts = zcel_core::PackageParts::default();
    for name in names {
        let name = name.as_ref();
        if name.contains("/_rels/") {
            continue;
        }
        let count = if name.starts_with("customXml/item") && !name.contains("itemProps") {
            &mut parts.custom_xml
        } else if name.starts_with("xl/embeddings/") {
            &mut parts.embedded
        } else if name == super::VBA_PROJECT
            || name.starts_with("xl/activeX/")
            || name.starts_with("xl/ctrlProps/")
        {
            &mut parts.macros
        } else if name.starts_with("xl/model/") {
            &mut parts.data_models
        } else if name.starts_with("xl/webextensions/webextension") {
            &mut parts.content_add_ins
        } else if name.starts_with("xl/webextensions/taskpanes") {
            &mut parts.task_panes
        } else if name.starts_with("xl/customProperty") {
            &mut parts.sheet_properties
        } else if name.starts_with("xl/ink/") {
            &mut parts.ink
        } else {
            continue;
        };
        *count += 1;
    }
    // A pane's add-in is one of the web extensions too.
    parts.content_add_ins = parts.content_add_ins.saturating_sub(parts.task_panes);
    parts
}

/// The document properties of a package being loaded.
pub(crate) fn read(archive: &Archive) -> DocProperties {
    let rels = archive
        .read_entry(PACKAGE_RELS)
        .and_then(|xml| Rels::parse(&xml));
    let doc = |part: &Part| {
        let name = part_name(rels.as_ref(), part)?;
        Doc::parse(&archive.read_entry(&name)?)
    };
    let mut properties = read_parts(
        doc(&CORE).as_ref(),
        doc(&APP).as_ref(),
        doc(&CUSTOM).as_ref(),
    );
    properties.remove_personal = archive
        .read_entry(WORKBOOK)
        .and_then(|xml| Doc::parse(&xml))
        .is_some_and(|workbook| is_private(&workbook));
    properties
}

/// Where the package keeps `part`, if it has it.
fn part_name(rels: Option<&Rels>, part: &Part) -> Option<String> {
    rels?
        .all()
        .into_iter()
        .find(|r| r.kind == part.relationship)
        .map(|r| r.part(""))
}

/// The namespace declarations of an empty part that `root` lacks.
fn declare(root: &mut Tag, part: &Part) {
    if let Some(from) = Tag::parse(part.root) {
        for (k, v) in from.attrs {
            // The elements are written with their usual prefixes.
            if k.starts_with("xmlns:") && !root.has(&k) {
                root.attrs.push((k, v));
            }
        }
    }
}

/// `doc` with the elements of `changes` (their local names, the tags to
/// write them with when they are new, and their texts) changed.
fn with_texts(
    doc: &mut Doc,
    part: &Part,
    order: &[&str],
    changes: Vec<(&'static str, &str, String)>,
) {
    if changes.is_empty() {
        return;
    }
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (name, open, value) in changes {
        let xml = if value.is_empty() {
            Vec::new()
        } else {
            let tag = doc
                .child(name)
                .and_then(|c| Tag::parse(&c.xml))
                .or_else(|| Tag::parse(&format!("<{open}/>")));
            tag.map(|t| t.to_xml(&escape(&value))).into_iter().collect()
        };
        replace.insert(name, xml);
    }
    declare(&mut doc.root, part);
    rewrite(doc, &replace, order);
}

fn rewrite(doc: &mut Doc, replace: &BTreeMap<&str, Vec<String>>, order: &[&str]) {
    let body = merge_children(&doc.children, replace, order).concat();
    doc.children = children(&format!("<x>{body}</x>"));
}

/// Whether the text of a defined name is a reference and nothing else:
/// areas of one sheet each, joined by commas, or part of a table. Excel lists those names in
/// `app.xml`, and not formulas, constants, references over several sheets
/// or into other workbooks, nor ones whose cells are gone.
fn is_range(formula: &str) -> bool {
    let mut quoted = false;
    let mut parts = vec![String::new()];
    for c in formula.chars() {
        if c == '\'' {
            quoted = !quoted;
        }
        if c == ',' && !quoted {
            parts.push(String::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(c);
        }
    }
    if is_table_reference(formula) {
        return true;
    }
    parts.iter().all(|part| {
        let Some((sheet, cells)) = part.rsplit_once('!') else {
            return false;
        };
        // A sheet's name has neither a colon nor a bracket.
        let plain = sheet.starts_with('\'') && sheet.ends_with('\'') && sheet.len() > 2
            || !sheet.is_empty() && !sheet.contains(['(', '\'', ' ', '"', '{', '#', '+', '*']);
        if !plain || sheet.contains([':', '[']) {
            return false;
        }
        let corners: Vec<String> = cells.split(':').map(|c| c.replace('$', "")).collect();
        let corner = |c: &String| {
            let digits = c.trim_start_matches(|c: char| c.is_ascii_uppercase());
            let letters = c.len() - digits.len();
            let number = digits.chars().all(|c| c.is_ascii_digit());
            // A cell, or one end of whole columns or rows.
            number
                && letters <= 3
                && !c.is_empty()
                && (corners.len() == 2 || (letters > 0 && !digits.is_empty()))
        };
        corners.len() <= 2 && corners.iter().all(corner)
    })
}

/// Whether `part` is a reference into a table, `Sales[Amount]`.
fn is_table_reference(part: &str) -> bool {
    let Some((table, item)) = part.split_once('[') else {
        return false;
    };
    let mut depth = 1;
    let closes = item.char_indices().find(|(_, c)| {
        depth += match c {
            '[' => 1,
            ']' => -1,
            _ => 0,
        };
        depth == 0
    });
    let named = table
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\'));
    named && !table.is_empty() && closes.is_some_and(|(at, _)| at + 1 == item.len())
}

/// A sheet's name before the `!` of a name of its own, in quotes when it
/// is more than letters, digits, dots and underscores.
fn quoted(sheet: &str) -> String {
    let plain = sheet
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '.'))
        && !sheet.starts_with(|c: char| c.is_ascii_digit());
    if plain {
        sheet.to_owned()
    } else {
        format!("'{}'", sheet.replace('\'', "''"))
    }
}

/// The lists `app.xml` has of the package's sheets and names, as Excel
/// writes them: worksheets, chart sheets, then the names of ranges, each
/// list with how many it has. Very hidden sheets and hidden names are
/// left out.
fn contents(workbook: &Doc, rels: &Rels) -> Vec<(&'static str, Vec<String>)> {
    let sheets = sheet_entries(workbook, rels);
    let shown = |kind: &str| -> Vec<String> {
        sheets
            .iter()
            .filter(|s| s.kind.ends_with(kind))
            .filter(|s| s.tag.get("state").as_deref() != Some("veryHidden"))
            .filter_map(|s| s.tag.get("name"))
            .collect()
    };
    let mut names: Vec<_> = workbook
        .children_named("definedNames")
        .flat_map(|d| children(&d.xml))
        .filter_map(|child| {
            let (tag, inner) = split_element(&child.xml)?;
            if matches!(tag.get("hidden").as_deref(), Some("1" | "true"))
                || !is_range(&super::unescape(inner))
            {
                return None;
            }
            let name = tag.get("name")?;
            let name = name.strip_prefix("_xlnm.").unwrap_or(&name).to_owned();
            let sheet = match tag.get("localSheetId") {
                Some(index) => Some(
                    sheets
                        .get(index.parse::<usize>().ok()?)
                        .and_then(|s| s.tag.get("name"))?,
                ),
                None => None,
            };
            // By name, a sheet's own before the workbook's.
            let key = (
                name.to_lowercase(),
                sheet.is_none(),
                sheet.as_ref().map(|s| s.to_lowercase()),
            );
            let sheet = sheet.map_or_else(String::new, |s| format!("{}!", quoted(&s)));
            Some((key, format!("{sheet}{name}")))
        })
        .collect();
    names.sort();
    [
        ("Worksheets", shown("/worksheet")),
        ("Charts", shown("/chartsheet")),
        (
            "Named Ranges",
            names.into_iter().map(|(_, shown)| shown).collect(),
        ),
    ]
    .into_iter()
    .filter(|(_, list)| !list.is_empty())
    .collect()
}

/// The titles an `app.xml` lists now, and how many are under each of its
/// headings, whatever language those are in.
fn listed(app: &Doc) -> (Vec<String>, Vec<usize>) {
    let vector = |name: &str| {
        app.child(name)
            .and_then(|c| children(&c.xml).into_iter().next())
            .map(|v| children(&v.xml))
            .unwrap_or_default()
    };
    let titles = vector("TitlesOfParts")
        .iter()
        .map(|c| inner_text(&c.xml))
        .collect();
    let counts = vector("HeadingPairs")
        .iter()
        .flat_map(|variant| children(&variant.xml))
        .filter(|c| local(&c.name) == "i4")
        .filter_map(|c| inner_text(&c.xml).trim().parse().ok())
        .collect();
    (titles, counts)
}

/// `app` with its lists saying `contents`, when they say something else.
fn with_contents(app: &mut Doc, contents: &[(&str, Vec<String>)]) {
    let titles: Vec<String> = contents.iter().flat_map(|(_, l)| l.clone()).collect();
    let counts: Vec<usize> = contents.iter().map(|(_, l)| l.len()).collect();
    if listed(app) == (titles.clone(), counts) {
        return;
    }
    let pairs: String = contents
        .iter()
        .map(|(heading, list)| {
            format!(
                "<vt:variant><vt:lpstr>{heading}</vt:lpstr></vt:variant>\
                 <vt:variant><vt:i4>{}</vt:i4></vt:variant>",
                list.len()
            )
        })
        .collect();
    let parts: String = titles
        .iter()
        .map(|t| {
            // Quotes are written as they are, as Excel does.
            let text = escape(t).replace("&apos;", "'").replace("&quot;", "\"");
            format!("<vt:lpstr>{text}</vt:lpstr>")
        })
        .collect();
    let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    replace.insert(
        "HeadingPairs",
        vec![format!(
            "<HeadingPairs><vt:vector size=\"{}\" baseType=\"variant\">{pairs}</vt:vector></HeadingPairs>",
            contents.len() * 2
        )],
    );
    replace.insert(
        "TitlesOfParts",
        vec![format!(
            "<TitlesOfParts><vt:vector size=\"{}\" baseType=\"lpstr\">{parts}</vt:vector></TitlesOfParts>",
            titles.len()
        )],
    );
    declare(&mut app.root, &APP);
    rewrite(app, &replace, APP_ORDER);
}

/// `custom` marking the workbook final, or not.
fn with_final_mark(custom: &mut Doc, is_final: bool) {
    custom.children.retain(|c| !is_final_mark(&c.xml));
    if !is_final {
        return;
    }
    declare(&mut custom.root, &CUSTOM);
    // Ids start at 2, and each property has one of its own.
    let pid = custom
        .children
        .iter()
        .filter_map(|c| Tag::parse(&c.xml)?.get("pid")?.parse::<u32>().ok());
    let pid = zcel_core::free_number(pid.chain([1]));
    let xml = format!(
        "<x><property fmtid=\"{{D5CDD505-2E9C-101B-9397-08002B2CF9AE}}\" pid=\"{pid}\" \
         name=\"{FINAL}\"><vt:bool>true</vt:bool></property></x>"
    );
    custom.children.extend(children(&xml));
}

/// `package`, which holds `book` otherwise, with the book's document
/// properties, saved at `now` (ISO 8601 in UTC), and without the parts of
/// the package it is saved `from` that nothing in it has any more.
pub(crate) fn apply(
    package: Vec<u8>,
    book: &Book,
    now: &str,
    from: Option<&[u8]>,
) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(package.as_slice())).map_err(zip_error)?;
    let names = entry_names(&mut zip)?;
    let mut rels =
        Rels::parse(&required(&mut zip, PACKAGE_RELS)?).ok_or_else(|| malformed(PACKAGE_RELS))?;
    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut workbook =
        Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let mut workbook_rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;

    // Each part as the package has it, or an empty one. One there that
    // cannot be read, or only up to where it was cut, is left as it is.
    let whole = |name: &str, xml: String| match super::damage::read(name, &xml) {
        super::damage::Reading::Whole => Doc::parse(&xml),
        _ => None,
    };
    let mut open = |part: &Part| -> (String, bool, Option<Doc>) {
        match part_name(Some(&rels), part).filter(|name| names.contains(name)) {
            Some(name) => {
                let doc = text(&mut zip, &name).and_then(|xml| whole(&name, xml));
                (name, true, doc)
            }
            // One that is there and that no relationship names gets one.
            None => {
                let there = names
                    .iter()
                    .any(|n| n == part.name)
                    .then(|| text(&mut zip, part.name));
                let there = there.flatten().and_then(|xml| whole(part.name, xml));
                let doc = there.or_else(|| Doc::parse(&format!("{XML}{}", part.root)));
                (part.name.to_owned(), false, doc)
            }
        }
    };
    let (core_name, had_core, mut core) = open(&CORE);
    let (app_name, had_app, mut app) = open(&APP);
    let (custom_name, had_custom, mut custom) = open(&CUSTOM);

    let was = read_parts(core.as_ref(), app.as_ref(), custom.as_ref());
    let mut now_is = book.properties().clone();
    now_is.modified = now.to_owned();
    if now_is.created.is_empty() {
        now_is.created = if was.created.is_empty() && !had_core {
            now.to_owned()
        } else {
            was.created.clone()
        };
    }
    // A workbook that is to hold no personal information
    // (`RemovePersonalInformation`) loses its people at every save.
    let private = now_is.remove_personal;
    if private {
        now_is.author.clear();
        now_is.last_modified_by.clear();
        now_is.manager.clear();
        now_is.company.clear();
    }
    let changes = |fields: &[(&'static str, &'static str, &String, &String)]| {
        fields
            .iter()
            .filter(|(_, _, was, is)| was != is)
            .map(|(name, open, _, is)| (*name, *open, (*is).clone()))
            .collect::<Vec<_>>()
    };
    const W3CDTF: &str = "xsi:type=\"dcterms:W3CDTF\"";
    let created = format!("dcterms:created {W3CDTF}");
    let modified = format!("dcterms:modified {W3CDTF}");
    if let Some(core) = &mut core {
        let mut list: Vec<(&'static str, &str, String)> = changes(&[
            ("title", "dc:title", &was.title, &now_is.title),
            ("subject", "dc:subject", &was.subject, &now_is.subject),
            ("creator", "dc:creator", &was.author, &now_is.author),
            ("keywords", "cp:keywords", &was.tags, &now_is.tags),
            (
                "description",
                "dc:description",
                &was.comments,
                &now_is.comments,
            ),
            (
                "lastModifiedBy",
                "cp:lastModifiedBy",
                &was.last_modified_by,
                &now_is.last_modified_by,
            ),
            ("category", "cp:category", &was.category, &now_is.category),
            (
                "contentStatus",
                "cp:contentStatus",
                &was.status,
                &now_is.status,
            ),
            (
                "lastPrinted",
                "cp:lastPrinted",
                &was.printed,
                &now_is.printed,
            ),
        ]);
        if was.created != now_is.created {
            list.push(("created", &created, now_is.created.clone()));
        }
        if was.modified != now_is.modified {
            list.push(("modified", &modified, now_is.modified.clone()));
        }
        with_texts(core, &CORE, CORE_ORDER, list);
    }
    if let Some(app) = &mut app {
        let list = changes(&[
            ("Manager", "Manager", &was.manager, &now_is.manager),
            ("Company", "Company", &was.company, &now_is.company),
            (
                "HyperlinkBase",
                "HyperlinkBase",
                &was.hyperlink_base,
                &now_is.hyperlink_base,
            ),
        ]);
        with_texts(app, &APP, APP_ORDER, list);
        with_contents(app, &contents(&workbook, &workbook_rels));
    }
    let unmade = was.custom > 0 && now_is.custom == 0;
    let custom_changed = was.is_final != now_is.is_final || unmade;
    if let Some(custom) = &mut custom
        && custom_changed
    {
        if unmade {
            custom.children.clear();
        }
        with_final_mark(custom, now_is.is_final);
    }

    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut removed: HashSet<String> = HashSet::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    let mut put = |part: &Part, name: String, had: bool, doc: Option<Doc>| {
        let Some(doc) = doc else { return };
        if had {
            replaced.insert(name, doc.to_xml().into_bytes());
            return;
        }
        let id = rels.fresh_id();
        rels.add(&id, part.relationship, &name);
        types.remove_part(&name);
        types.add_override(&name, part.content_type);
        if names.contains(&name) {
            replaced.insert(name, doc.to_xml().into_bytes());
        } else {
            added.push((name, doc.to_xml().into_bytes()));
        }
    };
    put(&CORE, core_name, had_core, core);
    put(&APP, app_name, had_app, app);
    if custom_changed && custom.is_some() {
        if custom.as_ref().is_some_and(|c| c.children.is_empty()) {
            rels.remove(|r| r.kind == CUSTOM.relationship);
            types.remove_part(&custom_name);
            removed.insert(custom_name);
        } else {
            put(&CUSTOM, custom_name, had_custom, custom);
        }
    }
    if private || is_private(&workbook) {
        set_private(&mut workbook, private);
        replaced.insert(WORKBOOK.to_owned(), workbook.to_xml().into_bytes());
    }
    if now_is.drop_custom_xml && names.iter().any(|n| n.starts_with(CUSTOM_XML)) {
        for name in names.iter().filter(|n| n.starts_with(CUSTOM_XML)) {
            types.remove_part(name);
            removed.insert(name.clone());
        }
        // The relationship to an item, from the workbook or the package.
        workbook_rels.remove(|r| r.kind.ends_with("/customXml"));
        rels.remove(|r| r.kind.ends_with("/customXml"));
    }
    // The people of threads that are all gone go with them.
    let parts = names.iter().filter(|n| !removed.contains(*n)).cloned();
    if !privacy::has_threads(&types, parts) {
        workbook_rels.remove(|r| r.kind.ends_with("/person"));
    }
    replaced.insert(
        WORKBOOK_RELS.to_owned(),
        workbook_rels.to_xml().into_bytes(),
    );
    replaced.insert(PACKAGE_RELS.to_owned(), rels.to_xml().into_bytes());
    let changed: HashMap<&str, &[u8]> = replaced
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .chain(added.iter().map(|(n, b)| (n.as_str(), b.as_slice())))
        .collect();
    for name in privacy::left_behind(&mut zip, &changed, &removed, from) {
        types.remove_part(&name);
        replaced.remove(&name);
        removed.insert(name);
    }
    if private {
        let scenarios = book
            .sheet_ids()
            .iter()
            .any(|s| book.scenarios(*s).is_some_and(|all| !all.list.is_empty()));
        for name in names.iter().filter(|n| !removed.contains(*n)) {
            let Some(kind) = types.type_of(name) else {
                continue;
            };
            if privacy::may_name_people(&kind, scenarios)
                && let Some(xml) = text(&mut zip, name)
                && let Some(xml) = privacy::without_people(&kind, &xml)
            {
                replaced.insert(name.clone(), xml.into_bytes());
            }
        }
    }
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    rewrite_zip(&mut zip, replaced, &removed, added)
}

/// The time now as the parts write it.
pub(crate) fn now() -> String {
    let stamp = zcel_core::comment_time_now();
    format!("{}Z", stamp.split('.').next().unwrap_or(&stamp))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which names Excel 365 listed of a workbook with each of these.
    #[test]
    fn a_name_is_a_range_when_it_is_only_references() {
        for yes in [
            "Sheet1!$A:$A",
            "Sheet1!$A$1:$A$3,Sheet1!$B$1",
            "'It''s'!$A$1",
            "Sheet1!A1",
            "Data!$1:$1",
            "Data!$A:$B,Data!$1:$2",
            "Sales[Region]",
            "Sales[[#Totals],[Qty]]",
        ] {
            assert!(is_range(yes), "{yes}");
        }
        for no in [
            "'It''s:Sheet1'!$A$1",
            "{1,2}",
            "5",
            "SUM(Sheet1!$A$1:$A$3)",
            "INDEX(Sheet1!$A:$A,2)",
            "ACol",
            "OFFSET(Sheet1!$A$1,0,0,2,1)",
            "Sheet1!#REF!",
            "[1]Sheet1!$A$1",
            "Sheet1!$A$1+1",
            "\"a!A1\"",
            "Sales[Qty]*Sales[Price]",
            "SUM(Sales[Qty])",
            "",
        ] {
            assert!(!is_range(no), "{no}");
        }
    }

    #[test]
    fn a_change_leaves_what_it_does_not_name() {
        let xml = r#"<?xml version="1.0"?><c:coreProperties xmlns:c="cp" xmlns:d="dc"><d:title>Old</d:title><d:language>en</d:language><c:version>3</c:version></c:coreProperties>"#;
        let mut doc = Doc::parse(xml).unwrap();
        with_texts(
            &mut doc,
            &CORE,
            CORE_ORDER,
            vec![
                ("title", "dc:title", "A & B".to_owned()),
                ("subject", "dc:subject", "S".to_owned()),
            ],
        );
        let out = doc.to_xml();
        assert!(out.contains("<d:title>A &amp; B</d:title>"), "{out}");
        assert!(out.contains("<dc:subject>S</dc:subject>"), "{out}");
        assert!(out.contains("<d:language>en</d:language><c:version>3</c:version>"));
        assert!(out.contains("xmlns:dc=\"http://purl.org/dc/elements/1.1/\""));
        // An emptied property goes.
        with_texts(
            &mut doc,
            &CORE,
            CORE_ORDER,
            vec![("title", "dc:title", String::new())],
        );
        assert!(!doc.to_xml().contains("title"));
    }
}
