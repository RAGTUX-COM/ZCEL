//! What drawings are made of, kept while the file under them changes. An
//! element read from a file names its images and charts by numbers that hold
//! in that file. A save writes another in its place, which has no part for
//! a sheet deleted before it, though a copy of that sheet may need it, and
//! which in formats without such numbers has them given anew at each
//! reading. Nor has it a chart deleted before it, though Undo puts that back.
//! So a save says what the next would miss ([`missed`]), the book
//! remembers it, and the next goes by that ([`bound`]).

use std::collections::BTreeSet;

use zcel_core::{DrawingParts, Gone};

use super::*;

/// The drawings of the file's sheets that carry what they name.
pub(crate) type Bound = HashSet<(SheetId, zcel_core::DrawingId)>;

/// What a book needs of the file it was saved over.
#[derive(Debug, Default)]
pub(crate) struct Missed {
    /// The sheets it had and the new one has not, by their numbers.
    pub sheets: Vec<u32>,
    /// What drawings are made of, by the numbers of their sheets.
    pub drawings: Vec<(u32, Arc<DrawingParts>)>,
}

/// What the drawings of the sheets of `original` are made of and lost when
/// it was written over, by the sheets' numbers. `written` is the new file,
/// or `None` in a format that keeps no numbers at all.
pub(crate) fn missed(original: &[u8], written: Option<&[u8]>, book: &Book) -> Missed {
    let Ok(mut from) = Sources::open(original) else {
        return Missed::default();
    };
    let sheets = book.sheet_ids();
    let held: HashSet<u32> = (sheets.iter())
        .filter_map(|s| book.file_sheet_id(*s))
        .collect();
    let mut to = match written.map(Sources::open) {
        Some(Ok(sources)) => Some(sources),
        Some(Err(_)) => return Missed::default(),
        None => None,
    };
    let mut out = Missed::default();
    for id in book.file_sheets() {
        // A sheet made since may have its number.
        let is_held = held.contains(&id);
        if !is_held {
            out.sheets.push(id);
        }
        let kept = book.drawing_parts(id);
        if kept.is_some_and(|k| k.gone == Gone::All) {
            continue;
        }
        let Some(part) = from.drawing_part(id) else {
            continue;
        };
        let mut gone = match kept.map(|k| &k.gone) {
            Some(Gone::Some(ids)) => ids.clone(),
            _ => BTreeSet::new(),
        };
        let before = gone.len();
        let gone = match to
            .as_mut()
            .filter(|_| is_held)
            .and_then(|to| to.drawing_part(id))
        {
            None => Gone::All,
            Some(new) => {
                for rel in part.rels.all() {
                    let is_there = new.rels.by_id(&rel.id).is_some_and(|r| {
                        r.kind == rel.kind
                            && r.external == rel.external
                            && r.part(dir_of(&new.part)) == rel.part(dir_of(&part.part))
                    });
                    if !is_there {
                        gone.insert(rel.id);
                    }
                }
                if gone.len() == before {
                    continue;
                }
                Gone::Some(gone)
            }
        };
        let parts = match kept {
            Some(kept) => DrawingParts {
                gone,
                ..(**kept).clone()
            },
            None => {
                let (names, carried) = all_of(&mut from, &part);
                DrawingParts {
                    names,
                    carried,
                    gone,
                }
            }
        };
        out.drawings.push((id, Arc::new(parts)));
    }
    out
}

/// The namespaces a drawing part declares, and all it names.
fn all_of(from: &mut Sources<'_>, part: &DrawingPart) -> (Vec<(String, String)>, Carried) {
    let mut carried = Carried::default();
    let mut done = HashMap::new();
    for rel in part.rels.all() {
        let parts = carried.parts.len();
        let rel = copies::carry_rel(
            from,
            &rel,
            &part.part,
            &mut carried.parts,
            &mut done,
            MOST_LINKS,
        );
        match rel {
            Some(rel) => carried.rels.push(rel),
            // Half of it is none.
            None => {
                carried.parts.truncate(parts);
                done.retain(|_, at| *at < parts);
            }
        }
    }
    let declares = |key: &str| key == "xmlns" || key.starts_with("xmlns:");
    let names = part.doc.root.attrs.iter().filter(|(key, _)| declares(key));
    (names.cloned().collect(), carried)
}

/// `book` going by what it remembers of the files before `original`, with
/// the drawings that do; `None` if it needs nothing.
pub(crate) fn bound(book: &Book, original: &[u8]) -> Option<(Book, Bound)> {
    let in_file = Sources::open(original).ok()?.sheets;
    let mut out = None;
    let mut bound = Bound::new();
    for sheet in book.sheet_ids() {
        // One put back after a save without it.
        let is_gone = |id: &u32| !in_file.contains_key(id) || book.is_file_sheet_gone(*id);
        if book.file_sheet_id(sheet).is_some_and(|id| is_gone(&id)) {
            out.get_or_insert_with(|| book.clone())
                .leave_file_sheet(sheet);
        }
        let kept = book.drawings_file_sheet(sheet);
        let Some(kept) = kept.and_then(|id| book.drawing_parts(id)) else {
            continue;
        };
        let root = Tag {
            name: "xdr:wsDr".to_owned(),
            attrs: kept.names.clone(),
        };
        for drawing in book.drawings(sheet) {
            let (Some((xml, _)), None) = (&drawing.source, &drawing.carried) else {
                continue;
            };
            if !matches!(
                drawing.kind,
                DrawingKind::Picture(_)
                    | DrawingKind::Chart(_)
                    | DrawingKind::Shape(_)
                    | DrawingKind::Other(_)
            ) {
                continue;
            }
            let is_gone = match &kept.gone {
                Gone::All => true,
                Gone::Some(gone) => relationship_ids(xml).iter().any(|id| gone.contains(id)),
            };
            if !is_gone {
                continue;
            }
            let Some(carried) = named(xml, &kept.carried) else {
                continue;
            };
            let xml = copies::with_namespaces(xml, &root);
            out.get_or_insert_with(|| book.clone()).bind_drawing(
                sheet,
                drawing.id,
                xml.into(),
                carried,
            );
            bound.insert((sheet, drawing.id));
        }
    }
    out.map(|book| (book, bound))
}

/// What the element `xml` names of all that is `kept`; `None` if it names
/// something else.
fn named(xml: &str, kept: &Carried) -> Option<Carried> {
    let mut out = Carried::default();
    let mut done = HashMap::new();
    for id in relationship_ids(xml) {
        if id.is_empty() || out.rels.iter().any(|r| r.id == id) {
            continue;
        }
        let rel = kept.rels.iter().find(|r| r.id == id)?;
        let rel = with_target(rel, kept, &mut out.parts, &mut done);
        out.rels.push(rel);
    }
    Some(out)
}

/// `rel` with the part it names, and what that names in turn, taken from
/// `kept` to `parts`.
fn with_target(
    rel: &CarriedRel,
    kept: &Carried,
    parts: &mut Vec<CarriedPart>,
    done: &mut HashMap<usize, usize>,
) -> CarriedRel {
    let target = match &rel.target {
        CarriedTarget::Part(from) => CarriedTarget::Part(match done.get(from) {
            Some(at) => *at,
            None => {
                let part = &kept.parts[*from];
                let at = parts.len();
                done.insert(*from, at);
                parts.push(CarriedPart {
                    rels: Vec::new(),
                    ..part.clone()
                });
                for rel in &part.rels {
                    let rel = with_target(rel, kept, parts, done);
                    parts[at].rels.push(rel);
                }
                at
            }
        }),
        external => external.clone(),
    };
    CarriedRel {
        id: rel.id.clone(),
        kind: rel.kind.clone(),
        target,
    }
}
