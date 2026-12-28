//! Copied sheets given a part of the file of their own before a save. A
//! sheet's part and those it names hold what the book does not model:
//! printer settings, ActiveX controls, queries, the records of PivotTables.
//! So a copy starts from a copy of them, taken from the file the book is
//! saved into or, for a sheet that came from another workbook, from that
//! one's ([`SheetOrigin`]). It is put into the package the save merges into,
//! where the copy is then a sheet like any other the file had.
//!
//! What names the original alone stays out: its code name, its slicers and
//! timelines, which are written from the book, and mapped XML, which can
//! have one place only.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use zip::ZipArchive;

use zcel_core::{Book, DrawingParts, ExternalBook, SheetId, SheetOrigin};

use super::drawings::{dir_of, relative};
use super::links::{self, numbers};
use super::{
    CONTENT_TYPES, Child, Doc, Rels, STYLES, STYLES_ORDER, Tag, Types, WORKBOOK, WORKBOOK_ORDER,
    WORKBOOK_RELS, Zip, bytes_of, children, entry_names, for_each_dxf_id, fresh_part, is_taken,
    local, malformed, merge_children, rels_part, required, rewrite_zip, sheet_entries,
    split_element, text, zip_error,
};
use crate::Error;

const CONNECTIONS: &str = "xl/connections.xml";
const CONNECTIONS_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.connections+xml";
const CONNECTIONS_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/connections";

const STYLES_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
const STYLES_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";

/// How long a chain of parts naming one another is followed.
const MOST_DEEP: usize = 32;

/// The blocks of shape numbers a sheet had, and those of its copy.
type Blocks = HashMap<u32, u32>;

/// Numbers of links, as formulas in a file have them.
type Numbers = HashMap<String, String>;

/// The parts copied, by the names of the originals.
type Copied = HashMap<String, String>;

/// A copy that has a part of its own now.
#[derive(Debug)]
struct Graft {
    sheet: SheetId,
    file_sheet: u32,
    drawings: Option<Arc<DrawingParts>>,
    blocks: Blocks,
    /// The numbers its parts have for links, by those of the originals.
    links: Numbers,
}

/// What a book is to know of the package its copied sheets were put into.
#[derive(Debug, Default)]
pub(crate) struct Settled {
    sheets: Vec<Graft>,
    /// PivotTables by their sheets and names, with their parts and those of
    /// their caches.
    pivots: Vec<(SheetId, String, String, Option<String>)>,
    /// Links those parts read and the book has not.
    links: Vec<ExternalBook>,
}

impl Settled {
    pub fn is_empty(&self) -> bool {
        self.sheets.is_empty() && self.pivots.is_empty()
    }

    pub fn has_sheet(&self, sheet: SheetId) -> bool {
        self.sheets.iter().any(|s| s.sheet == sheet)
    }

    /// Tells `book`, or another view of it.
    pub fn tell(&self, book: &mut Book) {
        book.add_links(&self.links);
        for graft in &self.sheets {
            let drawings = graft.drawings.clone();
            let numbered = |xml: &str| with_blocks(xml, &graft.blocks);
            let relinked = |xml: &str| with_links(xml, &graft.links);
            book.settle_sheet(
                graft.sheet,
                graft.file_sheet,
                drawings,
                &numbered,
                &relinked,
            );
        }
        for (sheet, name, part, cache) in &self.pivots {
            let mut pivots = book.pivot_tables().iter();
            if let Some(index) = pivots.position(|p| p.sheet == *sheet && p.name == *name) {
                book.settle_pivot_part(index, part.clone(), cache.clone());
            }
        }
    }
}

/// Whether a sheet of `book` has its part from the file it is saved into.
pub(crate) fn from_own_file(book: &Book) -> bool {
    let own = |s: &SheetId| matches!(book.sheet_origin(*s), Some(SheetOrigin::Own(_)));
    book.sheet_ids().iter().any(own)
}

/// Whether a sheet of `book` has its part from another workbook, and the
/// file it is saved into none for it yet.
pub(crate) fn from_another(book: &Book) -> bool {
    let far = |s: &SheetId| {
        book.file_sheet_id(*s).is_none()
            && matches!(book.sheet_origin(*s), Some(SheetOrigin::Carried(_)))
    };
    book.sheet_ids().iter().any(far)
}

/// `original` with parts for the sheets of `book` that are copies, and what
/// the book is to know of them. `converted` says that the package was made
/// of a file of another kind, which numbers parts anew at each reading.
pub(crate) fn apply(
    original: Vec<u8>,
    book: &Book,
    converted: bool,
) -> Result<(Vec<u8>, Settled), Error> {
    let mut settled = Settled::default();
    let mut zip = ZipArchive::new(Cursor::new(&original[..])).map_err(zip_error)?;
    let workbook = Doc::parse(&required(&mut zip, WORKBOOK)?).ok_or_else(|| malformed(WORKBOOK))?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let entries = sheet_entries(&workbook, &rels);
    let in_file: HashMap<u32, String> = (entries.iter())
        .map(|e| (e.sheet_id, e.part.clone()))
        .collect();
    let there = |id: &u32| in_file.contains_key(id) && !book.is_file_sheet_gone(*id);
    find_pivots(&mut zip, book, &in_file, converted, &mut settled);

    let copies: Vec<(SheetId, &SheetOrigin)> = (book.sheet_ids().into_iter())
        .filter(|s| !book.file_sheet_id(*s).is_some_and(|id| there(&id)))
        .filter_map(|s| Some((s, book.sheet_origin(s)?)))
        .filter(|(_, origin)| match origin {
            SheetOrigin::Own(id) => there(id),
            SheetOrigin::Carried(_) => true,
        })
        .collect();
    if copies.is_empty() {
        return Ok((original, settled));
    }
    let types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
        .ok_or_else(|| malformed(CONTENT_TYPES))?;
    let names = entry_names(&mut zip)?;
    let taken_ids = entries.iter().map(|e| e.sheet_id);
    let next_sheet = taken_ids.chain(book.file_sheets()).max().unwrap_or(0) + 1;
    let mut to = Target {
        taken: names.iter().cloned().collect(),
        names,
        zip,
        workbook,
        rels,
        types,
        replaced: HashMap::new(),
        added: Vec::new(),
        media: None,
        blocks: None,
        next_sheet,
        links: (book.external_books().iter())
            .map(|b| b.path.clone())
            .collect(),
        new_links: Vec::new(),
    };
    // The packages of other workbooks, by where they are.
    let mut far: HashMap<*const u8, Shift> = HashMap::new();
    for (sheet, origin) in copies {
        let tables = book.origin_tables(sheet);
        let (id, bytes, drawings) = match origin {
            SheetOrigin::Own(id) => (*id, &original[..], book.drawing_parts(*id).cloned()),
            SheetOrigin::Carried(c) => (c.sheet, &c.package[..], c.drawings.clone()),
        };
        let is_far = matches!(origin, SheetOrigin::Carried(_));
        let shift = match is_far {
            true => Some(far.entry(bytes.as_ptr()).or_default()),
            false => None,
        };
        let Some(mut from) = Origin::open(bytes, tables, shift)? else {
            continue;
        };
        let first = to.added.len();
        let Some((file_sheet, parts, blocks)) = to.graft(&mut from, id)? else {
            continue;
        };
        let links = match origin {
            SheetOrigin::Own(_) => Numbers::new(),
            SheetOrigin::Carried(c) => to.relink(&mut from, &c.links, first)?,
        };
        settled.sheets.push(Graft {
            sheet,
            file_sheet,
            drawings,
            blocks,
            links,
        });
        for pivot in book.pivot_tables().iter().filter(|p| p.sheet == sheet) {
            let Some(part) = pivot.copied_from.as_ref().and_then(|p| parts.get(p)) else {
                continue;
            };
            let cache = to.cache_of(part);
            settled
                .pivots
                .push((sheet, pivot.name.clone(), part.clone(), cache));
        }
    }
    settled.links = std::mem::take(&mut to.new_links);
    Ok((to.finish()?, settled))
}

/// Finds the parts of PivotTables in a package whose parts have other names
/// than the ones they were read from.
fn find_pivots(
    zip: &mut Zip<'_>,
    book: &Book,
    in_file: &HashMap<u32, String>,
    converted: bool,
    settled: &mut Settled,
) {
    for sheet in book.sheet_ids() {
        let of_sheet = |p: &&zcel_core::PivotTable| p.sheet == sheet && p.part.is_some();
        let pivots: Vec<_> = book.pivot_tables().iter().filter(of_sheet).collect();
        let Some(part) = (book.file_sheet_id(sheet)).and_then(|id| in_file.get(&id)) else {
            continue;
        };
        if pivots.is_empty() {
            continue;
        }
        let rels = text(zip, &rels_part(part)).and_then(|x| Rels::parse(&x));
        let mut there: Vec<(String, String)> = Vec::new();
        for rel in rels.iter().flat_map(Rels::all) {
            if rel.kind.ends_with("/pivotTable") && !rel.external {
                let part = rel.part(dir_of(part));
                let doc = text(zip, &part).and_then(|x| Doc::parse(&x));
                let name = doc.and_then(|d| d.root.get("name"));
                there.push((part, name.unwrap_or_default()));
            }
        }
        for pivot in pivots {
            let listed = there.iter().any(|(p, _)| Some(p) == pivot.part.as_ref());
            if listed && !converted {
                continue;
            }
            let mut called = there.iter().filter(|(_, n)| *n == pivot.name);
            let (Some((part, _)), None) = (called.next(), called.next()) else {
                continue;
            };
            // One given other data has no cache of the file's.
            let cache = pivot.cache_part.as_ref();
            let cache = cache.and_then(|_| super::pivots::pivot_cache_of(zip, part));
            if (Some(part), &cache) != (pivot.part.as_ref(), &pivot.cache_part) {
                let name = pivot.name.clone();
                settled.pivots.push((sheet, name, part.clone(), cache));
            }
        }
    }
}

/// The checksum and the length of what an entry holds, by which images that
/// may be the same are found without reading all of them.
type Sum = (u32, u64);

fn sum_of(zip: &mut Zip<'_>, name: &str) -> Option<Sum> {
    let at = zip.index_for_name(name)?;
    let entry = zip.by_index_raw(at).ok()?;
    Some((entry.crc32(), entry.size()))
}

/// What of another package was put into the target before, for the sheets
/// that come after it.
#[derive(Default)]
struct Shift {
    /// By how much its differential formats' numbers went up.
    dxfs: Option<u32>,
    /// Its shared parts (images, caches) by their names there and here.
    parts: HashMap<String, String>,
    /// The caches begun: one that names itself, or another that names it,
    /// comes without that.
    begun: HashSet<String>,
    /// The numbers its caches have in the workbook here, by their parts here.
    caches: HashMap<String, u32>,
    /// The places its links to other programs have here, by those there.
    links: HashMap<usize, usize>,
}

/// The package a sheet is copied from.
struct Origin<'a, 'b> {
    zip: Zip<'a>,
    types: Types,
    sheets: HashMap<u32, (String, String)>,
    /// The numbers the tables of the sheet have on its copy.
    tables: &'b [(u32, u32)],
    /// For another workbook's.
    shift: Option<&'b mut Shift>,
}

impl<'a, 'b> Origin<'a, 'b> {
    fn open(
        bytes: &'a [u8],
        tables: &'b [(u32, u32)],
        shift: Option<&'b mut Shift>,
    ) -> Result<Option<Self>, Error> {
        let mut zip = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
        let parse = |xml: Option<String>| xml.and_then(|x| Doc::parse(&x));
        let workbook = parse(text(&mut zip, WORKBOOK));
        let rels = text(&mut zip, WORKBOOK_RELS).and_then(|x| Rels::parse(&x));
        let types = text(&mut zip, CONTENT_TYPES).and_then(|x| Types::parse(&x));
        let (Some(workbook), Some(rels), Some(types)) = (workbook, rels, types) else {
            return Ok(None);
        };
        let sheets = sheet_entries(&workbook, &rels).into_iter();
        let sheets = sheets.filter(|s| !s.kind.ends_with("/dialogsheet"));
        Ok(Some(Self {
            sheets: sheets.map(|s| (s.sheet_id, (s.part, s.kind))).collect(),
            zip,
            types,
            tables,
            shift,
        }))
    }
}

/// The package copies are put into.
struct Target<'a> {
    zip: Zip<'a>,
    names: Vec<String>,
    workbook: Doc,
    rels: Rels,
    types: Types,
    /// The names of its parts, and of those added.
    taken: HashSet<String>,
    replaced: HashMap<String, Vec<u8>>,
    added: Vec<(String, Vec<u8>)>,
    /// Its images, by what they hold, once one from another package is
    /// looked for.
    media: Option<HashMap<Sum, Vec<String>>>,
    next_sheet: u32,
    /// The blocks of shape numbers its legacy drawings claim, once one is
    /// copied.
    blocks: Option<HashSet<u32>>,
    /// Where the links lead, in the order the book numbers them, and those
    /// of them it does not know yet.
    links: Vec<String>,
    new_links: Vec<ExternalBook>,
}

impl Target<'_> {
    fn text(&mut self, name: &str) -> Option<String> {
        let done = self.replaced.get(name);
        let added = || (self.added.iter().find(|(n, _)| n == name)).map(|(_, b)| b);
        match done.or_else(added) {
            Some(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
            None => text(&mut self.zip, name),
        }
    }

    /// Writes a part the package has, or adds one.
    fn put(&mut self, name: &str, xml: String) {
        let bytes = xml.into_bytes();
        if let Some(added) = self.added.iter_mut().find(|(n, _)| n == name) {
            added.1 = bytes;
        } else if self.names.iter().any(|n| n == name) {
            self.replaced.insert(name.to_owned(), bytes);
        } else {
            self.taken.insert(name.to_owned());
            self.added.push((name.to_owned(), bytes));
        }
    }

    fn finish(mut self) -> Result<Vec<u8>, Error> {
        for (name, xml) in [
            (WORKBOOK, self.workbook.to_xml()),
            (WORKBOOK_RELS, self.rels.to_xml()),
            (CONTENT_TYPES, self.types.to_xml()),
        ] {
            self.replaced.insert(name.to_owned(), xml.into_bytes());
        }
        rewrite_zip(&mut self.zip, self.replaced, &HashSet::new(), self.added)
    }

    /// The part of the cache of the PivotTable in `part`.
    fn cache_of(&mut self, part: &str) -> Option<String> {
        let rels = Rels::parse(&self.text(&rels_part(part))?)?;
        let mut all = rels.all().into_iter();
        let cache = all.find(|r| r.kind.ends_with("/pivotCacheDefinition"))?;
        Some(cache.part(dir_of(part)))
    }

    /// Puts in a copy of the sheet `id` of `from`. Returns its number, the
    /// names of the parts copied by those of the originals, and the blocks
    /// its shapes are numbered in.
    fn graft(
        &mut self,
        from: &mut Origin<'_, '_>,
        id: u32,
    ) -> Result<Option<(u32, Copied, Blocks)>, Error> {
        let Some((part, kind)) = from.sheets.get(&id).cloned() else {
            return Ok(None);
        };
        // Its own formats come before the first that uses them.
        self.bring_formats(from)?;
        let mut copied = HashMap::new();
        let first = self.added.len();
        let Some(name) = self.copy(from, &part, &mut copied, 0)? else {
            return Ok(None);
        };
        let blocks = self.number_apart(first);
        let number = self.next_sheet;
        self.next_sheet += 1;
        let rid = self.rels.fresh_id();
        self.rels.add(&rid, &kind, &relative("xl", &name));
        let mut tag = Tag {
            name: "sheet".to_owned(),
            attrs: Vec::new(),
        };
        // As the other elements have the prefixes.
        let sheets = self.workbook.children.iter_mut();
        let Some(sheets) = sheets.into_iter().find(|c| local(&c.name) == "sheets") else {
            return Ok(None);
        };
        let first = children(&sheets.xml)
            .first()
            .and_then(|c| Tag::parse(&c.xml));
        let mut key = "r:id".to_owned();
        if let Some(first) = first {
            tag.name.clone_from(&first.name);
            if let Some((k, _)) = first.attrs.iter().find(|(k, _)| k.ends_with(":id")) {
                key.clone_from(k);
            }
        }
        // The save gives it the name it has.
        tag.set("name", format!("zcel copy {number}"));
        tag.set("sheetId", number.to_string());
        tag.set(&key, rid);
        let Some((list, inner)) = split_element(&sheets.xml) else {
            return Ok(None);
        };
        sheets.xml = list.to_xml(&format!("{inner}{}", tag.to_xml("")));
        Ok(Some((number, copied, blocks)))
    }

    /// Has the parts added from `first` on read the links of this workbook,
    /// not those of `from`, whose links lead to `paths`. A link to another
    /// program, as a linked object has one, comes along.
    fn relink(
        &mut self,
        from: &mut Origin<'_, '_>,
        paths: &[String],
        first: usize,
    ) -> Result<Numbers, Error> {
        let mut called: HashSet<String> = HashSet::new();
        for (name, bytes) in &self.added[first..] {
            if !numbers::is_xml(name) {
                continue;
            }
            let xml = String::from_utf8_lossy(bytes);
            // The book writes the cells' own formulas.
            let cells = xml.find("<sheetData>").zip(xml.find("</sheetData>"));
            match cells.filter(|(from, to)| from < to) {
                Some((from, to)) => {
                    called.extend(numbers::named_in(&xml[..from]));
                    called.extend(numbers::named_in(&xml[to..]));
                }
                None => called.extend(numbers::named_in(&xml)),
            }
        }
        let mut called: Vec<(usize, String)> = (called.into_iter())
            .filter_map(|c| Some((numbers::place(&c)?, c)))
            .collect();
        called.sort_unstable();
        let mut new = Numbers::new();
        for (place, name) in called {
            let path = paths.get(place).map_or("", String::as_str);
            let there = match path.is_empty() {
                true => self.bring_link(from, place)?,
                false => {
                    let known = (self.links.iter()).position(|p| p.eq_ignore_ascii_case(path));
                    Some(known.unwrap_or_else(|| {
                        self.new_links.push(ExternalBook::at(path));
                        self.links.push(path.to_owned());
                        self.links.len() - 1
                    }))
                }
            };
            if let Some(there) = there {
                new.insert(name, (there + 1).to_string());
            }
        }
        if !new.is_empty() {
            for (name, bytes) in &mut self.added[first..] {
                if numbers::is_xml(name)
                    && let Some(xml) = with_links(&String::from_utf8_lossy(bytes), &new)
                {
                    *bytes = xml.into_bytes();
                }
            }
        }
        Ok(new)
    }

    /// Puts in the link at `place` of `from`, and gives its place here.
    fn bring_link(
        &mut self,
        from: &mut Origin<'_, '_>,
        place: usize,
    ) -> Result<Option<usize>, Error> {
        let Some(shift) = from.shift.as_ref() else {
            return Ok(None);
        };
        if let Some(there) = shift.links.get(&place) {
            return Ok(Some(*there));
        }
        let parse = |xml: Option<String>| xml.and_then(|x| Doc::parse(&x));
        let workbook = parse(text(&mut from.zip, WORKBOOK));
        let rels = text(&mut from.zip, WORKBOOK_RELS).and_then(|x| Rels::parse(&x));
        let (Some(workbook), Some(rels)) = (workbook, rels) else {
            return Ok(None);
        };
        let parts = links::link_parts(&workbook, &rels);
        let Some(part) = parts.into_iter().nth(place).flatten() else {
            return Ok(None);
        };
        let Some(name) = self.copy(from, &part, &mut HashMap::new(), 1)? else {
            return Ok(None);
        };
        let rid = self.rels.fresh_id();
        self.rels.add(&rid, links::LINK_REL, &relative("xl", &name));
        let list = self.workbook.child("externalReferences");
        let all = list.map_or_else(Vec::new, |c| children(&c.xml));
        let mut inner: String = all.iter().map(|c| c.xml.as_str()).collect();
        inner.push_str(&format!(
            r#"<externalReference xmlns:r="{}" r:id="{rid}"/>"#,
            links::OFFICE_RELS
        ));
        let open = list.and_then(|c| Some(split_element(&c.xml)?.0));
        let xml = match open {
            Some(open) => open.to_xml(&inner),
            None => format!("<externalReferences>{inner}</externalReferences>"),
        };
        links::put_child(&mut self.workbook, "externalReferences", vec![xml]);
        self.new_links.push(ExternalBook {
            part: Some(all.len() + 1),
            ..ExternalBook::default()
        });
        self.links.push(String::new());
        let there = self.links.len() - 1;
        if let Some(shift) = from.shift.as_mut() {
            shift.links.insert(place, there);
        }
        Ok(Some(there))
    }

    /// Numbers the shapes of the parts added from `first` on in blocks of
    /// their own: Excel shows a control twice whose number another sheet's
    /// could have.
    fn number_apart(&mut self, first: usize) -> Blocks {
        let is_vml = |name: &str| name.ends_with(".vml");
        let mut old: Vec<u32> = (self.added[first..].iter())
            .filter(|(name, _)| is_vml(name))
            .flat_map(|(_, bytes)| super::controls::blocks_of(&String::from_utf8_lossy(bytes)))
            .filter(|b| *b < super::controls::MOST_BLOCKS)
            .collect();
        old.sort_unstable();
        old.dedup();
        if old.is_empty() {
            return Blocks::new();
        }
        let mut used = match self.blocks.take() {
            Some(used) => used,
            None => {
                let there: Vec<String> =
                    (self.names.iter()).filter(|n| is_vml(n)).cloned().collect();
                let all = there.iter().filter_map(|n| text(&mut self.zip, n));
                all.flat_map(|xml| super::controls::blocks_of(&xml))
                    .filter(|b| *b < super::controls::MOST_BLOCKS)
                    .collect()
            }
        };
        let mut blocks = Blocks::new();
        for block in old {
            let new = zcel_core::free_number(used.iter().copied());
            used.insert(new);
            blocks.insert(block, new);
        }
        self.blocks = Some(used);
        for (name, bytes) in &mut self.added[first..] {
            let numbered = is_vml(name)
                || name.ends_with(".xml")
                    && ["xl/drawings", "xl/worksheets"].contains(&dir_of(name));
            if numbered && let Some(new) = with_blocks(&String::from_utf8_lossy(bytes), &blocks) {
                *bytes = new.into_bytes();
            }
        }
        blocks
    }

    /// Copies `part` with what it names in turn; `None` for one that has no
    /// place on a copy.
    fn copy(
        &mut self,
        from: &mut Origin<'_, '_>,
        part: &str,
        copied: &mut Copied,
        deep: usize,
    ) -> Result<Option<String>, Error> {
        if let Some(name) = copied.get(part) {
            return Ok(Some(name.clone()));
        }
        if deep > MOST_DEEP {
            return Ok(None);
        }
        let content_type = from.types.type_of(part);
        // A damaged file may name what it has not, or what cannot be read:
        // the copy does without, as the sheet itself does.
        let (mut xml, mut other) = match part.ends_with(".xml") {
            true => (text(&mut from.zip, part), None),
            false => (None, bytes_of(&mut from.zip, part).ok()),
        };
        if xml.is_none() && other.is_none() {
            return Ok(None);
        }
        let is_table = (content_type.as_deref()).is_some_and(|t| t.ends_with(".table+xml"));
        if let Some(xml) = xml.as_mut().filter(|_| is_table) {
            match with_table_number(xml, from.tables) {
                Some(new) => *xml = new,
                None => return Ok(None),
            }
        }
        let name = fresh_part(part, &self.taken);
        self.taken.insert(name.clone());
        copied.insert(part.to_owned(), name.clone());

        let mut cache = None;
        let rels_name = rels_part(part);
        let rels = text(&mut from.zip, &rels_name).and_then(|x| Rels::parse(&x));
        let mut there: HashSet<String> = HashSet::new();
        if let Some(mut rels) = rels {
            let mut gone: Vec<String> = Vec::new();
            for child in rels.children_mut() {
                let Some((mut tag, inner)) = split_element(&child.xml) else {
                    continue;
                };
                let (Some(target), Some(kind)) = (tag.get("Target"), tag.get("Type")) else {
                    continue;
                };
                if tag.get("TargetMode").as_deref() == Some("External") || target.starts_with('#') {
                    continue;
                }
                let to = super::resolve(dir_of(part), &target);
                let new = if ["/slicer", "/timeline", "/tableSingleCells"]
                    .iter()
                    .any(|k| kind.ends_with(k))
                {
                    None
                } else if kind.ends_with("/pivotCacheDefinition") {
                    self.bring_cache(from, &to)?
                } else if to.starts_with("xl/media/") {
                    self.bring_image(from, &to)?
                } else if from.sheets.values().any(|(p, _)| *p == to) || to == WORKBOOK {
                    from.shift.is_none().then(|| to.clone())
                } else {
                    self.copy(from, &to, copied, deep + 1)?
                };
                match new {
                    Some(new) => {
                        let ids = from.shift.as_ref().map(|s| &s.caches);
                        cache = ids.and_then(|c| c.get(&new).copied()).or(cache);
                        tag.set("Target", super::escape(&relative(dir_of(&name), &new)));
                        child.xml = tag.to_xml(inner);
                    }
                    None => gone.extend(tag.get("Id")),
                }
            }
            rels.remove(|r| gone.contains(&r.id));
            there.extend(rels.all().into_iter().map(|r| r.id));
            let rels_name = rels_part(&name);
            self.taken.insert(rels_name.clone());
            self.added.push((rels_name, rels.to_xml().into_bytes()));
        }
        let bytes = match xml {
            Some(mut xml) => {
                if deep == 0 {
                    xml = sheet_of_its_own(&xml, from.shift.is_some(), &there).unwrap_or(xml);
                }
                if let Some(id) = cache.filter(|_| part.starts_with("xl/pivotTables/"))
                    && let Some(mut doc) = Doc::parse(&xml)
                {
                    doc.root.set("cacheId", id.to_string());
                    xml = doc.to_xml();
                }
                if part.starts_with("xl/queryTables/") {
                    xml = self.bring_connection(from, &xml)?;
                }
                if let Some(by) = from.shift.as_ref().and_then(|s| s.dxfs) {
                    xml = for_each_dxf_id(&xml, |n| n.checked_add(by));
                }
                xml.into_bytes()
            }
            None => {
                let bytes = other.take().unwrap_or_default();
                let picture = |name: &str| local(name) == "imagedata";
                match part.ends_with(".vml") {
                    true => {
                        let xml = String::from_utf8_lossy(&bytes);
                        without_ids(&xml, ":relid=\"", &there, picture).into_bytes()
                    }
                    false => bytes,
                }
            }
        };
        self.type_like(&name, content_type.as_deref());
        self.added.push((name.clone(), bytes));
        Ok(Some(name))
    }

    fn type_like(&mut self, name: &str, content_type: Option<&str>) {
        if let Some(content_type) = content_type
            && self.types.type_of(name).as_deref() != Some(content_type)
        {
            self.types.add_override(name, content_type);
        }
    }

    /// An image, which copies share.
    fn bring_image(
        &mut self,
        from: &mut Origin<'_, '_>,
        part: &str,
    ) -> Result<Option<String>, Error> {
        let Some(shift) = from.shift.as_mut() else {
            return Ok(Some(part.to_owned()));
        };
        if let Some(name) = shift.parts.get(part) {
            return Ok(Some(name.clone()));
        }
        let sum = sum_of(&mut from.zip, part);
        let (Some(sum), Ok(bytes)) = (sum, bytes_of(&mut from.zip, part)) else {
            return Ok(None);
        };
        let zip = &mut self.zip;
        let names = &self.names;
        let media = self.media.get_or_insert_with(|| {
            let mut media: HashMap<Sum, Vec<String>> = HashMap::new();
            for name in names.iter().filter(|n| n.starts_with("xl/media/")) {
                if let Some(sum) = sum_of(zip, name) {
                    media.entry(sum).or_default().push(name.clone());
                }
            }
            media
        });
        let alike = media.entry(sum).or_default();
        let added = &self.added;
        let there = alike.iter().find(|name| {
            let new = added.iter().find(|(n, _)| n == *name);
            match new {
                Some((_, there)) => *there == bytes,
                None => bytes_of(zip, name).is_ok_and(|there| there == bytes),
            }
        });
        let name = match there {
            Some(name) => name.clone(),
            None => {
                let name = match is_taken(&self.taken, part) {
                    true => fresh_part(part, &self.taken),
                    false => part.to_owned(),
                };
                alike.push(name.clone());
                self.taken.insert(name.clone());
                self.added.push((name.clone(), bytes));
                let content_type = from.types.type_of(part);
                self.type_like(&name, content_type.as_deref());
                name
            }
        };
        shift.parts.insert(part.to_owned(), name.clone());
        Ok(Some(name))
    }

    /// The cache of a PivotTable, which copies in the workbook share. That of
    /// another workbook comes along once with its records.
    fn bring_cache(
        &mut self,
        from: &mut Origin<'_, '_>,
        part: &str,
    ) -> Result<Option<String>, Error> {
        let Some(shift) = from.shift.as_mut() else {
            return Ok(Some(part.to_owned()));
        };
        if let Some(name) = shift.parts.get(part) {
            return Ok(Some(name.clone()));
        }
        if !shift.begun.insert(part.to_owned()) {
            return Ok(None);
        }
        let Some(name) = self.copy(from, part, &mut HashMap::new(), 1)? else {
            return Ok(None);
        };
        let list = self.workbook.child("pivotCaches").map(|c| c.xml.clone());
        let list = list.unwrap_or_else(|| "<pivotCaches></pivotCaches>".to_owned());
        let used = children(&list).into_iter();
        let used = used.filter_map(|c| Tag::parse(&c.xml)?.get("cacheId")?.parse::<u32>().ok());
        let id = used.max().unwrap_or(0) + 1;
        if let Some(shift) = from.shift.as_mut() {
            shift.parts.insert(part.to_owned(), name.clone());
            shift.caches.insert(name.clone(), id);
        }
        let rid = self.rels.fresh_id();
        self.rels
            .add(&rid, super::pivots::CACHE_REL, &relative("xl", &name));
        let (tag, inner) = split_element(&list).ok_or_else(|| malformed(WORKBOOK))?;
        let r_ns = super::pivots::R_NS;
        let new = format!(r#"<pivotCache cacheId="{id}" xmlns:r="{r_ns}" r:id="{rid}"/>"#);
        let list = tag.to_xml(&format!("{inner}{new}"));
        set_child(&mut self.workbook, "pivotCaches", list, WORKBOOK_ORDER);
        Ok(Some(name))
    }

    /// The query table `xml` with a connection of its own, as Excel's copy
    /// has it.
    fn bring_connection(&mut self, from: &mut Origin<'_, '_>, xml: &str) -> Result<String, Error> {
        let Some(mut query) = Doc::parse(xml) else {
            return Ok(xml.to_owned());
        };
        let Some(id) = query.root.get("connectionId") else {
            return Ok(xml.to_owned());
        };
        let list = match from.shift.is_some() {
            true => text(&mut from.zip, CONNECTIONS),
            false => self.text(CONNECTIONS),
        };
        let list = list.and_then(|x| Doc::parse(&x));
        let found = list.as_ref().and_then(|list| {
            let mut all = list.children_named("connection");
            all.find(|c| Tag::parse(&c.xml).and_then(|t| t.get("id")).as_ref() == Some(&id))
        });
        let Some((mut tag, inner)) = found.and_then(|c| split_element(&c.xml)) else {
            return Ok(xml.to_owned());
        };
        let own = self.text(CONNECTIONS).and_then(|x| Doc::parse(&x));
        let mut own = match own {
            Some(own) => own,
            None => {
                let list = list.as_ref().expect("the connection is in it");
                let rid = self.rels.fresh_id();
                self.rels.add(&rid, CONNECTIONS_REL, "connections.xml");
                self.types.add_override(CONNECTIONS, CONNECTIONS_TYPE);
                Doc {
                    prolog: list.prolog.clone(),
                    root: list.root.clone(),
                    children: Vec::new(),
                }
            }
        };
        let there: Vec<Tag> = (own.children_named("connection"))
            .filter_map(|c| Tag::parse(&c.xml))
            .collect();
        let ids = there.iter().filter_map(|t| t.get("id")?.parse().ok());
        let number = zcel_core::free_number(ids);
        tag.set("id", number.to_string());
        for key in ["uid", "xr16:uid"] {
            tag.remove(key);
        }
        if let Some(name) = tag.get("name") {
            let free = |n: &String| {
                let mut names = there.iter().filter_map(|t| t.get("name"));
                !names.any(|o| o.to_lowercase() == n.to_lowercase())
            };
            let name = (std::iter::once(name.clone()))
                .chain((1..).map(|n| format!("{name}{n}")))
                .find(free)
                .expect("some number is free");
            tag.set("name", super::escape(&name));
        }
        own.children.push(Child {
            name: tag.name.clone(),
            xml: tag.to_xml(inner),
        });
        super::add_namespaces(&mut own.root, &list.as_ref().expect("read").root);
        self.put(CONNECTIONS, own.to_xml());
        query.root.set("connectionId", number.to_string());
        Ok(query.to_xml())
    }

    /// Puts the differential formats of another workbook after this one's.
    fn bring_formats(&mut self, from: &mut Origin<'_, '_>) -> Result<(), Error> {
        let Some(shift) = from.shift.as_mut().filter(|s| s.dxfs.is_none()) else {
            return Ok(());
        };
        let formats = |doc: &Doc| match doc.child("dxfs") {
            Some(list) => children(&list.xml).into_iter().map(|c| c.xml).collect(),
            None => Vec::new(),
        };
        let theirs = text(&mut from.zip, STYLES).and_then(|x| Doc::parse(&x));
        let theirs: Vec<String> = theirs.as_ref().map(formats).unwrap_or_default();
        let own = self.text(STYLES).and_then(|x| Doc::parse(&x));
        let mut own = match own {
            Some(own) => own,
            // A file may do without.
            None => {
                let bytes = empty()?;
                let mut zip = ZipArchive::new(Cursor::new(&bytes[..])).map_err(zip_error)?;
                let plain = required(&mut zip, STYLES)?;
                if !self.rels.all().iter().any(|r| r.kind == STYLES_REL) {
                    let rid = self.rels.fresh_id();
                    self.rels.add(&rid, STYLES_REL, "styles.xml");
                }
                self.type_like(STYLES, Some(STYLES_TYPE));
                Doc::parse(&plain).ok_or_else(|| malformed(STYLES))?
            }
        };
        let mut all: Vec<String> = formats(&own);
        shift.dxfs = Some(all.len() as u32);
        if theirs.is_empty() {
            self.put(STYLES, own.to_xml());
            return Ok(());
        }
        all.extend(theirs);
        let list = format!(r#"<dxfs count="{}">{}</dxfs>"#, all.len(), all.concat());
        set_child(&mut own, "dxfs", list, STYLES_ORDER);
        self.put(STYLES, own.to_xml());
        Ok(())
    }
}

/// `xml` with links called by other numbers; `None` if it names none of them.
fn with_links(xml: &str, new: &Numbers) -> Option<String> {
    if new.is_empty() {
        return None;
    }
    numbers::mapped(xml, &|called| new.get(called).cloned())
}

/// `xml`, of a sheet, its drawing or its legacy drawing, with the numbers of
/// shapes in other blocks; `None` if it has none in them.
fn with_blocks(xml: &str, blocks: &Blocks) -> Option<String> {
    let new_of = |n: u32| Some(blocks.get(&(n / 1024))? * 1024 + n % 1024);
    let (shape, cell, drawn) = ("_x0000_s", " shapeId=\"", "cNvPr ");
    let digits = |at: usize| {
        let rest = &xml[at..];
        let end = rest.find(|c: char| !c.is_ascii_digit());
        &rest[..end.unwrap_or(rest.len())]
    };
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut stands: HashSet<u32> = HashSet::new();
    for key in [shape, cell] {
        for (at, _) in xml.match_indices(key) {
            let at = at + key.len();
            let old = digits(at);
            let Ok(number) = old.parse::<u32>() else {
                continue;
            };
            if let Some(new) = new_of(number) {
                stands.insert(number);
                edits.push((at, old.len(), new.to_string()));
            }
        }
    }
    // The stand-ins of controls and objects have the numbers of the shapes.
    for (at, _) in xml.match_indices(drawn) {
        let end = xml[at..].find('>').map_or(xml.len(), |e| at + e);
        let Some(id) = xml[at..end].find(" id=\"").map(|i| at + i + 5) else {
            continue;
        };
        let old = digits(id);
        if let Ok(number) = old.parse::<u32>()
            && stands.contains(&number)
            && let Some(new) = new_of(number)
        {
            edits.push((id, old.len(), new.to_string()));
        }
    }
    for (at, _) in xml.match_indices("idmap") {
        let Some(from) = xml[at..].find("data=\"").map(|i| at + i + 6) else {
            continue;
        };
        let len = xml[from..].find('"')?;
        let of = |b: &str| match b.trim().parse::<u32>().ok().and_then(|b| blocks.get(&b)) {
            Some(new) => new.to_string(),
            None => b.to_owned(),
        };
        let all: Vec<String> = xml[from..from + len].split(',').map(of).collect();
        edits.push((from, len, all.join(",")));
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_unstable();
    let mut out = String::with_capacity(xml.len() + 16);
    let mut done = 0;
    for (at, len, new) in edits {
        out.push_str(&xml[done..at]);
        out.push_str(&new);
        done = at + len;
    }
    out.push_str(&xml[done..]);
    Some(out)
}

/// Puts `xml` in place of the child of that name, or where one goes.
fn set_child(doc: &mut Doc, name: &str, xml: String, order: &[&str]) {
    let replace = [(name, vec![xml])].into_iter().collect();
    let children = merge_children(&doc.children, &replace, order);
    let named = |xml: String| Child {
        name: Tag::parse(&xml).map(|t| t.name).unwrap_or_default(),
        xml,
    };
    doc.children = children.into_iter().map(named).collect();
}

/// A table's part with the number it has on the copy; `None` for one the
/// copy has not, and for one of mapped XML.
fn with_table_number(xml: &str, tables: &[(u32, u32)]) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    if doc.root.get("tableType").as_deref() == Some("xml") {
        return None;
    }
    let id: u32 = doc.root.get("id")?.parse().ok()?;
    let (_, new) = tables.iter().find(|(old, _)| *old == id)?;
    doc.root.set("id", new.to_string());
    doc.root.remove("xr:uid");
    Some(doc.to_xml())
}

/// A sheet's part without what names that sheet alone. `far` for one that
/// goes to another workbook, which has other views. What names a part by a
/// relationship that is not `there` stays out too: Excel opens no file that
/// has such.
fn sheet_of_its_own(xml: &str, far: bool, there: &HashSet<String>) -> Option<String> {
    let mut doc = Doc::parse(xml)?;
    doc.root.remove("xr:uid");
    doc.children
        .retain(|c| !(far && local(&c.name) == "customSheetViews"));
    for child in &mut doc.children {
        match local(&child.name) {
            "pageSetup" => child.xml = without_ids(&child.xml, ":id=\"", there, |_| true),
            // Lists of them may stand in one for newer versions.
            "drawing" | "legacyDrawing" | "legacyDrawingHF" | "picture" | "oleObjects"
            | "controls" | "AlternateContent" => {
                // One whose picture alone is missing stays.
                let looks = |name: &str| matches!(local(name), "objectPr" | "controlPr");
                let xml = without_ids(&child.xml, ":id=\"", there, looks);
                child.xml = without_gone(&xml, there).unwrap_or_default();
            }
            "sheetPr" => {
                let (mut tag, inner) = split_element(&child.xml)?;
                tag.remove("codeName");
                child.xml = tag.to_xml(inner);
            }
            "extLst" => {
                let (tag, _) = split_element(&child.xml)?;
                let all = children(&child.xml).into_iter().map(|c| c.xml);
                let lists = |x: &String| x.contains("slicerList") || x.contains("timelineRefs");
                let kept: String = all.filter(|x| !lists(x)).collect();
                child.xml = match kept.is_empty() {
                    true => String::new(),
                    false => tag.to_xml(&kept),
                };
            }
            _ => {}
        }
    }
    doc.children.retain(|c| !c.xml.is_empty());
    Some(doc.to_xml())
}

/// The ids of relationships that attributes ending in `key` hold in `xml`,
/// with where each begins.
fn ids_in<'a>(xml: &'a str, key: &'a str) -> impl Iterator<Item = (usize, &'a str)> {
    xml.match_indices(key).filter_map(move |(at, _)| {
        let from = at + key.len();
        let len = xml[from..].find('"')?;
        Some((from, &xml[from..from + len]))
    })
}

/// `xml` without the attributes ending in `key` whose relationship is not
/// `there`, in the elements `of` picks by name.
pub(super) fn without_ids(
    xml: &str,
    key: &str,
    there: &HashSet<String>,
    of: impl Fn(&str) -> bool,
) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut done = 0;
    for (from, id) in ids_in(xml, key).filter(|(_, id)| !there.contains(*id)) {
        let before = &xml[..from];
        let element = before.rfind('<').map_or("", |i| &before[i + 1..]);
        let name = element.split(char::is_whitespace).next().unwrap_or("");
        let Some(start) = before.rfind(char::is_whitespace) else {
            continue;
        };
        if start >= done && of(name) {
            out.push_str(&xml[done..start]);
            done = from + id.len() + 1;
        }
    }
    out.push_str(&xml[done..]);
    out
}

/// The element `xml` without those in it that name a relationship that is
/// not `there`; `None` if it does, or if nothing is left in it for that.
fn without_gone(xml: &str, there: &HashSet<String>) -> Option<String> {
    let names_gone = |xml: &str| ids_in(xml, ":id=\"").any(|(_, id)| !there.contains(id));
    if !names_gone(xml) {
        return Some(xml.to_owned());
    }
    let (tag, _) = split_element(xml)?;
    if names_gone(&tag.to_xml("")) {
        return None;
    }
    let kept: String = (children(xml).iter())
        .filter_map(|c| without_gone(&c.xml, there))
        .collect();
    (!kept.is_empty()).then(|| tag.to_xml(&kept))
}

/// A package for `book`, which has no file, to put sheets into.
pub(crate) fn empty() -> Result<Vec<u8>, Error> {
    let (package, _) = crate::write_xlsx(&Book::new(), &[false])?;
    Ok(package)
}

/// The part `sheet` of `book` has in `package`, the file the book was read
/// from, for [`zcel_core::Arrival`].
pub(crate) fn carried(
    book: &Book,
    sheet: SheetId,
    package: Option<&Arc<[u8]>>,
) -> Option<Arc<zcel_core::CarriedSheet>> {
    let own = book
        .file_sheet_id(sheet)
        .filter(|id| !book.is_file_sheet_gone(*id));
    let id = match (own, book.sheet_origin(sheet)) {
        (Some(id), _) => id,
        (None, Some(SheetOrigin::Own(id))) => *id,
        (None, Some(SheetOrigin::Carried(carried))) => return Some(carried.clone()),
        (None, None) => return None,
    };
    let package = package?.clone();
    let there = Origin::open(&package, &[], None).ok()??;
    there.sheets.get(&id)?;
    drop(there);
    Some(Arc::new(zcel_core::CarriedSheet {
        package,
        sheet: id,
        drawings: book.drawing_parts(id).cloned(),
        links: links_of(book),
    }))
}

/// Where the links of the file a book was read from lead, by their numbers
/// there.
fn links_of(book: &Book) -> Vec<String> {
    let books = book.external_books();
    let count = books.iter().filter_map(|b| b.part).max().unwrap_or(0);
    let mut links = vec![String::new(); count];
    for book in books {
        if let Some(place) = book.part.and_then(|n| n.checked_sub(1)) {
            links[place].clone_from(&book.path);
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_numbered_in_other_blocks() {
        let blocks = Blocks::from([(1, 4)]);
        let new = |xml: &str| with_blocks(xml, &blocks).unwrap_or_else(|| xml.to_owned());
        assert_eq!(
            new(r#"<o:idmap v:ext="edit" data="1,7"/><v:shape id="_x0000_s1026"/>"#),
            r#"<o:idmap v:ext="edit" data="4,7"/><v:shape id="_x0000_s4098"/>"#
        );
        assert_eq!(
            new(r#"<control shapeId="1025" r:id="rId4"/>"#),
            r#"<control shapeId="4097" r:id="rId4"/>"#
        );
        // Another shape may have a number as great.
        assert_eq!(
            new(
                r#"<xdr:cNvPr id="1025" name="a"/><a14:compatExt spid="_x0000_s1025"/><xdr:cNvPr id="1030" name="b"/>"#
            ),
            r#"<xdr:cNvPr id="4097" name="a"/><a14:compatExt spid="_x0000_s4097"/><xdr:cNvPr id="1030" name="b"/>"#
        );
        assert_eq!(with_blocks("<a/>", &blocks), None);
        assert_eq!(
            with_blocks(r#"<v:shape id="_x0000_s2049"/>"#, &blocks),
            None
        );
    }
}
