//! Links to other workbooks in a package: the `xl/externalLinks` parts,
//! each with the workbook's path in its relationships, its sheets and
//! names and the cells read of it, in the order `externalReferences`
//! numbers them. Formulas say `[1]Sheet1!A1`; the book calls a linked
//! workbook by its path (`zcel_core`'s `book/external.rs`).
//!
//! Reading works out paths as text only. No other file is looked at, not
//! even to see whether it is there: a path may name another computer.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{
    Book, CellError, CellRef, CellValue, ExternalBook, ExternalBookName, ExternalSheet, LinkUpdate,
};
use zip::ZipArchive;

use super::{
    CONTENT_TYPES, Child, Doc, Rel, Rels, Tag, Types, WORKBOOK, WORKBOOK_ORDER, WORKBOOK_RELS,
    children, entry_names, escape, malformed, merge_children, required, rewrite_zip, split_element,
    text, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::layout::{attributes, elements};

pub(super) mod numbers;
mod reach;

pub use reach::{IsDisk, Reach, drive_of, is_own_disk, led_away, reach, rooted};

pub(super) const LINK_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink";
const PATH_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLinkPath";
const LINK_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.externalLink+xml";

// ---- Paths ---------------------------------------------------------------

/// Whether a path is written as Windows writes them.
fn is_windows(path: &str) -> bool {
    path.starts_with("\\\\")
        || path.as_bytes().get(1) == Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic()
}

/// Whether a path or address says by itself where the file is.
pub fn is_absolute(path: &str) -> bool {
    is_windows(path) || path.starts_with('/') || is_web(path)
}

/// Whether a link leads to an address on the web.
pub fn is_web(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// A path as a relationship's target has it: Excel writes these few
/// characters by their codes, and every other as it is.
fn encoded(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' | '#' | '%' | '"' | '<' | '>' | '?' | '{' | '}' | '|' | '^' | '`' => {
                out.push_str(&format!("%{:02X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

/// The path a link's target means in a file in the folder `dir`.
fn target_path(target: &str, dir: Option<&str>) -> String {
    if is_web(target) {
        return target.to_owned();
    }
    if let Some(rest) = target.strip_prefix("file:///") {
        let path = decoded(rest);
        // `file:///home/x` has lost its first slash, `file:///C:\x` none.
        return if is_windows(&path) || path.starts_with('/') {
            path
        } else {
            format!("/{path}")
        };
    }
    if let Some(rest) = target.strip_prefix("file://") {
        return format!("\\\\{}", decoded(rest).replace('/', "\\"));
    }
    let path = decoded(target);
    if is_windows(&path) {
        return path;
    }
    let Some(dir) = dir else {
        return path;
    };
    let windows = is_windows(dir);
    if path.starts_with(['/', '\\']) {
        // From the root of the drive the file is on.
        return match dir.as_bytes().get(1) {
            Some(b':') => format!("{}{}", &dir[..2], path.replace('/', "\\")),
            _ => path,
        };
    }
    let mut parts: Vec<&str> = if windows {
        dir.split(['\\', '/']).collect()
    } else {
        dir.split('/').collect()
    };
    if parts.last() == Some(&"") {
        parts.pop();
    }
    // `..` goes no higher than the drive, or the share of a computer: a
    // path that did could end on a computer it does not name.
    let root = if dir.starts_with("\\\\") { 4 } else { 1 };
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > root {
                    parts.pop();
                }
            }
            part => parts.push(part),
        }
    }
    parts.join(if windows { "\\" } else { "/" })
}

/// The folder the file at `path` is in, as text.
fn folder_of(path: &Path) -> Option<String> {
    let path = std::path::absolute(path).ok()?;
    let dir = path.parent()?.to_string_lossy().into_owned();
    Some(match dir.strip_prefix("\\\\?\\UNC\\") {
        Some(share) => format!("\\\\{share}"),
        None => dir
            .strip_prefix("\\\\?\\")
            .map_or(dir.clone(), str::to_owned),
    })
}

/// The targets a link's part has, as Excel writes them.
#[derive(Debug, PartialEq, Eq)]
struct Targets {
    /// What the link goes by: from the file's own folder down, from the
    /// root of its drive, or the whole path elsewhere.
    main: String,
    absolute: Option<String>,
    relative: Option<String>,
}

fn targets(path: &str, dir: Option<&str>) -> Targets {
    let plain = |main: String| Targets {
        main,
        absolute: None,
        relative: None,
    };
    if is_web(path) {
        return plain(path.to_owned());
    }
    if !is_absolute(path) {
        return plain(encoded(&path.replace('\\', "/")));
    }
    let whole = format!(
        "file:///{}",
        encoded(path.strip_prefix('/').unwrap_or(path))
    );
    let windows = is_windows(path);
    let split = |p: &str| -> Vec<String> {
        let sep: &[char] = if windows { &['\\', '/'] } else { &['/'] };
        p.trim_end_matches(sep)
            .split(sep)
            .map(str::to_owned)
            .collect()
    };
    let Some(dir) = dir.filter(|d| is_windows(d) == windows && !d.starts_with("\\\\")) else {
        return plain(whole);
    };
    let (to, from) = (split(path), split(dir));
    let same = |a: &str, b: &str| {
        if windows {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    let common = to.iter().zip(&from).take_while(|(a, b)| same(a, b)).count();
    // Another drive has nothing in common with this one.
    if common == 0 || path.starts_with("\\\\") {
        return plain(whole);
    }
    let down = encoded(&to[common..].join("/"));
    if common == from.len() {
        return Targets {
            main: down,
            absolute: Some(whole),
            relative: None,
        };
    }
    Targets {
        main: format!("/{}", encoded(&to[1..].join("/"))),
        absolute: Some(whole),
        relative: Some(format!("{}{down}", "../".repeat(from.len() - common))),
    }
}

// ---- Reading -------------------------------------------------------------

/// The parts of the links in `workbook`, in the order formulas number
/// them.
pub(super) fn link_parts(workbook: &Doc, rels: &Rels) -> Vec<Option<String>> {
    let Some(list) = workbook.child("externalReferences") else {
        return Vec::new();
    };
    let rels = rels.by_ids();
    children(&list.xml)
        .iter()
        .map(|c| {
            let tag = Tag::parse(&c.xml)?;
            let id = tag
                .attrs
                .iter()
                .find(|(k, _)| k == "id" || k.ends_with(":id"))?;
            Some(rels.get(&id.1)?.part("xl"))
        })
        .collect()
}

fn rels_of(part: &str) -> String {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    format!("{dir}/_rels/{file}.rels")
}

/// The other workbooks the package links to, in the order formulas
/// number them (`[1]`, `[2]`), with the cells it cached from them.
/// `path` is the package's own file, which relative links start from.
pub(crate) fn read(archive: &Archive, path: Option<&Path>) -> Vec<ExternalBook> {
    let parse = |name: &str| archive.read_entry(name).and_then(|xml| Doc::parse(&xml));
    let Some(workbook) = parse(WORKBOOK) else {
        return Vec::new();
    };
    let Some(rels) = archive
        .read_entry(WORKBOOK_RELS)
        .and_then(|xml| Rels::parse(&xml))
    else {
        return Vec::new();
    };
    let parts = link_parts(&workbook, &rels);
    if parts.is_empty() {
        return Vec::new();
    }
    let dir = path.and_then(folder_of);
    // Each part is read once. Excel writes no part for two links, and a
    // small file could name a large one any number of times.
    let mut seen: HashMap<&str, usize> = HashMap::new();
    let first: Vec<usize> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            part.as_ref()
                .map_or(i, |part| *seen.entry(part).or_insert(i))
        })
        .collect();
    let mut books: Vec<ExternalBook> = parts
        .iter()
        .enumerate()
        .map(|(i, part)| {
            let mut book = part
                .as_ref()
                .filter(|_| first[i] == i)
                .and_then(|part| read_book(archive, part, dir.as_deref()))
                .unwrap_or_default();
            book.part = Some(i + 1);
            book
        })
        .collect();
    for (i, &first) in first.iter().enumerate().filter(|(i, first)| i != *first) {
        books[i].path = books[first].path.clone();
    }
    // What else than cells and names reads them.
    for name in archive.entry_names() {
        if numbers::is_xml(&name)
            && !is_modelled(&name)
            && let Some(xml) = archive.read_entry(&name)
        {
            for called in numbers::named_in(&xml) {
                if let Some(book) = numbers::place(&called).and_then(|i| books.get_mut(i)) {
                    book.elsewhere = true;
                }
            }
        }
    }
    books
}

/// Whether a part is one whose references to other workbooks are the
/// book's own formulas and names, or that has none.
fn is_modelled(part: &str) -> bool {
    part == WORKBOOK
        || part.starts_with("xl/worksheets/")
        || part.starts_with("xl/externalLinks/")
        || part == "xl/sharedStrings.xml"
        || part == "xl/styles.xml"
        || part.starts_with("docProps/")
}

fn read_book(archive: &Archive, part: &str, dir: Option<&str>) -> Option<ExternalBook> {
    let xml = archive.read_entry(part)?;
    let rels = archive
        .read_entry(&rels_of(part))
        .and_then(|xml| Rels::parse(&xml))?;
    let (mut ids, mut book) = parse_book(&xml);
    let place = |id: Option<String>| {
        let rel = rels.by_id(&id?)?;
        // One with no place is in no folder.
        let dir = dir.filter(|_| !is_missing(&rel));
        Some(target_path(&rel.target, dir))
    };
    book.path = place(ids.remove("externalBook"))?;
    book.alternate = place(ids.remove("absoluteUrl")).filter(|p| *p != book.path);
    Some(book)
}

/// A link part's sheets, names and cells, and the relationship ids of the
/// elements that say where the workbook is.
fn parse_book(xml: &str) -> (HashMap<String, String>, ExternalBook) {
    let mut reader = Reader::from_str(xml);
    let mut ids = HashMap::new();
    let mut book = ExternalBook::default();
    let mut current: Option<usize> = None;
    let mut cell: Option<(CellRef, String)> = None;
    let mut text = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let mut a = attributes(&e);
                let name = e.local_name();
                match name.as_ref() {
                    kind @ ("externalBook" | "absoluteUrl") => {
                        let id = a.iter().find(|(k, _)| k.ends_with(":id"));
                        if let Some((_, id)) = id {
                            ids.insert(kind.to_owned(), id.clone());
                        }
                    }
                    "sheetName" => book.sheets.push(ExternalSheet {
                        name: a.remove("val").unwrap_or_default(),
                        ..ExternalSheet::default()
                    }),
                    // A sheet's own names have a `sheetId`; formulas do
                    // not reach them through the workbook.
                    "definedName" if !a.contains_key("sheetId") => {
                        let formula = a.remove("refersTo").unwrap_or_default();
                        book.names.push(ExternalBookName {
                            name: a.remove("name").unwrap_or_default(),
                            formula: formula.trim_start_matches('=').to_owned(),
                        });
                    }
                    "sheetData" => {
                        current = a.get("sheetId").and_then(|v| v.parse().ok());
                        if let Some(sheet) = current.and_then(|i| book.sheets.get_mut(i)) {
                            sheet.missing = a
                                .get("refreshError")
                                .is_some_and(|v| v == "1" || v == "true");
                        }
                    }
                    "cell" => {
                        let at = a.get("r").and_then(|r| r.parse().ok());
                        cell = at.map(|at| (at, a.remove("t").unwrap_or_default()));
                        text.clear();
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) => text.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) => {
                let entity = format!("&{};", r.xml10_content());
                if let Ok(c) = quick_xml::escape::unescape(&entity) {
                    text.push_str(&c);
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "cell" => {
                if let (Some((at, kind)), Some(sheet)) =
                    (cell.take(), current.and_then(|i| book.sheets.get_mut(i)))
                {
                    sheet.cells.insert(at, cached_value(&kind, &text));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    (ids, book)
}

fn cached_value(kind: &str, text: &str) -> CellValue {
    match kind {
        "str" | "s" | "inlineStr" => CellValue::Text(text.to_owned()),
        "b" => CellValue::Bool(text.trim() == "1"),
        "e" => CellValue::parse_input(text.trim())
            .filter(|v| matches!(v, CellValue::Error(_)))
            .unwrap_or(CellValue::Error(CellError::Ref)),
        _ => match text.trim().parse::<f64>() {
            Ok(n) => CellValue::Number(n),
            Err(_) => CellValue::Text(text.to_owned()),
        },
    }
}

/// What the workbook part says to do about its links on opening.
pub(crate) fn read_update(archive: &Archive) -> LinkUpdate {
    let xml = archive.read_entry(WORKBOOK).unwrap_or_default();
    match elements(&xml, "workbookPr")
        .first()
        .and_then(|a| a.get("updateLinks"))
        .map(String::as_str)
    {
        Some("always") => LinkUpdate::Always,
        Some("never") => LinkUpdate::Never,
        _ => LinkUpdate::Ask,
    }
}

/// Formula text of the book as files have it, other workbooks numbered.
pub(crate) fn numbered(book: &Book, src: &str) -> String {
    if book.external_books().is_empty() {
        return src.to_owned();
    }
    zcel_core::formula::map_external_books(src, &|path| {
        book.external_index(path).map(|i| (i + 1).to_string())
    })
}

// ---- Writing -------------------------------------------------------------

/// The package with the book's links: the parts of those that did not
/// change stay as the file has them, but for the path where the file goes
/// to another folder; the others are written as Excel writes them, and
/// those nothing reads are left out. `path` is where the package goes.
pub(crate) fn apply(package: Vec<u8>, book: &Book, path: &Path) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(package.as_slice())).map_err(zip_error)?;
    let workbook_xml = required(&mut zip, WORKBOOK)?;
    let mut workbook = Doc::parse(&workbook_xml).ok_or_else(|| malformed(WORKBOOK))?;
    let mut rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let there = link_parts(&workbook, &rels);
    let said = workbook
        .child("workbookPr")
        .and_then(|c| Tag::parse(&c.xml)?.get("updateLinks"));
    let update = match book.link_update() {
        LinkUpdate::Ask => None,
        LinkUpdate::Always => Some("always"),
        LinkUpdate::Never => Some("never"),
    };
    // `userSet` is another word for asking.
    let says_so = said.as_deref().filter(|s| *s != "userSet") == update;
    let books = book.external_books();
    if books.is_empty() && there.is_empty() && says_so {
        return Ok(package);
    }

    let names = entry_names(&mut zip)?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut removed: HashSet<String> = HashSet::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    if !says_so {
        set_update(&mut workbook, update);
    }

    // The part each link has in this package. It may be another file than
    // the one read, saved since with fewer links, so its name must agree.
    let mut free: Vec<Option<(String, String)>> = there
        .iter()
        .map(|part| {
            let part = part.clone()?;
            let name = part_file_name(&mut zip, &part);
            Some((part, name))
        })
        .collect();
    let mut parts: Vec<Option<String>> = Vec::new();
    for link in books {
        // One that changed is written anew.
        let fits = |slot: &Option<(String, String)>| {
            let named = |(_, name): &(String, String)| name.eq_ignore_ascii_case(link.name());
            link.part.is_some() && !link.changed && slot.as_ref().is_some_and(named)
        };
        let own = link.part.and_then(|n| n.checked_sub(1));
        let slot = own
            .filter(|&i| free.get(i).is_some_and(fits))
            .or_else(|| free.iter().position(fits));
        parts.push(slot.and_then(|i| free[i].take()).map(|(part, _)| part));
    }

    // Links nothing reads go, and the others close ranks.
    let droppable =
        |link: &ExternalBook| !link.path.is_empty() && (link.broken || link.part.is_none());
    // Whatever holds a formula may name one, by its number or, where zcel
    // took the formula from a cell, by its path, which a file does not have.
    let place = |called: &str| numbers::place(called).or_else(|| book.external_index(called));
    let mut read: HashSet<usize> = HashSet::new();
    let mut by_path = false;
    if !books.is_empty() {
        for name in names.iter().filter(|n| is_formula_part(n)) {
            let Some(xml) = text(&mut zip, name) else {
                continue;
            };
            for called in numbers::named_in(&xml) {
                read.extend(place(&called));
                by_path |= numbers::place(&called).is_none();
            }
        }
    }
    let mut to: Vec<Option<usize>> = Vec::new();
    let mut count = 0;
    for (i, link) in books.iter().enumerate() {
        let stays = !droppable(link) || read.contains(&i);
        to.push(stays.then_some(count));
        count += usize::from(stays);
    }
    let moves = to
        .iter()
        .enumerate()
        .any(|(i, new)| new.is_some_and(|new| new != i));
    if moves || by_path {
        let number = |called: &str| {
            let new = to.get(place(called)?).copied().flatten()?;
            Some((new + 1).to_string())
        };
        for name in names
            .iter()
            .filter(|n| is_formula_part(n) && *n != WORKBOOK)
        {
            if let Some(xml) = text(&mut zip, name).and_then(|xml| numbers::mapped(&xml, &number)) {
                replaced.insert(name.clone(), xml.into_bytes());
            }
        }
        for child in &mut workbook.children {
            if let Some(xml) = numbers::mapped(&child.xml, &number) {
                child.xml = xml;
            }
        }
    }

    let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let mut taken: HashSet<String> = names.iter().cloned().collect();
    let mut drop_part = |part: &str, rels: &mut Rels, types: &mut Types| {
        rels.remove(|r| r.kind == LINK_REL && r.part("xl") == part);
        types.remove_part(part);
        removed.insert(part.to_owned());
        removed.insert(rels_of(part));
    };
    let used: HashSet<String> = parts
        .iter()
        .zip(&to)
        .filter_map(|(part, new)| part.clone().filter(|_| new.is_some()))
        .collect();
    for (part, _) in free.into_iter().flatten() {
        if !used.contains(&part) {
            drop_part(&part, &mut rels, &mut types);
            taken.remove(&part);
        }
    }
    let dir = folder_of(path);
    let mut references = String::new();
    let mut ids: HashMap<String, String> = rels
        .all()
        .into_iter()
        .rev()
        .filter(|r| r.kind.ends_with("/externalLink"))
        .map(|r| (r.part("xl"), r.id))
        .collect();
    for (i, ((link, part), new)) in books.iter().zip(parts).zip(&to).enumerate() {
        if new.is_none() {
            if let Some(part) = part.filter(|part| !used.contains(part)) {
                drop_part(&part, &mut rels, &mut types);
            }
            continue;
        }
        let targets = targets(&link.path, dir.as_deref());
        let part = match part {
            Some(part) => {
                if is_absolute(&link.path)
                    && let Some(xml) =
                        led_to(&mut zip, &part, (&link.path, dir.as_deref()), &targets)
                {
                    replaced.insert(rels_of(&part), xml.into_bytes());
                }
                part
            }
            None if link.path.is_empty() => continue,
            None => {
                let part = (1..)
                    .map(|n| format!("xl/externalLinks/externalLink{n}.xml"))
                    .find(|p| !super::is_taken(&taken, p))
                    .expect("some number is free");
                taken.insert(part.clone());
                added.push((
                    part.clone(),
                    part_xml(&book.link_to_save(i), &targets).into_bytes(),
                ));
                added.push((rels_of(&part), part_rels(&targets).into_bytes()));
                types.add_override(&part, LINK_TYPE);
                let id = rels.fresh_id();
                rels.add(&id, LINK_REL, part.strip_prefix("xl/").unwrap_or(&part));
                ids.insert(part.clone(), id);
                part
            }
        };
        let id = ids.get(&part).cloned().unwrap_or_default();
        references.push_str(&format!(
            r#"<externalReference xmlns:r="{OFFICE_RELS}" r:id="{}"/>"#,
            escape(&id)
        ));
    }
    let list = if references.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "<externalReferences>{references}</externalReferences>"
        )]
    };
    put_child(&mut workbook, "externalReferences", list);
    replaced.insert(WORKBOOK.to_owned(), workbook.to_xml().into_bytes());
    replaced.insert(WORKBOOK_RELS.to_owned(), rels.to_xml().into_bytes());
    replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    replaced.retain(|name, _| !removed.contains(name));
    rewrite_zip(&mut zip, replaced, &removed, added)
}

pub(super) const OFFICE_RELS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The package with the ranges its PivotTables read from the file it came
/// from, `source`, said to be in the one it is saved as, `path`. Excel
/// names a workbook's own file so when a table was made before the file
/// had its name, and follows it on Save As.
pub(crate) fn follow_own_file(
    package: Vec<u8>,
    source: Option<&Path>,
    path: &Path,
) -> Result<Vec<u8>, Error> {
    let whole = |file: &Path| {
        let name = file.file_name()?.to_string_lossy().into_owned();
        Some(target_path(&encoded(&name), folder_of(file).as_deref()))
    };
    let (Some(was), Some(now)) = (source.and_then(whole), whole(path)) else {
        return Ok(package);
    };
    if was == now {
        return Ok(package);
    }
    let dir = source.and_then(folder_of);
    let mut zip = ZipArchive::new(Cursor::new(package.as_slice())).map_err(zip_error)?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for part in entry_names(&mut zip)? {
        if !part.starts_with("xl/pivotCache/_rels/") {
            continue;
        }
        let Some(mut rels) = text(&mut zip, &part).and_then(|xml| Rels::parse(&xml)) else {
            continue;
        };
        let mut changed = false;
        for child in rels.children_mut() {
            let Some((mut tag, inner)) = split_element(&child.xml) else {
                continue;
            };
            let own = tag.get("TargetMode").as_deref() == Some("External")
                && tag
                    .get("Target")
                    .is_some_and(|t| target_path(&t, dir.as_deref()).eq_ignore_ascii_case(&was));
            if own {
                tag.set("Target", escape(&targets(&now, None).main));
                child.xml = tag.to_xml(inner);
                changed = true;
            }
        }
        if changed {
            replaced.insert(part, rels.to_xml().into_bytes());
        }
    }
    if replaced.is_empty() {
        return Ok(package);
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

/// The other workbook a PivotTable's cache reads, whose definition names it
/// by relationship `id` of `rels`; `None` for `path`, the file it is in.
pub(super) fn source_book(rels: &Rels, id: &str, path: Option<&Path>) -> Option<String> {
    let rel = rels.by_id(id).filter(|r| r.external)?;
    let dir = path.and_then(folder_of);
    let book = target_path(&rel.target, dir.as_deref());
    let own = path.and_then(|p| {
        let name = p.file_name()?.to_string_lossy().into_owned();
        Some(target_path(&encoded(&name), dir.as_deref()))
    });
    (!own.is_some_and(|own| own.eq_ignore_ascii_case(&book))).then_some(book)
}

/// The package, which has the PivotTables of `book`, with the caches of
/// those that read other workbooks leading there from `path`, where it
/// goes.
pub(crate) fn lead_sources(package: Vec<u8>, book: &Book, path: &Path) -> Result<Vec<u8>, Error> {
    let tables = book.pivot_tables();
    if tables
        .iter()
        .all(|p| p.source.book.is_none() && !p.refreshed)
    {
        return Ok(package);
    }
    let dir = folder_of(path);
    let mut zip = ZipArchive::new(Cursor::new(package.as_slice())).map_err(zip_error)?;
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let entries = super::sheet_entries(&workbook, &rels);
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    let mut added: Vec<(String, Vec<u8>)> = Vec::new();
    for (entry, sheet) in entries.iter().zip(book.sheet_ids()) {
        let of_sheet = |p: &&zcel_core::PivotTable| p.sheet == sheet;
        if !tables.iter().any(|p| of_sheet(&p)) {
            continue;
        }
        let rels = text(&mut zip, &rels_of(&entry.part)).and_then(|x| Rels::parse(&x));
        for rel in rels.iter().flat_map(Rels::all) {
            if !rel.kind.ends_with("/pivotTable") {
                continue;
            }
            let part = rel.part("xl/worksheets");
            let name = text(&mut zip, &part).and_then(|x| Doc::parse(&x)?.root.get("name"));
            let mut own = tables.iter().filter(of_sheet);
            let Some(pivot) = own.find(|p| Some(&p.name) == name.as_ref()) else {
                continue;
            };
            let Some(cache) = super::pivots::pivot_cache_of(&mut zip, &part) else {
                continue;
            };
            let rels_name = rels_of(&cache);
            if replaced.contains_key(&cache) {
                continue;
            }
            let cache_rels = text(&mut zip, &rels_name);
            let mut rels = match &cache_rels {
                Some(xml) => Rels::parse(xml).ok_or_else(|| malformed(&rels_name))?,
                None => Rels::empty(),
            };
            let Some(mut doc) = text(&mut zip, &cache).and_then(|x| Doc::parse(&x)) else {
                continue;
            };
            let Some(source) = (doc.children.iter_mut()).find(|c| c.name.ends_with("cacheSource"))
            else {
                continue;
            };
            let Some((list, _)) = split_element(&source.xml) else {
                continue;
            };
            let mut parts = children(&source.xml);
            let place = parts
                .iter()
                .position(|c| c.name.ends_with("worksheetSource"));
            let Some(place) = place else {
                continue;
            };
            let Some((mut tag, inner)) = split_element(&parts[place].xml) else {
                continue;
            };
            let key = tag.attrs.iter().find(|(k, _)| k.ends_with(":id")).cloned();
            match &pivot.source.book {
                Some(to) => {
                    let there = key.as_ref().and_then(|(_, id)| rels.by_id(id));
                    let there = there.map(|r| target_path(&r.target, dir.as_deref()));
                    if there.is_some_and(|t| t.eq_ignore_ascii_case(to)) {
                        continue;
                    }
                    if let Some((_, id)) = &key {
                        rels.remove(|r| r.id == *id);
                    }
                    let id = rels.fresh_id();
                    rels.add_external(&id, PATH_REL, &targets(to, dir.as_deref()).main);
                    let key = key.map_or_else(|| "r:id".to_owned(), |(key, _)| key);
                    tag.set(&key, id);
                }
                // One that read another once, and has its data here now.
                None => match key.filter(|_| pivot.refreshed) {
                    Some((key, id)) => {
                        let own = source_book(&rels, &id, Some(path)).is_none();
                        if own {
                            continue;
                        }
                        rels.remove(|r| r.id == id);
                        tag.remove(&key);
                    }
                    None => continue,
                },
            }
            parts[place].xml = tag.to_xml(inner);
            let inner: String = parts.into_iter().map(|c| c.xml).collect();
            source.xml = list.to_xml(&inner);
            if !doc.root.has("xmlns:r") {
                let ns = OFFICE_RELS.to_owned();
                doc.root.attrs.push(("xmlns:r".to_owned(), ns));
            }
            replaced.insert(cache, doc.to_xml().into_bytes());
            let rels = rels.to_xml().into_bytes();
            match cache_rels {
                Some(_) => drop(replaced.insert(rels_name, rels)),
                None => added.push((rels_name, rels)),
            }
        }
    }
    if replaced.is_empty() {
        return Ok(package);
    }
    rewrite_zip(&mut zip, replaced, &HashSet::new(), added)
}

/// Whether a part may hold formulas that name a link.
fn is_formula_part(part: &str) -> bool {
    numbers::is_xml(part)
        && part.starts_with("xl/")
        && !part.starts_with("xl/externalLinks/")
        && part != "xl/sharedStrings.xml"
        && part != "xl/styles.xml"
}

fn set_update(workbook: &mut Doc, update: Option<&str>) {
    let tag = workbook
        .child("workbookPr")
        .and_then(|c| split_element(&c.xml).map(|(tag, inner)| (tag, inner.to_owned())))
        .or_else(|| Some((Tag::parse("<workbookPr/>")?, String::new())));
    let Some((mut tag, inner)) = tag else {
        return;
    };
    match update {
        Some(update) => tag.set("updateLinks", update),
        None => tag.remove("updateLinks"),
    }
    put_child(workbook, "workbookPr", vec![tag.to_xml(&inner)]);
}

/// The workbook part with its `name` element being `xml`, or none.
pub(super) fn put_child(workbook: &mut Doc, name: &str, xml: Vec<String>) {
    let children = merge_children(
        &workbook.children,
        &BTreeMap::from([(name, xml)]),
        WORKBOOK_ORDER,
    );
    workbook.children = children
        .into_iter()
        .filter_map(|xml| {
            Some(Child {
                name: Tag::parse(&xml)?.name,
                xml,
            })
        })
        .collect();
}

/// Whether nothing says where the workbook `rel` leads to is: it was never
/// saved, and all there is of it is a name.
fn is_missing(rel: &Rel) -> bool {
    rel.kind.ends_with("/xlPathMissing")
}

/// The file name of the workbook a link part leads to.
fn part_file_name(zip: &mut ZipArchive<Cursor<&[u8]>>, part: &str) -> String {
    let link = text(zip, part).map(|xml| parse_book(&xml).0);
    let id = link.and_then(|mut ids| ids.remove("externalBook"));
    let rels = text(zip, &rels_of(part)).and_then(|xml| Rels::parse(&xml));
    let target = id.and_then(|id| Some(rels?.by_id(&id)?.target));
    let path = target.map(|t| target_path(&t, None)).unwrap_or_default();
    zcel_core::formula::book_file_name(&path).to_owned()
}

/// The relationships of a link part kept from the file, those that lead
/// elsewhere than to `path` from a file in `dir` taking their `targets`;
/// `None` when all of them lead there already.
fn led_to(
    zip: &mut ZipArchive<Cursor<&[u8]>>,
    part: &str,
    (path, dir): (&str, Option<&str>),
    targets: &Targets,
) -> Option<String> {
    let xml = text(zip, part)?;
    let book = parse_ids(&xml);
    let rels = Rels::parse(&text(zip, &rels_of(part))?)?;
    let mut out = Rels::empty();
    let mut changed = false;
    for rel in rels.all() {
        let wanted = match book.get(&rel.id).map(String::as_str) {
            Some("externalBook") => Some(&targets.main),
            Some("absoluteUrl") => targets.absolute.as_ref(),
            Some("relativeUrl") => targets.relative.as_ref(),
            _ => None,
        };
        let dir = dir.filter(|_| !is_missing(&rel));
        let there = target_path(&rel.target, dir).eq_ignore_ascii_case(path);
        let target = wanted.filter(|_| !there).unwrap_or(&rel.target);
        changed |= *target != rel.target;
        out.add_external(&rel.id, &rel.kind, target);
    }
    changed.then(|| out.to_xml())
}

/// Which element of a link part names each relationship.
fn parse_ids(xml: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for name in ["externalBook", "absoluteUrl", "relativeUrl"] {
        for a in elements(xml, name) {
            if let Some((_, id)) = a.iter().find(|(k, _)| k.ends_with(":id")) {
                out.insert(id.clone(), name.to_owned());
            }
        }
    }
    out
}

fn part_rels(targets: &Targets) -> String {
    let mut rels = Rels::empty();
    rels.add_external("rId1", PATH_REL, &targets.main);
    if let Some(absolute) = &targets.absolute {
        rels.add_external("rId2", PATH_REL, absolute);
    }
    if let Some(relative) = &targets.relative {
        rels.add_external("rId3", PATH_REL, relative);
    }
    rels.to_xml()
}

/// A link's part, as Excel writes it.
fn part_xml(link: &ExternalBook, targets: &Targets) -> String {
    let mut out = format!(
        concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
            r#"<externalLink xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main""#,
            r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#,
            r#" mc:Ignorable="xxl21""#,
            r#" xmlns:xxl21="http://schemas.microsoft.com/office/spreadsheetml/2021/extlinks2021">"#,
            r#"<externalBook xmlns:r="{}" r:id="rId1">"#
        ),
        OFFICE_RELS
    );
    if targets.absolute.is_some() {
        out.push_str(r#"<xxl21:alternateUrls><xxl21:absoluteUrl r:id="rId2"/>"#);
        if targets.relative.is_some() {
            out.push_str(r#"<xxl21:relativeUrl r:id="rId3"/>"#);
        }
        out.push_str("</xxl21:alternateUrls>");
    }
    out.push_str("<sheetNames>");
    for sheet in &link.sheets {
        out.push_str(&format!(r#"<sheetName val="{}"/>"#, escape(&sheet.name)));
    }
    out.push_str("</sheetNames>");
    if !link.names.is_empty() {
        out.push_str("<definedNames>");
        for name in &link.names {
            out.push_str(&format!(r#"<definedName name="{}""#, escape(&name.name)));
            // Excel leaves out what it does not know.
            if !name.formula.is_empty() {
                out.push_str(&format!(r#" refersTo="={}""#, escape(&name.formula)));
            }
            out.push_str("/>");
        }
        out.push_str("</definedNames>");
    }
    out.push_str("<sheetDataSet>");
    for (i, sheet) in link.sheets.iter().enumerate() {
        if sheet.missing {
            out.push_str(&format!(r#"<sheetData sheetId="{i}" refreshError="1"/>"#));
            continue;
        }
        if sheet.cells.is_empty() {
            out.push_str(&format!(r#"<sheetData sheetId="{i}"/>"#));
            continue;
        }
        out.push_str(&format!(r#"<sheetData sheetId="{i}">"#));
        let mut cells: Vec<_> = sheet.cells.iter().collect();
        cells.sort_unstable_by_key(|(at, _)| (at.row, at.col));
        for row in cells.chunk_by(|a, b| a.0.row == b.0.row) {
            out.push_str(&format!(r#"<row r="{}">"#, row[0].0.row + 1));
            for (at, value) in row {
                let (kind, text) = match value {
                    CellValue::Number(n) => ("", crate::numbers::text(*n)),
                    CellValue::Text(t) => (r#" t="str""#, escape(t)),
                    CellValue::Bool(b) => (r#" t="b""#, u8::from(*b).to_string()),
                    CellValue::Error(e) => (r#" t="e""#, cached_error(*e).to_owned()),
                    CellValue::Picture(_) => (r#" t="e""#, "#VALUE!".to_owned()),
                };
                out.push_str(&format!(r#"<cell r="{at}"{kind}><v>{text}</v></cell>"#));
            }
            out.push_str("</row>");
        }
        out.push_str("</sheetData>");
    }
    out.push_str("</sheetDataSet></externalBook></externalLink>");
    out
}

/// An error as a cache holds it, which knows only the oldest ones.
fn cached_error(e: CellError) -> &'static str {
    match e {
        CellError::Null
        | CellError::Div0
        | CellError::Value
        | CellError::Ref
        | CellError::Name
        | CellError::Num
        | CellError::NA => e.as_str(),
        _ => CellError::Value.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_excels() {
        // What Excel wrote for a book saved in C:\t\a
        // (tools/oracle/windows/make-links.ps1 and its like).
        let dir = Some(r"C:\t\a");
        let of = |main: &str, absolute: &str, relative: Option<&str>| Targets {
            main: main.into(),
            absolute: Some(format!("file:///{absolute}")),
            relative: relative.map(str::to_owned),
        };
        for (path, expected) in [
            (
                r"C:\t\up.xlsx",
                of("/t/up.xlsx", r"C:\t\up.xlsx", Some("../up.xlsx")),
            ),
            (
                r"C:\t\b\side.xlsx",
                of(
                    "/t/b/side.xlsx",
                    r"C:\t\b\side.xlsx",
                    Some("../b/side.xlsx"),
                ),
            ),
            (
                r"C:\t\a\deep\down.xlsx",
                of("deep/down.xlsx", r"C:\t\a\deep\down.xlsx", None),
            ),
            (
                r"C:\t\a\Ün #1%&+'=;(x) @.xlsx",
                of(
                    "Ün%20%231%25&+'=;(x)%20@.xlsx",
                    r"C:\t\a\Ün%20%231%25&+'=;(x)%20@.xlsx",
                    None,
                ),
            ),
        ] {
            let got = targets(path, dir);
            assert_eq!(got, expected);
            // Each of them leads back.
            for target in [Some(got.main), got.absolute, got.relative]
                .into_iter()
                .flatten()
            {
                assert_eq!(target_path(&target, dir), path, "{target}");
            }
        }
    }

    #[test]
    fn targets_elsewhere() {
        let whole = |path: &str, dir: Option<&str>| {
            let t = targets(path, dir);
            assert_eq!((t.absolute, t.relative), (None, None), "{path}");
            assert_eq!(target_path(&t.main, dir), path);
            t.main
        };
        assert_eq!(whole(r"D:\x.xlsx", Some(r"C:\t")), r"file:///D:\x.xlsx");
        assert_eq!(
            whole(r"\\nas\share\x y.xlsx", Some(r"C:\t")),
            r"file:///\\nas\share\x%20y.xlsx"
        );
        assert_eq!(whole(r"C:\x.xlsx", None), r"file:///C:\x.xlsx");
        assert_eq!(
            whole("https://example.com/a%20b.xlsx", Some(r"C:\t")),
            "https://example.com/a%20b.xlsx"
        );
        let unix = targets("/home/x/a b/y.xlsx", Some("/home/x"));
        assert_eq!(unix.main, "a%20b/y.xlsx");
        assert_eq!(
            unix.absolute.as_deref(),
            Some("file:///home/x/a%20b/y.xlsx")
        );
        assert_eq!(
            target_path("file:///home/x/a%20b/y.xlsx", None),
            "/home/x/a b/y.xlsx"
        );
        assert_eq!(
            target_path("file://nas/share/x.xlsx", None),
            r"\\nas\share\x.xlsx"
        );
        // A file whose folder is not known.
        assert_eq!(target_path("sub/x.xlsx", None), "sub/x.xlsx");
    }

    #[test]
    fn a_relative_path_does_not_climb_out() {
        for (target, dir, path) in [
            ("../../../../x.xlsx", r"C:\a\b", r"C:\x.xlsx"),
            ("../x.xlsx", r"\\nas\share\a", r"\\nas\share\x.xlsx"),
            // The name of another computer in the place of this one's.
            (
                "../../../../../evil/share/x.xlsx",
                r"\\nas\share\a",
                r"\\nas\share\evil\share\x.xlsx",
            ),
            ("../../../x.xlsx", "/home/a", "/x.xlsx"),
        ] {
            assert_eq!(target_path(target, Some(dir)), path, "{target}");
        }
    }
}
