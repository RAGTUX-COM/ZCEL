//! The parts that say where the others of a package are and what they are:
//! its relationships, the workbook's, and the list of content types. Where
//! one is damaged or missing, or names sheets that are not there, it is
//! made anew from what can be read of it and from the parts themselves, by
//! their places, types and numbers. Excel opens no file whose first or
//! last is damaged, and of one whose second is it keeps the sheets' names
//! without their cells.
//!
//! What is made here is the same for loading a file and for the package a
//! save goes into, so that a sheet is saved where it was read from.

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use super::damage::add_types;
use super::{
    CONTENT_TYPES, Rel, Rels, Tag, Types, TypesByPart, WORKBOOK, WORKBOOK_RELS, local, rels_part,
    resolve,
};
use crate::archive::fold;
use crate::layout::elements;

/// The package's own relationships.
pub(super) const PACKAGE_RELS: &str = "_rels/.rels";

/// The parts made anew when damaged, of which nothing is lost for a save
/// to ask about.
pub(crate) const OF_THE_PACKAGE: &[&str] = &[CONTENT_TYPES, PACKAGE_RELS, WORKBOOK_RELS];

/// What was made anew of a package.
#[derive(Default)]
pub(crate) struct Mended {
    /// The parts made, by name.
    pub parts: Vec<(String, String)>,
    /// The entries these stand for under names in another case.
    pub renamed: Vec<String>,
    /// The sheets whose cells were found by their order alone, by name, in
    /// tab order: only where they could have been others.
    pub matched: Vec<String>,
    /// Parts holding a sheet that no sheet of the workbook is left for.
    pub unnamed: Vec<String>,
}

/// The entries of a package, found as reading it finds them
/// (`Archive::index_of`): by the very name, or else in any case and with
/// either slash.
struct Names<'a> {
    all: HashSet<&'a String>,
    folded: HashMap<String, &'a String>,
}

impl<'a> Names<'a> {
    fn new(names: &'a [String]) -> Self {
        Self {
            all: names.iter().collect(),
            folded: names.iter().map(|n| (fold(n), n)).collect(),
        }
    }

    fn find(&self, name: &str) -> Option<&'a String> {
        let same = self.all.get(&name.to_owned());
        same.or_else(|| self.folded.get(&fold(name))).copied()
    }
}

/// What `name` is with its escapes (`%20`) as the characters they stand
/// for, if it has any.
fn unescaped(name: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(name.len());
    let mut rest = name.as_bytes();
    while let [first, after @ ..] = rest {
        let code = (*first == b'%')
            .then(|| std::str::from_utf8(after.get(..2)?).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[2..] } else { after };
    }
    String::from_utf8(bytes).ok().filter(|plain| plain != name)
}

/// Makes anew what is damaged or missing in the package that has the
/// entries `names`. `read` gives the text of one as the readers have it,
/// with a stand-in for what is damaged, and `damaged` says whether it is.
/// Those of the entries that are `gone` are left out of the package: all
/// three are made then, without what they say of these. Which sheet has
/// which part is worked out with them, as it is where they are not left out.
pub(crate) fn mend(
    names: &[String],
    mut read: impl FnMut(&str) -> Option<Rc<str>>,
    damaged: impl Fn(&str) -> bool,
    gone: &[String],
) -> Mended {
    let mut out = Mended::default();
    let known = Names::new(names);
    let incomplete = !gone.is_empty();
    let gone: HashSet<&String> = gone.iter().collect();
    let is_gone = |part: &str| known.find(part).is_some_and(|name| gone.contains(name));
    let without_gone = |mut rels: Rels, base: &str| {
        if incomplete {
            rels.remove(|r| !r.external && is_gone(&r.part(base)));
        }
        rels.to_xml()
    };
    // Without the workbook part there is nothing for them to lead to.
    let Some(workbook) = known.find(WORKBOOK).and_then(|name| read(name)) else {
        return out;
    };
    // The part `name`, if it is whole or what is left of it, and whether it
    // must be made anew.
    let mut open = |name: &str, root: &str| -> (Option<Rels>, bool) {
        let found = known.find(name);
        let text = found.and_then(|found| read(found));
        let doc = text.as_deref().and_then(Rels::parse);
        let doc = doc.filter(|r| local(&r.doc.root.name) == root);
        let broken = incomplete || doc.is_none() || found.is_some_and(|found| damaged(found));
        (doc, broken)
    };
    let mut put = |name: &str, xml: String| {
        let other = known.find(name).filter(|found| *found != name);
        out.renamed.extend(other.cloned());
        out.parts.push((name.to_owned(), xml));
    };

    let (types, broken) = open(CONTENT_TYPES, "Types");
    let mut types = types.map_or_else(Types::empty, |list| Types { doc: list.doc });
    if broken {
        types.doc.children.retain(|child| {
            let part = Tag::parse(&child.xml).and_then(|t| t.get("PartName"));
            let part = part.as_deref().map(|part| part.trim_start_matches('/'));
            part.is_none_or(|part| known.find(part).is_some() && !is_gone(part))
        });
        let there: Vec<String> = (names.iter())
            .filter(|n| !gone.contains(n))
            .cloned()
            .collect();
        add_types(&mut types, &there);
        put(CONTENT_TYPES, types.to_xml());
    }

    let (rels, broken) = open(PACKAGE_RELS, "Relationships");
    let rels = rels.map_or_else(Vec::new, |rels| rels.all());
    let is_document = |r: &Rel| r.kind.ends_with("/relationships/officeDocument");
    let document = rels.iter().find(|r| is_document(r));
    let is_there = |r: &Rel| !r.external && known.find(&r.part("")).is_some();
    // What it leads to may be there and be none of what a workbook can be.
    let is_workbook = |r: &Rel| {
        let part = r.part("").to_ascii_lowercase();
        let other = part.ends_with(".rels") || part.starts_with("docprops/");
        is_there(r) && !other && !part.eq_ignore_ascii_case(CONTENT_TYPES)
    };
    let leads_nowhere = !document.is_some_and(is_workbook);
    if broken || leads_nowhere {
        let kept = (rels.iter()).filter(|r| match is_document(r) {
            true => is_workbook(r),
            false => r.external || is_there(r),
        });
        put(PACKAGE_RELS, without_gone(package_rels(kept, &known), ""));
    } else if document.is_some_and(|r| !r.part("").eq_ignore_ascii_case(WORKBOOK)) {
        // The workbook is another part.
        return out;
    }

    let (rels, broken) = open(WORKBOOK_RELS, "Relationships");
    let mut rels = rels.map_or_else(Vec::new, |rels| rels.all());
    // A name written with escapes that the part itself is without.
    let mut escaped = false;
    for rel in rels.iter_mut().filter(|r| !r.external) {
        let part = rel.part("xl");
        if known.find(&part).is_none()
            && let Some(there) = unescaped(&part).and_then(|part| known.find(&part))
        {
            rel.target = format!("/{there}");
            escaped = true;
        }
    }
    let sheets = references(&workbook, "sheet");
    let mut by_id: HashMap<String, Rel> = HashMap::new();
    let mut twice = false;
    for rel in &rels {
        twice |= by_id.contains_key(&rel.id);
        by_id.entry(rel.id.clone()).or_insert_with(|| rel.clone());
    }
    let leads = |id: &str| by_id.get(id).is_some_and(|r| to_sheet(r, &known));
    let whole = !twice && !escaped && sheets.iter().all(|s| s.id.is_empty() || leads(&s.id));
    if broken || !whole {
        let mut found = Found {
            known: &known,
            types: types.by_part(),
            pools: HashMap::new(),
            taken: HashSet::new(),
            by_order: Vec::new(),
        };
        let mended = found.workbook_rels(&rels, &by_id, &workbook, &sheets, names, &mut read);
        put(WORKBOOK_RELS, without_gone(mended, "xl"));
        for (kind, _) in SHEETS {
            out.unnamed
                .extend(found.pools.remove(*kind).into_iter().flatten());
        }
        // One sheet and one part for it are each other's, unless the file
        // says that the sheet's is another.
        let another = found.by_order.iter().any(|id| by_id.contains_key(id));
        if another || found.by_order.len() + out.unnamed.len() > 1 {
            let by_order: HashSet<&str> = found.by_order.iter().map(|id| &**id).collect();
            out.matched = (sheets.iter())
                .filter(|s| by_order.contains(&*s.id))
                .map(|s| s.name.clone())
                .collect();
        }
    }
    out
}

/// Whether the relationship `r` of the workbook leads to a part that is
/// there.
fn in_workbook(r: &Rel, known: &Names<'_>) -> bool {
    !r.external && known.find(&r.part("xl")).is_some()
}

/// The same for the relationship of a sheet, which is no other part the
/// workbook needs: a save writes the sheet there.
fn to_sheet(r: &Rel, known: &Names<'_>) -> bool {
    let part = r.part("xl");
    let other = part.eq_ignore_ascii_case(WORKBOOK)
        || part.eq_ignore_ascii_case(CONTENT_TYPES)
        || !part.to_ascii_lowercase().ends_with(".xml")
        || KINDS.iter().any(|k| is_at(&part, k.place));
    !other && in_workbook(r, known)
}

/// An element of the workbook part that names another part by the id of a
/// relationship.
struct Reference {
    name: String,
    id: String,
    /// The `cacheId` of a pivot cache.
    cache: Option<String>,
}

fn references(workbook: &str, element: &str) -> Vec<Reference> {
    let of = |mut a: HashMap<String, String>| Reference {
        name: a.remove("name").unwrap_or_default(),
        id: (a.iter())
            .find(|(k, _)| *k == "id" || k.ends_with(":id"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default(),
        cache: a.remove("cacheId"),
    };
    elements(workbook, element).into_iter().map(of).collect()
}

/// The kinds of sheet, by the type of their relationship and the folder
/// they are in, in the order Excel lists their titles in.
const SHEETS: &[(&str, &str)] = &[
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet",
        "xl/worksheets/",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/chartsheet",
        "xl/chartsheets/",
    ),
    (
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/dialogsheet",
        "xl/dialogsheets/",
    ),
    (MACRO_SHEET, "xl/macrosheets/"),
];

/// A sheet of Excel 4.0 macros.
const MACRO_SHEET: &str = "http://schemas.microsoft.com/office/2006/relationships/xlMacrosheet";

/// A kind of part the workbook has a relationship to, other than a sheet.
struct Kind {
    /// The type of the relationship.
    rel: &'static str,
    /// The end of the content type.
    content: &'static str,
    /// Where Excel puts it, up to a number.
    place: &'static str,
    /// The element of the workbook part that names it by the id.
    named_by: Option<&'static str>,
}

/// Those kinds, those the workbook part names by an id first.
const KINDS: &[Kind] = &[
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/externalLink",
        content: ".externalLink+xml",
        place: "xl/externalLinks/externalLink",
        named_by: Some("externalReference"),
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition",
        content: ".pivotCacheDefinition+xml",
        place: "xl/pivotCache/pivotCacheDefinition",
        named_by: Some("pivotCache"),
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2007/relationships/slicerCache",
        content: ".slicerCache+xml",
        place: "xl/slicerCaches/slicerCache",
        named_by: Some("slicerCache"),
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2011/relationships/timelineCache",
        content: ".timelineCache+xml",
        place: "xl/timelineCaches/timelineCache",
        named_by: Some("timelineCacheRef"),
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles",
        content: ".styles+xml",
        place: "xl/styles",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings",
        content: ".sharedStrings+xml",
        place: "xl/sharedStrings",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme",
        content: ".theme+xml",
        place: "xl/theme/theme",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata",
        content: ".sheetMetadata+xml",
        place: "xl/metadata",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain",
        content: ".calcChain+xml",
        place: "xl/calcChain",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/connections",
        content: ".connections+xml",
        place: "xl/connections",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/xmlMaps",
        content: ".xmlMaps+xml",
        place: "xl/xmlMaps",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/volatileDependencies",
        content: ".volatileDependencies+xml",
        place: "xl/volatileDependencies",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2006/relationships/vbaProject",
        content: ".vbaProject",
        place: "xl/vbaProject",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2017/10/relationships/person",
        content: ".person+xml",
        place: "xl/persons/person",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValueStructure",
        content: ".rdrichvaluestructure+xml",
        place: "xl/richData/rdrichvaluestructure",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValueTypes",
        content: ".rdrichvaluetypes+xml",
        place: "xl/richData/rdRichValueTypes",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2017/06/relationships/rdRichValue",
        content: ".rdrichvalue+xml",
        place: "xl/richData/rdrichvalue",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2022/10/relationships/richValueRel",
        content: ".richvaluerel+xml",
        place: "xl/richData/richValueRel",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.microsoft.com/office/2022/11/relationships/FeaturePropertyBag",
        content: ".featurepropertybag+xml",
        place: "xl/featurePropertyBag/featurePropertyBag",
        named_by: None,
    },
    Kind {
        rel: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/customXml",
        content: "",
        place: "customXml/item",
        named_by: None,
    },
];

/// Whether `part` is one of a kind that has its parts at `place`, which a
/// number and an extension may follow.
fn is_at(part: &str, place: &str) -> bool {
    let start = part.get(..place.len());
    start.is_some_and(|start| start.eq_ignore_ascii_case(place))
        && part[place.len()..]
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .strip_prefix('.')
            .is_some_and(|extension| !extension.contains(['/', '.']))
}

/// The parts of the workbook, on their way to the relationships that name
/// them.
struct Found<'a> {
    known: &'a Names<'a>,
    types: TypesByPart,
    /// Parts nothing names yet, by the kind of relationship they need, in
    /// the order of their numbers.
    pools: HashMap<&'static str, VecDeque<String>>,
    /// Parts named already, in lower case.
    taken: HashSet<String>,
    /// The ids of the sheets that were given a part.
    by_order: Vec<String>,
}

impl Found<'_> {
    /// The kind of relationship the workbook has to `part`, if to any.
    fn kind_of(&self, part: &str) -> Option<&'static str> {
        let content = self.types.type_of(part).unwrap_or_default();
        let sheet = |(kind, place): &&(&'static str, &str)| {
            let word = kind
                .rsplit('/')
                .next()
                .unwrap_or(kind)
                .trim_start_matches("xl");
            let ending = format!(".{}+xml", word.to_ascii_lowercase());
            let folder = part.get(..place.len());
            let in_it = folder.is_some_and(|f| f.eq_ignore_ascii_case(place))
                && !part[place.len()..].contains('/')
                && part.to_ascii_lowercase().ends_with(".xml");
            let untold = !content.starts_with("application/vnd.");
            (in_it && untold) || content.to_ascii_lowercase().ends_with(&ending)
        };
        if let Some((kind, _)) = SHEETS.iter().find(sheet) {
            return Some(kind);
        }
        let of = |k: &&Kind| {
            is_at(part, k.place) || (!k.content.is_empty() && content.ends_with(k.content))
        };
        KINDS.iter().find(of).map(|k| k.rel)
    }

    /// The next part of a kind, which is taken with it.
    fn next(&mut self, kind: &str) -> Option<String> {
        loop {
            let part = self.pools.get_mut(kind)?.pop_front()?;
            if self.taken.insert(part.to_ascii_lowercase()) {
                return Some(part);
            }
        }
    }

    /// The workbook's relationships: those of `old` that lead to a part
    /// that is there, and one for each part that has none.
    fn workbook_rels(
        &mut self,
        old: &[Rel],
        by_id: &HashMap<String, Rel>,
        workbook: &str,
        sheets: &[Reference],
        names: &[String],
        read: &mut dyn FnMut(&str) -> Option<Rc<str>>,
    ) -> Rels {
        // The first of those with one id, as everything that reads them
        // takes it. One to something outside the package stays, unless a
        // sheet was to be there.
        let sheet_ids: HashSet<&str> = sheets.iter().map(|s| &*s.id).collect();
        let mut seen: HashSet<String> = HashSet::new();
        let mut rels = Rels::empty();
        for rel in old {
            let to = |known| match sheet_ids.contains(&*rel.id) {
                true => to_sheet(rel, known),
                false => rel.external || in_workbook(rel, known),
            };
            if !to(self.known) || !seen.insert(rel.id.clone()) {
                continue;
            }
            if rel.external {
                rels.add_external(&rel.id, &rel.kind, &rel.target);
            } else {
                self.taken.insert(rel.part("xl").to_ascii_lowercase());
                rels.add(&rel.id, &rel.kind, &rel.target);
            }
        }
        let mut free: Vec<(u64, &String)> = (names.iter())
            .filter(|n| !self.taken.contains(&n.to_ascii_lowercase()))
            .map(|n| (number(n), n))
            .collect();
        free.sort();
        for (_, part) in free {
            if let Some(kind) = self.kind_of(part) {
                self.pools.entry(kind).or_default().push_back(part.clone());
            }
        }

        let mut added: Vec<(String, String, String)> = Vec::new();
        // The sheets. An id says more than the place among the tabs: it
        // stays with the part where a program moves a sheet, and Excel
        // numbers both by the tabs.
        let mut asked: Vec<&Reference> = (sheets.iter())
            .filter(|s| !s.id.is_empty() && seen.insert(s.id.clone()))
            .collect();
        if asked.iter().all(|s| id_number(&s.id).is_some()) {
            asked.sort_by_key(|s| id_number(&s.id));
        }
        let kinds = match self.kinds_left() {
            0 | 1 => HashMap::new(),
            _ => self.kinds_by_title(sheets, by_id, read),
        };
        for sheet in asked {
            let kind = kinds.get(&*sheet.name).copied().or_else(|| {
                let left = |(kind, _): &&(&'static str, &str)| {
                    self.pools.get(*kind).is_some_and(|p| !p.is_empty())
                };
                SHEETS.iter().find(left).map(|(kind, _)| *kind)
            });
            let Some(kind) = kind else { continue };
            if let Some(part) = self.next(kind) {
                added.push((sheet.id.clone(), kind.to_owned(), part));
                self.by_order.push(sheet.id.clone());
            }
        }
        // What else the workbook part names by an id, in its order.
        for kind in KINDS {
            let Some(element) = kind.named_by else {
                continue;
            };
            let asked: Vec<Reference> = references(workbook, element)
                .into_iter()
                .filter(|r| !r.id.is_empty() && seen.insert(r.id.clone()))
                .collect();
            let many = asked.len() > 1 && kind.named_by == Some("pivotCache");
            let of_tables = match many {
                true => pivot_caches(names, read),
                false => HashMap::new(),
            };
            let mut rest = Vec::new();
            // First those a PivotTable says itself.
            for one in asked {
                let part = one.cache.as_ref().and_then(|c| of_tables.get(c));
                let part = part.and_then(|part| self.known.find(part)).cloned();
                // It is passed over in the pool from now on.
                match part.filter(|part| self.taken.insert(part.to_ascii_lowercase())) {
                    Some(part) => added.push((one.id, kind.rel.to_owned(), part)),
                    None => rest.push(one),
                }
            }
            for one in rest {
                if let Some(part) = self.next(kind.rel) {
                    added.push((one.id, kind.rel.to_owned(), part));
                }
            }
        }
        // And what it does not name, under ids of their own: one of each
        // kind, but for the custom XML data.
        let used = seen.iter().filter_map(|id| id_number(id));
        let mut next = u64::from(zcel_core::free_number(used));
        let there: HashSet<String> = rels.all().into_iter().map(|r| r.kind).collect();
        for kind in KINDS.iter().filter(|k| k.named_by.is_none()) {
            let many = kind.rel.ends_with("/customXml");
            if there.contains(kind.rel) && !many {
                continue;
            }
            while let Some(part) = self.next(kind.rel) {
                while !seen.insert(format!("rId{next}")) {
                    next += 1;
                }
                added.push((format!("rId{next}"), kind.rel.to_owned(), part));
                if !many {
                    break;
                }
            }
        }
        for (id, kind, part) in added {
            let target = match part.get(..3) {
                Some("xl/") => part[3..].to_owned(),
                _ => format!("/{part}"),
            };
            rels.add(&id, &kind, &target);
        }
        rels
    }

    /// How many kinds of sheet there are parts of.
    fn kinds_left(&self) -> usize {
        let left = |(kind, _): &&(&'static str, &str)| self.pools.contains_key(kind);
        SHEETS.iter().filter(left).count()
    }

    /// Which kind of sheet each name is, from the titles in the document
    /// properties: Excel lists the worksheets there first, then the chart
    /// sheets and dialog sheets, with the number of each. They are believed
    /// only where they agree with the parts and with the sheets known.
    fn kinds_by_title(
        &self,
        sheets: &[Reference],
        by_id: &HashMap<String, Rel>,
        read: &mut dyn FnMut(&str) -> Option<Rc<str>>,
    ) -> HashMap<String, &'static str> {
        let known: HashMap<&str, &'static str> = (sheets.iter())
            .filter_map(|s| {
                let rel = by_id.get(&s.id).filter(|r| to_sheet(r, self.known))?;
                let kind = SHEETS.iter().find(|(k, _)| rel.kind == *k)?.0;
                Some((&*s.name, kind))
            })
            .collect();
        let mut titles = || {
            let xml = read(self.known.find("docProps/app.xml")?)?;
            let list = xml.split_once("<TitlesOfParts>")?.1;
            let list = list.split_once("</TitlesOfParts>")?.0;
            let titles = list.split("<vt:lpstr>").skip(1);
            let titles = titles.filter_map(|t| Some(super::unescape(t.split_once('<')?.0)));
            Some(titles.collect::<Vec<String>>())
        };
        let Some(titles) = titles() else {
            return HashMap::new();
        };
        let mut out: HashMap<String, &'static str> = HashMap::new();
        let mut titles = titles.into_iter();
        for (kind, _) in SHEETS {
            let left = self.pools.get(*kind).map_or(0, VecDeque::len);
            let of_kind = left + known.values().filter(|k| *k == kind).count();
            out.extend(titles.by_ref().take(of_kind).map(|title| (title, *kind)));
        }
        let agrees = |s: &Reference| {
            let titled = out.get(&s.name);
            titled.is_some() && known.get(&*s.name).is_none_or(|k| Some(k) == titled)
        };
        match sheets.iter().all(agrees) {
            true => out,
            false => HashMap::new(),
        }
    }
}

/// The definition part of each pivot cache a PivotTable shows, by the
/// number the workbook gives it: the table says the number, and its
/// relationships the part.
fn pivot_caches(
    names: &[String],
    read: &mut dyn FnMut(&str) -> Option<Rc<str>>,
) -> HashMap<String, String> {
    let tables = names
        .iter()
        .filter(|n| is_at(n, "xl/pivotTables/pivotTable"));
    let mut out = HashMap::new();
    for name in tables {
        let mut part = || {
            let xml = read(name)?;
            // The root is all that is asked, of parts that may be large.
            let start = xml
                .find("<pivotTableDefinition")
                .or_else(|| xml.find(":pivotTableDefinition"))?;
            let tag = &xml[start..start + xml[start..].find('>')?];
            let id = tag
                .split_once(" cacheId=\"")?
                .1
                .split_once('"')?
                .0
                .to_owned();
            let rels = Rels::parse(&read(&rels_part(name))?)?;
            let rel =
                (rels.all().into_iter()).find(|r| r.kind.ends_with("/pivotCacheDefinition"))?;
            let folder = name.rsplit_once('/')?.0;
            (!rel.external).then(|| (id, resolve(folder, &rel.target)))
        };
        if let Some((id, part)) = part() {
            out.entry(id).or_insert(part);
        }
    }
    out
}

/// The number at the end of a part's name, by which Excel numbers those of
/// a kind; 0 without one.
fn number(part: &str) -> u64 {
    let file = part.rsplit('/').next().unwrap_or(part);
    let stem = file.split('.').next().unwrap_or(file);
    let digits = stem.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    stem[digits..].parse().unwrap_or(0)
}

/// The number of an id as Excel and most programs give them: `rId12`.
fn id_number(id: &str) -> Option<u32> {
    id.strip_prefix("rId")?.parse().ok()
}

/// The package's own relationships: those `kept`, and one to each part they
/// should lead to and do not.
fn package_rels<'a>(kept: impl Iterator<Item = &'a Rel>, known: &Names<'_>) -> Rels {
    const KNOWN: &[(&str, &str)] = &[
        (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument",
            WORKBOOK,
        ),
        (
            "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
            "docProps/core.xml",
        ),
        (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
            "docProps/app.xml",
        ),
        (
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties",
            "docProps/custom.xml",
        ),
        (
            "http://schemas.microsoft.com/office/2020/02/relationships/classificationlabels",
            "docMetadata/LabelInfo.xml",
        ),
        (
            "http://schemas.microsoft.com/office/2006/relationships/ui/extensibility",
            "customUI/customUI.xml",
        ),
        (
            "http://schemas.microsoft.com/office/2007/relationships/ui/extensibility",
            "customUI/customUI14.xml",
        ),
        (
            "http://schemas.microsoft.com/office/2011/relationships/webextensiontaskpanes",
            "xl/webextensions/taskpanes.xml",
        ),
    ];
    let mut rels = Rels::empty();
    let mut listed: HashSet<&str> = HashSet::new();
    for rel in kept {
        listed.insert(&rel.kind);
        match rel.external {
            true => rels.add_external(&rel.id, &rel.kind, &rel.target),
            false => rels.add(&rel.id, &rel.kind, &rel.target),
        }
    }
    for (kind, target) in KNOWN {
        if !listed.contains(*kind)
            && let Some(part) = known.find(target)
        {
            let id = rels.fresh_id();
            rels.add(&id, kind, part);
        }
    }
    rels
}
