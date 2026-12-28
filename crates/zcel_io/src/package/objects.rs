//! Objects of other programs in the package: documents (`oleObject`) and
//! ActiveX controls (`control`). Excel keeps each in three places: an
//! element of the sheet with its anchor, which names the document's part
//! and the picture left of it; a shape of the sheet's legacy drawing with
//! the anchor and the picture again; and a hidden stand-in in the drawing
//! part. Excel goes by the first: with the stand-in alone moved the object
//! is where it was, and with it alone taken out the object is back. So a
//! save moves the first two with the stand-in, takes them out with it, and
//! writes them anew for an object they lack, one on a copy of a sheet or
//! one put back after a save without it; `drawings.rs` sees to the
//! stand-ins.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use zcel_core::{
    Anchor, Book, Carried, CarriedPart, CarriedRel, CarriedTarget, Drawing, DrawingKind, Embedded,
    Follows, Marker, Picture, SheetId,
};

use super::controls::{
    self, CONTROL_REL, NewShapes, Parts, VmlPart, anchor_xml, follows, shape_number, stands_for,
    vml_anchor,
};
use super::drawings::copies::{Carrier, each_tag};
use super::drawings::{Out, dir_of, marker, names_of, place_of, relationship_ids};
use super::grafts::without_ids;
use super::{
    CONTENT_TYPES, Child, Doc, Rel, Rels, Tag, Types, TypesByPart, children, escape, local,
    malformed, rels_part, split_element, vml,
};
use crate::Error;
use crate::archive::Archive;

/// The lists a sheet has of them, each with its items' name and that of
/// the element in an item that has the anchor.
const LISTS: [(&str, &str, &str); 2] = [
    ("oleObjects", "oleObject", "objectPr"),
    ("controls", "control", "controlPr"),
];

// ---- Reading -----------------------------------------------------------

/// An object as the sheet has it, which Excel goes by.
pub(super) struct Found {
    pub embedded: Embedded,
    pub anchor: Option<Anchor>,
    pub description: Option<String>,
}

/// The legacy drawing of a sheet, which the readers of its objects and of
/// what is hidden share: it is read when one of them first asks, once for
/// the sheet, and counts towards what a file may have read again when
/// other sheets name it too.
pub(super) struct Legacy<'a> {
    archive: &'a Archive,
    /// The part of the sheet.
    sheet: &'a str,
    rels: &'a Rels,
    read: OnceCell<Option<(String, Option<Doc>)>>,
}

impl<'a> Legacy<'a> {
    pub fn of(archive: &'a Archive, sheet: &'a str, rels: &'a Rels) -> Self {
        Self {
            archive,
            sheet,
            rels,
            read: OnceCell::new(),
        }
    }

    fn get(&self) -> Option<&(String, Option<Doc>)> {
        let read = || {
            let sheet = self.archive.read_entry(self.sheet)?;
            // Other programs give the elements of a sheet a prefix, and
            // the writers go by the name alone.
            let at = sheet.rmatch_indices("legacyDrawing ").find_map(|(at, _)| {
                let start = sheet[..at].rfind('<')?;
                let prefix = &sheet[start + 1..at];
                (prefix.is_empty() || (prefix.ends_with(':') && !prefix.contains(' ')))
                    .then_some(start)
            })?;
            let rel = self.rels.by_id(&Tag::parse(&sheet[at..])?.get("r:id")?)?;
            let part = Some(rel)
                .filter(|rel| !rel.external)?
                .part(dir_of(self.sheet));
            let doc = self.archive.read_shared(&part);
            let doc = doc.and_then(|xml| vml::read(&xml));
            Some((part, doc))
        };
        self.read.get_or_init(read).as_ref()
    }

    /// The name of its part, if the sheet has one.
    pub fn part(&self) -> Option<&str> {
        self.get().map(|(part, _)| part.as_str())
    }

    /// Its shapes and their types.
    pub fn shapes(&self) -> &[Child] {
        let doc = self.get().and_then(|(_, doc)| doc.as_ref());
        doc.map_or(&[], |doc| &doc.children)
    }
}

/// The objects of the sheet in `part`, by the number of their shape.
/// `image` reads the picture in a part, `known` is what the sheets before
/// it had read, and `legacy` is the sheet's legacy drawing.
pub(super) fn read(
    archive: &Archive,
    known: &mut Known,
    part: &str,
    rels: &Rels,
    legacy: &Legacy,
    image: &mut dyn FnMut(String) -> Option<Arc<Picture>>,
) -> HashMap<u32, Found> {
    let mut out = HashMap::new();
    if !names_any(rels) {
        return out;
    }
    let Some(sheet) = archive.read_entry(part) else {
        return out;
    };
    let rels = &rels.by_ids();
    let items: Vec<(usize, String)> = (0..LISTS.len())
        .flat_map(|list| {
            let items = bounds(&sheet, LISTS[list].0)
                .map(|(start, end)| children(&sheet[start..end]))
                .unwrap_or_default();
            items.into_iter().map(move |item| (list, item.xml))
        })
        .collect();
    if items.is_empty() {
        return out;
    }
    // The namespaces an element is in without its sheet.
    let root = Tag::parse(&sheet).map(|root| Namespaces::of(&root));
    let (mut shape_of, mut type_of) = (HashMap::new(), HashMap::new());
    for child in legacy.shapes() {
        if let Some(number) = shape_number(&child.xml) {
            shape_of.entry(number).or_insert(child);
        }
        if local(&child.name) == "shapetype"
            && let Some(id) = Tag::parse(&child.xml).and_then(|t| t.get("id"))
        {
            type_of
                .entry(id)
                .or_insert_with(|| Arc::<str>::from(child.xml.as_str()));
        }
    }
    let legacy = legacy.part();
    let shape_rels = legacy
        .and_then(|name| Rels::parse(&archive.read_shared(&rels_part(name))?))
        .map(|rels| rels.by_ids());
    let mut reader = Reader {
        archive,
        types: known.types.get_or_insert_with(|| {
            let types = archive.read_entry(CONTENT_TYPES);
            let types = types.and_then(|xml| Types::parse(&xml));
            types.map_or_else(TypesByPart::default, |types| types.by_part())
        }),
        read: &mut known.read,
        deep: 0,
    };
    for (list, item) in items {
        let Some(entry) = Entry::parse(&item, list) else {
            continue;
        };
        let is_form_control = entry
            .rid
            .as_ref()
            .and_then(|id| rels.get(id))
            .is_some_and(|rel| rel.kind == CONTROL_REL);
        if is_form_control || out.contains_key(&entry.shape) {
            continue;
        }
        let picture = entry
            .look
            .as_ref()
            .and_then(|look| rels.get(&look.get("r:id")?))
            .filter(|rel| !rel.external && rel.kind.ends_with("/image"))
            .and_then(|rel| image(rel.part(dir_of(part))));
        let shape = shape_of.get(&entry.shape).copied();
        let shape_type = shape.and_then(|shape| {
            let kind = Tag::parse(&shape.xml)?.get("type")?;
            type_of.get(kind.trim_start_matches('#')).cloned()
        });
        let shape_carried = match (&shape, &shape_rels, legacy) {
            (Some(shape), Some(rels), Some(name)) => {
                reader.carried(&relationship_ids(&shape.xml), rels, name)
            }
            _ => Carried::default(),
        };
        let element = root
            .as_ref()
            .map_or_else(|| item.clone(), |root| root.declared_in(&item));
        // What a file made for it repeats for each object is what they all
        // name; Excel's own declares a few names of a line each.
        let declared = (element.len() - item.len()).saturating_sub(4096);
        if archive.repeat(part, declared as u64).is_err() {
            return out;
        }
        out.insert(
            entry.shape,
            Found {
                embedded: Embedded {
                    picture,
                    is_control: list == 1,
                    element: element.into(),
                    carried: reader.carried(&relationship_ids(&item), rels, part),
                    shape: shape.map(|s| s.xml.as_str().into()),
                    shape_type,
                    shape_carried,
                },
                anchor: entry.anchor,
                description: entry
                    .look
                    .and_then(|look| look.get("altText"))
                    .filter(|alt| !alt.is_empty()),
            },
        );
    }
    out
}

/// Whether a sheet's relationships are such as an object needs: its part,
/// or that of its picture for one linked and not embedded. A document of
/// Office's own is a `package`.
fn names_any(rels: &Rels) -> bool {
    rels.all().iter().any(|r| {
        ["/oleObject", "/package", "/control", "/image"]
            .iter()
            .any(|kind| r.kind.ends_with(kind))
    })
}

/// The parts objects name that were read, which several may.
#[derive(Default)]
pub(super) struct Known {
    types: Option<TypesByPart>,
    /// By where they are in the file.
    read: HashMap<usize, PartRead>,
}

/// A part an object names, as every object naming it has it.
#[derive(Clone)]
struct PartRead {
    bytes: Arc<[u8]>,
    content_type: Option<String>,
    rels: Rc<[Rel]>,
    /// About what it takes to hold it once more, without its bytes.
    size: u64,
}

/// Reads what objects name.
struct Reader<'a> {
    archive: &'a Archive,
    types: &'a TypesByPart,
    read: &'a mut HashMap<usize, PartRead>,
    /// How many parts lead to the one being read.
    deep: usize,
}

/// The longest chain of parts naming one another that is followed. Excel's
/// own are two or three long.
const MOST_DEEP: usize = 32;

impl Reader<'_> {
    /// What `ids`, relationships of `owner`, are to.
    fn carried(&mut self, ids: &[String], rels: &HashMap<String, Rel>, owner: &str) -> Carried {
        let mut out = Carried::default();
        let mut done = HashMap::new();
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                continue;
            }
            if let Some(rel) = rels.get(id)
                && let Some(rel) = self.rel(rel, owner, &mut out.parts, &mut done)
            {
                out.rels.push(rel);
            }
        }
        out
    }

    fn rel(
        &mut self,
        rel: &Rel,
        owner: &str,
        parts: &mut Vec<CarriedPart>,
        done: &mut HashMap<usize, usize>,
    ) -> Option<CarriedRel> {
        let target = if rel.external {
            CarriedTarget::External(rel.target.clone())
        } else {
            CarriedTarget::Part(self.part(&rel.part(dir_of(owner)), parts, done)?)
        };
        Some(CarriedRel {
            id: rel.id.clone(),
            kind: rel.kind.clone(),
            target,
        })
    }

    fn part(
        &mut self,
        name: &str,
        parts: &mut Vec<CarriedPart>,
        done: &mut HashMap<usize, usize>,
    ) -> Option<usize> {
        let entry = self.archive.index_of(name)?;
        if let Some(at) = done.get(&entry) {
            return Some(*at);
        }
        let found = match self.read.get(&entry) {
            Some(found) => {
                // Every object has a list of its own of all it leads to,
                // so many objects leading to the same many parts are not
                // read to the end.
                self.archive.repeat(name, found.size).ok()?;
                found.clone()
            }
            None => {
                let found = self.read_part(name)?;
                self.read.insert(entry, found.clone());
                found
            }
        };
        let at = parts.len();
        done.insert(entry, at);
        parts.push(CarriedPart {
            name: name.to_owned(),
            content_type: found.content_type,
            bytes: found.bytes,
            rels: Vec::new(),
        });
        // Parts that lead on to others without end are a file made to
        // overflow the stack: past this many, no further.
        if self.deep >= MOST_DEEP {
            return Some(at);
        }
        self.deep += 1;
        for rel in found.rels.iter() {
            if let Some(rel) = self.rel(rel, name, parts, done) {
                parts[at].rels.push(rel);
            }
        }
        self.deep -= 1;
        Some(at)
    }

    fn read_part(&self, name: &str) -> Option<PartRead> {
        let bytes: Arc<[u8]> = self
            .archive
            .stream(name, |r| {
                let mut bytes = Vec::new();
                r.read_to_end(&mut bytes).ok().map(|_| bytes)
            })??
            .into();
        let content_type = self.types.type_of(name);
        let rels = self
            .archive
            .read_entry(&rels_part(name))
            .and_then(|xml| Rels::parse(&xml))
            .map_or_else(Vec::new, |rels| rels.all());
        let texts = rels
            .iter()
            .map(|r| 128 + r.id.len() + r.kind.len() + r.target.len());
        let size = 128 + name.len() + content_type.as_ref().map_or(0, String::len);
        Some(PartRead {
            size: (size + texts.sum::<usize>()) as u64,
            bytes,
            content_type,
            rels: rels.into(),
        })
    }
}

/// The namespaces the root element of a part declares, by prefix, each
/// with its place among the root's attributes.
struct Namespaces(HashMap<String, (usize, String)>);

impl Namespaces {
    fn of(root: &Tag) -> Self {
        let prefixes = root
            .attrs
            .iter()
            .enumerate()
            .filter_map(|(at, (key, value))| {
                Some((key.strip_prefix("xmlns:")?.to_owned(), (at, value.clone())))
            });
        Self(prefixes.collect())
    }

    /// `xml` declaring those of them that it uses.
    fn declared_in(&self, xml: &str) -> String {
        let Some((mut tag, inner)) = split_element(xml) else {
            return xml.to_owned();
        };
        // As the prefix of a name, or named by `Requires`: the words with
        // a colon after them and those in quotes.
        let mut used = BTreeMap::new();
        let ends = |c: char| c.is_whitespace() || "<>/=\"':".contains(c);
        for word in xml.split_inclusive(ends) {
            if let Some(prefix) = word.strip_suffix([':', '"'])
                && let Some((at, value)) = self.0.get(prefix)
            {
                used.insert(at, (prefix, value));
            }
        }
        let own: HashSet<String> = tag.attrs.iter().map(|(key, _)| key.clone()).collect();
        for (prefix, value) in used.into_values() {
            let key = format!("xmlns:{prefix}");
            if !own.contains(&key) {
                tag.attrs.push((key, value.clone()));
            }
        }
        tag.to_xml(inner)
    }
}

/// Where the list `name` is in a sheet, or in one element of it.
fn bounds(xml: &str, name: &str) -> Option<(usize, usize)> {
    // They are at the end of the sheet, after all of its cells.
    let start = xml.rfind(&format!("<{name}"))?;
    let close = format!("</{name}>");
    Some((start, start + xml[start..].find(&close)? + close.len()))
}

/// What a sheet says of one object.
struct Entry {
    /// The number of its shape.
    shape: u32,
    rid: Option<String>,
    /// The start tag with the anchor in it.
    look: Option<Tag>,
    anchor: Option<Anchor>,
}

impl Entry {
    fn parse(item: &str, list: usize) -> Option<Self> {
        let (_, name, look) = LISTS[list];
        let tag = Tag::parse(&item[item.find(&format!("<{name} "))?..])?;
        let look = item
            .find(&format!("<{look} "))
            .and_then(|at| Tag::parse(&item[at..]));
        Some(Self {
            shape: tag.get("shapeId")?.parse().ok()?,
            rid: tag.get("r:id"),
            look,
            anchor: anchor_of(item),
        })
    }

    /// Whether it is one of the form controls, which `controls.rs` sees to.
    fn is_form_control(&self, rels: &Rels) -> bool {
        self.rid
            .as_ref()
            .and_then(|id| rels.by_id(id))
            .is_some_and(|rel| rel.kind == CONTROL_REL)
    }
}

fn anchor_span(item: &str) -> Option<(usize, usize)> {
    let close = "</anchor>";
    let start = item.find("<anchor")?;
    Some((start, start + item[start..].find(close)? + close.len()))
}

/// Where the sheet's `item` for an object or a form control puts it.
pub(super) fn anchor_of(item: &str) -> Option<Anchor> {
    let (start, end) = anchor_span(item)?;
    read_anchor(&item[start..end])
}

fn read_anchor(xml: &str) -> Option<Anchor> {
    let (tag, _) = split_element(xml)?;
    let yes = |key: &str| tag.get(key).is_some_and(|v| v == "1" || v == "true");
    let corners = children(xml);
    let corner = |name: &str| -> Option<Marker> {
        Some(marker(corners.iter().find(|c| local(&c.name) == name)?))
    };
    Some(Anchor::TwoCell {
        from: corner("from")?,
        to: corner("to")?,
        follows: match (yes("moveWithCells"), yes("sizeWithCells")) {
            (true, true) => Follows::MoveAndSize,
            (true, false) => Follows::Move,
            _ => Follows::Stay,
        },
        size: None,
    })
}

// ---- Writing -----------------------------------------------------------

fn objects(book: &Book, sheet: SheetId) -> impl Iterator<Item = (&Drawing, &Embedded)> {
    book.drawings(sheet).filter_map(|d| match &d.kind {
        DrawingKind::Embedded(object) => Some((d, &**object)),
        _ => None,
    })
}

/// Whether a book has any.
pub(super) fn any(book: &Book) -> bool {
    let has = |sheet| objects(book, sheet).next().is_some();
    book.sheet_ids().into_iter().any(has)
}

/// Writes the objects of a sheet, once its form controls are.
pub(super) fn write_sheet(
    out: &mut Parts<'_, '_>,
    part: &str,
    book: &Book,
    sheet: SheetId,
    numbers: &mut NewShapes,
) -> Result<(), Error> {
    let rels_name = rels_part(part);
    let mut rels = match out.text(&rels_name) {
        Some(xml) => Rels::parse(&xml).ok_or_else(|| malformed(&rels_name))?,
        None => Rels::empty(),
    };
    let mut wanted: Vec<(&Drawing, &Embedded)> = objects(book, sheet).collect();
    if wanted.is_empty() && !names_any(&rels) {
        return Ok(());
    }
    let sheet_xml = out.text(part).ok_or_else(|| malformed(part))?;
    if wanted.is_empty() && LISTS.iter().all(|l| bounds(&sheet_xml, l.0).is_none()) {
        return Ok(());
    }
    let mut doc = Doc::parse(&sheet_xml).ok_or_else(|| malformed(part))?;
    // One the file's drawing part has a stand-in for and the book has none
    // of was deleted; one without a stand-in the book never read.
    let was_read = controls::stood_for(out, part, &rels);
    let still: HashSet<u32> = book
        .drawings(sheet)
        .filter_map(|d| stands_for(&d.source.as_ref()?.0))
        .collect();
    let numbered_so_far: HashSet<u32> = was_read.keys().chain(&still).copied().collect();
    let mut legacy = VmlPart::read(out, &doc, &rels, part);
    let (mut changed, mut gone) = (false, Vec::new());
    for (list, (list_name, ..)) in LISTS.iter().enumerate() {
        let Some(at) = doc
            .children
            .iter()
            .position(|c| bounds(&c.xml, list_name).is_some())
        else {
            continue;
        };
        let whole = doc.children[at].xml.clone();
        let Some((start, end)) = bounds(&whole, list_name) else {
            continue;
        };
        let mut kept = Vec::new();
        let mut differs = false;
        for item in children(&whole[start..end]) {
            let entry = Entry::parse(&item.xml, list).filter(|e| !e.is_form_control(&rels));
            let Some(entry) = entry else {
                kept.push(item.xml);
                continue;
            };
            let found = wanted.iter().position(|(d, _)| {
                d.source.as_ref().and_then(|(xml, _)| stands_for(xml)) == Some(entry.shape)
            });
            if let Some((drawing, _)) = found.map(|at| wanted.remove(at)) {
                let mut new = moved(&item.xml, list, &entry, drawing);
                if new != item.xml {
                    differs = true;
                    legacy.change(entry.shape, |shape| {
                        moved_shape(shape, entry.anchor, drawing, book, sheet)
                    });
                }
                legacy.change(entry.shape, |shape| {
                    controls::with_visibility(shape, drawing.hidden)
                });
                if controls::is_renamed(drawing, was_read.get(&entry.shape)) {
                    differs = true;
                    new = controls::named_item(&new, &drawing.name);
                    legacy.change(entry.shape, |shape| {
                        controls::named_shape(shape, &drawing.name, entry.shape)
                    });
                }
                kept.push(new);
            } else if was_read.contains_key(&entry.shape) && !still.contains(&entry.shape) {
                differs = true;
                gone.extend(relationship_ids(&item.xml));
                legacy.remove(entry.shape, out);
            } else {
                kept.push(item.xml);
            }
        }
        if !differs {
            continue;
        }
        changed = true;
        if kept.is_empty() {
            doc.children.remove(at);
        } else {
            let open = whole[start..].find('>').map_or(end, |e| start + e + 1);
            let inner = open..end - format!("</{list_name}>").len();
            doc.children[at].xml.replace_range(inner, &kept.concat());
        }
    }

    // Objects the sheet has no element for.
    let mut claimed: HashSet<String> = doc
        .children
        .iter()
        .flat_map(|c| relationship_ids(&c.xml))
        .collect();
    // Several objects of one look name its picture by one relationship.
    for id in gone.iter().filter(|id| !claimed.contains(*id)) {
        out.drop_target(&rels, id, part);
        rels.remove(|r| r.id == *id);
    }
    for (drawing, object) in wanted {
        // Excel refuses a file with an object whose part is not in it, as
        // of a damaged one: it stays out.
        let list = usize::from(object.is_control);
        let there = object.carried.rels.iter().map(|r| r.id.clone()).collect();
        let entry = Entry::parse(&object.element, list);
        if (entry.and_then(|e| e.rid)).is_some_and(|id| !HashSet::contains(&there, &id)) {
            continue;
        }
        changed = true;
        legacy.number_apart(out);
        let number = legacy.next_number(out, &numbered_so_far);
        let was_called = drawing.source.as_ref().and_then(|(xml, _)| names_of(xml));
        let renamed = controls::is_renamed(drawing, was_called.as_ref());
        numbers.insert((sheet, drawing.id), number);
        if let Some(shape) = &object.shape {
            let mut shape_claimed = legacy.claimed();
            let name = legacy.name(out);
            let xml = bind(
                out,
                &renumbered(shape, number),
                (drawing, &object.shape_carried),
                (book, sheet),
                (&name, &mut legacy.rels, &mut shape_claimed),
            );
            let xml = match Entry::parse(&object.element, list) {
                Some(entry)
                    if entry
                        .anchor
                        .is_some_and(|a| !same_place(&a, &drawing.anchor)) =>
                {
                    moved_shape(&xml, entry.anchor, drawing, book, sheet).unwrap_or(xml)
                }
                _ => xml,
            };
            let named = renamed.then(|| controls::named_shape(&xml, &drawing.name, number));
            let xml = named.flatten().unwrap_or(xml);
            let xml = controls::with_visibility(&xml, drawing.hidden).unwrap_or(xml);
            legacy.add(xml, object.shape_type.as_deref());
        }
        let looks = |name: &str| local(name) == LISTS[list].2;
        let element = without_ids(&object.element, ":id=\"", &there, looks);
        let element = numbered(&element, list, number);
        let element = bind(
            out,
            &element,
            (drawing, &object.carried),
            (book, sheet),
            (part, &mut rels, &mut claimed),
        );
        let element = match Entry::parse(&element, list) {
            Some(entry) => moved(&element, list, &entry, drawing),
            None => element,
        };
        let element = match renamed {
            true => controls::named_item(&element, &drawing.name),
            false => element,
        };
        add_item(&mut doc, list, &element);
    }
    if !changed && !legacy.is_changed() {
        return Ok(());
    }
    legacy.write(out, &mut doc, &mut rels, part);
    out.changed.insert(part.to_owned(), doc.to_xml());
    out.changed.insert(rels_name, rels.to_xml());
    Ok(())
}

/// `xml` naming what it carries by ids of the part it goes in, which is
/// `owner`, with the relationships `rels`.
fn bind(
    out: &mut Parts<'_, '_>,
    xml: &str,
    (drawing, carried): (&Drawing, &Carried),
    at: (&Book, SheetId),
    (owner, rels, claimed): (&str, &mut Rels, &mut HashSet<String>),
) -> String {
    let mut carrier = Carrier {
        zip: out.zip,
        out: Out {
            // Only charts are written into parts that are there.
            replaced: &mut HashMap::new(),
            added: &mut out.added,
            taken: &mut out.taken,
            types: &mut out.types,
        },
        media: &mut out.media,
        part: owner,
        rels,
        claimed,
    };
    carrier.bind(xml, drawing, carried, at, &HashMap::new())
}

/// Puts an item at the end of a sheet's list, in one of its own if it has
/// none.
fn add_item(doc: &mut Doc, list: usize, item: &str) {
    let name = LISTS[list].0;
    let close = format!("</{name}>");
    let has = |c: &&mut Child| bounds(&c.xml, name).is_some();
    if let Some(child) = doc.children.iter_mut().find(has)
        && let Some(at) = child.xml.rfind(&close)
    {
        child.xml.insert_str(at, item);
        return;
    }
    let mut xml = format!("<{name}>{item}{close}");
    if list == 1 {
        xml = controls::for_newer(&xml);
    }
    controls::insert(doc, name, xml);
}

/// Whether two anchors put an object in the same place, whether or not it
/// follows the cells there.
pub(super) fn same_place(a: &Anchor, b: &Anchor) -> bool {
    match (a, b) {
        (Anchor::TwoCell { from, to, .. }, Anchor::TwoCell { from: f, to: t, .. }) => {
            (from, to) == (f, t)
        }
        _ => a == b,
    }
}

/// A sheet's element for an object with its anchor and its alternative
/// text as the book has them. Excel says of one moved or sized by hand
/// that its picture is no longer as large as its program made it.
fn moved(item: &str, list: usize, entry: &Entry, drawing: &Drawing) -> String {
    let mut out = item.to_owned();
    let Some(look) = &entry.look else {
        return out;
    };
    if let Some(was) = &entry.anchor
        && matches!(drawing.anchor, Anchor::TwoCell { .. })
        && (!same_place(was, &drawing.anchor) || follows(was) != follows(&drawing.anchor))
        && let Some((start, end)) = anchor_span(&out)
    {
        out.replace_range(start..end, &anchor_xml(&drawing.anchor));
    }
    let mut now = look.clone();
    let alt = look.get("altText").filter(|alt| !alt.is_empty());
    if alt != drawing.description {
        match &drawing.description {
            Some(text) => now.set("altText", escape(text)),
            None => now.remove("altText"),
        }
    }
    if entry
        .anchor
        .is_some_and(|was| !same_place(&was, &drawing.anchor))
    {
        now.remove("autoPict");
        let at = now.attrs.iter().position(|(key, _)| key == "r:id");
        let at = at.unwrap_or(now.attrs.len());
        now.attrs
            .insert(at, ("autoPict".to_owned(), "0".to_owned()));
    }
    if now != *look
        && let Some(start) = out.find(&format!("<{} ", LISTS[list].2))
        && let Some(end) = out[start..].find('>').map(|e| start + e + 1)
    {
        let mut open = now.to_xml("");
        if !out[start..end].ends_with("/>") {
            open.truncate(open.len() - 2);
            open.push('>');
        }
        out.replace_range(start..end, &open);
    }
    out
}

/// The shape of an object with its anchor as the book has it; `None` when
/// it cannot be read.
pub(super) fn moved_shape(
    shape: &str,
    was: Option<Anchor>,
    drawing: &Drawing,
    book: &Book,
    sheet: SheetId,
) -> Option<String> {
    let doc = vml::read(shape)?;
    let data = doc
        .children
        .iter()
        .find(|c| local(&c.name) == "ClientData")?;
    let client = vml::read(&data.xml)?;
    let is_moved = was.is_none_or(|was| !same_place(&was, &drawing.anchor));
    let (moves, sizes) = follows(&drawing.anchor);
    // The two say what does not follow the cells.
    let mut fields = String::new();
    if !moves {
        fields += "<x:MoveWithCells/>";
    }
    if !sizes {
        fields += "<x:SizeWithCells/>";
    }
    if matches!(drawing.anchor, Anchor::TwoCell { .. }) {
        fields += &format!("<x:Anchor>{}</x:Anchor>", vml_anchor(&drawing.anchor));
    }
    for field in &client.children {
        let goes = match local(&field.name) {
            "MoveWithCells" | "SizeWithCells" | "Anchor" => true,
            "AutoPict" => is_moved,
            _ => false,
        };
        if !goes {
            fields += &field.xml;
        }
    }
    let mut out = shape.replacen(&data.xml, &client.root.to_xml(&fields), 1);
    if is_moved
        && let Some(style) = doc.root.get_raw("style")
        && !style.is_empty()
    {
        let place = place_of(book, sheet, &drawing.anchor);
        out = out.replacen(&style, &placed(&style, place), 1);
    }
    Some(out)
}

/// The style of a shape with its place and its size, given in EMU.
fn placed(style: &str, ((x, y), (w, h)): ((i64, i64), (i64, i64))) -> String {
    let points = |emu: i64| {
        let text = format!("{:.2}", emu as f64 / 12_700.);
        format!("{}pt", text.trim_end_matches('0').trim_end_matches('.'))
    };
    let sides = [
        ("margin-left", x),
        ("margin-top", y),
        ("width", w),
        ("height", h),
    ];
    let one = |rule: &str| {
        let (key, _) = rule.split_once(':')?;
        let (_, emu) = sides.iter().find(|(name, _)| *name == key.trim())?;
        Some(format!("{key}:{}", points(*emu)))
    };
    style
        .split(';')
        .map(|rule| one(rule).unwrap_or_else(|| rule.to_owned()))
        .collect::<Vec<_>>()
        .join(";")
}

/// A sheet's element for an object whose shape is now `number`.
fn numbered(element: &str, list: usize, number: u32) -> String {
    each_tag(element, LISTS[list].1, |mut tag| {
        tag.set("shapeId", number.to_string());
        Some(tag)
    })
}

/// The shape of an object as shape `number`.
fn renumbered(shape: &str, number: u32) -> String {
    let Some(old) = shape_number(shape) else {
        return shape.to_owned();
    };
    shape.replace(
        &format!("\"_x0000_s{old}\""),
        &format!("\"_x0000_s{number}\""),
    )
}
