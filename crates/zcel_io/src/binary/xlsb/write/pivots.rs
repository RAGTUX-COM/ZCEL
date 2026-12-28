//! PivotTables and their caches as records: the way back from
//! `../pivots.rs`.
//!
//! Excel repairs a file whose PivotTable it cannot follow, so what is not
//! known here is never passed over: a table with an element or an
//! attribute of that kind is left out whole, and a cache with all of its
//! tables. The question before the save names them.

use std::collections::{HashMap, HashSet};
use std::io::BufRead;

use super::super::super::source::{Lost, is_set, links, part, rect, root};
use super::super::super::xml::{Item, Node, Pull};
use super::super::pivots::{
    ALL_ITEMS, AREA, AREA_TYPES, AXES, BOUNDS, Bit, CACHE, CACHE_EXT, CACHE_FIELD, DATA_EXT, DATES,
    FIELD, FIELD_EXT, FIELD_LOOK, FILTER_EXT, FILTERS, FUNCTIONS, GROUPS, INDENT, ITEM, ITEM_TYPES,
    LOCATION, OWN_SUBTOTALS, REFRESH_EXT, RULE_SUBTOTALS, RULE_TYPES, SCOPES, SHARED, SHOWN,
    SORTED, STYLE, Stored, USUAL_SHOWN, VIEW, VIEW_EXT, VIEW_TEXTS,
};
use super::records::{Put, Records};
use super::rules;
use super::tokens::{ERRORS, Links, PivotName, PivotNames, Place, Tokens};
use crate::archive::Archive;
use crate::cells::unescape_excel;
use crate::package::pivots::cache_date;

/// What of the PivotTables is written, before anything is.
#[derive(Default)]
pub(in crate::binary) struct Pivots {
    /// The records of each part, by its name in lower case.
    pub parts: HashMap<String, Vec<u8>>,
    /// The names of the tables written, and of those left out.
    pub tables: HashSet<String>,
    gone: HashSet<String>,
    unknown: bool,
}

impl Pivots {
    /// The parts of `list`, each with its type, that PivotTables are.
    ///
    /// `from` is the day the workbook counts from, by those of 1900, and
    /// `connections` are those that are written.
    pub(in crate::binary) fn read(
        archive: &Archive,
        list: &[(String, String)],
        from: f64,
        connections: &HashSet<u32>,
    ) -> Self {
        let mut out = Self::default();
        let of = |kind: &'static str| {
            list.iter()
                .filter(move |(_, k)| k.ends_with(&format!(".{kind}+xml")))
                .map(|(name, _)| name)
        };
        // The records are those of one cache.
        let mut lists = HashSet::new();
        for name in of("pivotCacheDefinition") {
            let mut unknown = false;
            let Some((definition, stored)) = whole_part(archive, name)
                .filter(|root| has_source(root, connections))
                .and_then(|root| cache(&root, from, &mut unknown))
            else {
                continue;
            };
            let list = links(archive, name)
                .into_values()
                .find(|link| link.kind == "pivotCacheRecords" && !link.external);
            if let Some(list) = list {
                if !lists.insert(list.target.to_ascii_lowercase()) {
                    continue;
                }
                let records = archive.stream(&list.target, |r| records(Pull::new(r), &stored));
                let Some(records) = records.flatten() else {
                    continue;
                };
                out.parts.insert(list.target.to_ascii_lowercase(), records);
            }
            out.unknown |= unknown;
            out.parts.insert(name.to_ascii_lowercase(), definition);
        }
        for name in of("pivotTable") {
            let cache = links(archive, name)
                .into_values()
                .find(|link| link.kind == "pivotCacheDefinition" && !link.external)
                .filter(|link| out.has(&link.target));
            let root = whole_part(archive, name);
            let (root, whole) = match root {
                Some(root) => (root, true),
                None => (part(archive, name).unwrap_or_default(), false),
            };
            let title = unescape_excel(root.get("name").unwrap_or_default()).into_owned();
            let mut unknown = false;
            match cache
                .filter(|_| whole)
                .and_then(|_| table(&root, &mut unknown))
            {
                Some(records) => {
                    out.unknown |= unknown;
                    out.tables.insert(title);
                    out.parts.insert(name.to_ascii_lowercase(), records);
                }
                None => {
                    out.gone.insert(title);
                }
            }
        }
        out
    }

    pub(in crate::binary) fn has(&self, part: &str) -> bool {
        self.parts.contains_key(&part.to_ascii_lowercase())
    }

    /// Whether every table called `name` is written.
    pub(in crate::binary) fn has_table(&self, name: &str) -> bool {
        self.tables.contains(name) && !self.gone.contains(name)
    }

    pub(super) fn lost(&self, lost: &mut Lost) {
        if !self.gone.is_empty() {
            lost.add("PivotTables, whose cells become plain values");
        }
        if self.unknown {
            lost.add("some settings of PivotTables");
        }
    }
}

/// The root of a part that is read to its end: one that breaks off, or has
/// more elements than are read at once, is not half a table.
fn whole_part(archive: &Archive, name: &str) -> Option<Node> {
    let read = archive.stream(name, |r| {
        let mut pull = Pull::new(r);
        let all = pull.all();
        (!pull.damaged).then_some(all)
    });
    root(read.flatten()?)
}

/// An element whose attributes have all to be asked for.
pub(super) struct Given<'a> {
    pub node: &'a Node,
    asked: Vec<&'static str>,
}

impl<'a> Given<'a> {
    pub(super) fn new(node: &'a Node) -> Self {
        Self {
            node,
            asked: Vec::new(),
        }
    }

    pub(super) fn get(&mut self, name: &'static str) -> Option<&'a str> {
        self.asked.push(name);
        self.node.get(name)
    }

    /// The text of an attribute there may be none of.
    pub(super) fn text(&mut self, name: &'static str) -> Option<String> {
        self.get(name).map(|t| unescape_excel(t).into_owned())
    }

    /// A number, or `usual` when there is none; `None` for one that makes
    /// no sense.
    pub(super) fn number<T: std::str::FromStr>(
        &mut self,
        name: &'static str,
        usual: T,
    ) -> Option<T> {
        match self.get(name) {
            Some(text) => text.trim().parse().ok(),
            None => Some(usual),
        }
    }

    fn float(&mut self, name: &'static str) -> Option<Option<f64>> {
        match self.get(name) {
            Some(text) => {
                let value: f64 = text.trim().parse().ok()?;
                value.is_finite().then_some(Some(value))
            }
            None => Some(None),
        }
    }

    /// The number of the word an attribute has, the first when there is
    /// none.
    fn word(&mut self, name: &'static str, words: &[&str]) -> Option<usize> {
        match self.get(name) {
            Some(text) => words.iter().position(|w| *w == text),
            None => Some(0),
        }
    }

    pub(super) fn flags(&mut self, bits: &[Bit]) -> u128 {
        let mut out = 0;
        for bit in bits {
            self.asked.push(bit.name);
            if is_set(self.node, bit.name, bit.usual) != bit.opposite {
                out |= 1 << bit.at;
            }
        }
        out
    }

    /// `None` when it has an attribute that was not asked for.
    pub(super) fn done(&self) -> Option<()> {
        let known = |name: &str| {
            self.asked.contains(&name)
                || name == "xmlns"
                || name.starts_with("xmlns:")
                // The ids of revisions.
                || name.starts_with("xr") && name.contains(':')
                || name.starts_with("mc:")
        };
        let attrs = &self.node.tag.attrs;
        attrs.iter().all(|(name, _)| known(name)).then_some(())
    }
}

/// What a record of a part's own is made from.
type Make = fn(&Node, &mut Records) -> Option<()>;

/// The elements of a list, which has no others, each as `make` has it,
/// between the marks `kinds` with their count in the first.
fn list(node: &Node, name: &str, kinds: [u16; 2], out: &mut Records, make: Make) -> Option<()> {
    let mut given = Given::new(node);
    given.get("count");
    given.done()?;
    let mut data = Vec::new();
    data.u32(node.nodes().count() as u32);
    out.put(kinds[0], &data);
    for item in node.nodes() {
        if !item.is(name) {
            return None;
        }
        make(item, out)?;
    }
    out.mark(kinds[1]);
    Some(())
}

/// The only element in `node`, which is a `name`.
pub(super) fn only<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    let mut all = node.nodes();
    let first = all.next().filter(|n| n.is(name))?;
    all.next().is_none().then_some(first)
}

/// The extensions of `node`, each as its name and its only element.
fn extensions(node: &Node) -> impl Iterator<Item = (&str, Option<&Node>)> {
    node.all("extLst")
        .flat_map(|list| list.all("ext"))
        .map(|ext| (ext.get("uri").unwrap_or_default(), ext.nodes().next()))
}

/// What Excel notes for itself on a table and a cache, and what zcel does:
/// nothing a workbook would miss.
const NOTES: [&str; 3] = [
    "{9F748A41-CAEA-4470-BF7A-CE61E8FFA7F9}",
    "{F4336242-56EE-4DD3-A5F7-E900642BF6E9}",
    "{B7C6E3A4-5D0E-4F0B-9E57-2A1C8D94F6E1}",
];

/// How new fields of a table are laid out.
const LAYOUT: &str = "{747A6164-185A-40DC-8AA5-F01512510D54}";

fn table(root: &Node, unknown: &mut bool) -> Option<Vec<u8>> {
    if !root.is("pivotTableDefinition") {
        return None;
    }
    let mut out = Records::default();
    out.put(280, &view(root)?);
    // In the order Excel writes them, whichever they are in.
    let order: [(&str, Make); 14] = [
        ("location", |node, out| {
            let mut given = Given::new(node);
            let range = rect(given.get("ref")?)?;
            let mut data = Vec::new();
            data.range(range);
            for (name, from) in LOCATION {
                let place: u32 = given.number(name, 0)?;
                data.u32(place.checked_add(range[*from])?);
            }
            data.u32(given.number("rowPageCount", 0)?);
            data.u32(given.number("colPageCount", 0)?);
            given.done()?;
            out.put(314, &data);
            out.mark(313);
            Some(())
        }),
        ("pivotFields", |node, out| {
            list(node, "pivotField", [287, 288], out, field)
        }),
        ("rowFields", |node, out| fields(node, [309, 310], out)),
        ("rowItems", |node, out| {
            list(node, "i", [299, 300], out, line)
        }),
        ("colFields", |node, out| fields(node, [311, 312], out)),
        ("colItems", |node, out| {
            list(node, "i", [301, 302], out, line)
        }),
        ("pageFields", |node, out| {
            list(node, "pageField", [291, 292], out, page)
        }),
        ("dataFields", |node, out| {
            list(node, "dataField", [295, 296], out, data_field)
        }),
        ("formats", |node, out| {
            list(node, "format", [305, 306], out, format)
        }),
        ("conditionalFormats", |node, out| {
            list(node, "conditionalFormat", [560, 561], out, conditional)
        }),
        ("chartFormats", |node, out| {
            list(node, "chartFormat", [483, 484], out, chart_format)
        }),
        ("pivotTableStyleInfo", |node, out| {
            let mut given = Given::new(node);
            let mut data = Vec::new();
            data.u16(given.flags(STYLE) as u16);
            data.wide_or_none(given.text("name").as_deref());
            given.done()?;
            out.put(513, &data);
            Some(())
        }),
        ("filters", |node, out| {
            list(node, "filter", [599, 600], out, filter)
        }),
        ("extLst", |_, _| Some(())),
    ];
    let known = |node: &Node| order.iter().any(|(name, _)| node.is(name));
    if !root.nodes().all(known) {
        return None;
    }
    root.child("location")?;
    for (name, make) in order {
        for node in root.all(name) {
            make(node, &mut out)?;
        }
    }
    for (uri, node) in extensions(root) {
        match (uri, node) {
            (VIEW_EXT, Some(node)) => *unknown |= view_extension(node, &mut out).is_none(),
            (LAYOUT, Some(node)) => *unknown |= Given::new(node).done().is_none(),
            _ => *unknown |= !NOTES.contains(&uri),
        }
    }
    out.mark(315);
    Some(out.0)
}

fn view(root: &Node) -> Option<Vec<u8>> {
    let mut given = Given::new(root);
    let mut flags = given.flags(VIEW);
    let indent: u32 = given.number("indent", 1)?;
    flags |= u128::from(u8::try_from(indent).ok().filter(|n| *n < 0x80)?) << INDENT;
    let mut texts = Vec::new();
    for (name, bit, there) in VIEW_TEXTS {
        let text = given.text(name);
        if text.is_some() == *there {
            flags |= 1 << bit;
        }
        if let Some(text) = text {
            texts.wide(&text);
        }
    }
    let mut data = vec![given.number("createdVersion", 0)?];
    data.extend(&flags.to_le_bytes()[..11]);
    data.push(if is_set(root, "dataOnRows", false) {
        1
    } else {
        2
    });
    given.get("dataOnRows");
    data.push(given.number("pageWrap", 0)?);
    data.push(given.number("updatedVersion", 0)?);
    data.push(given.number("minRefreshableVersion", 0)?);
    let position: i32 = given.number("dataPosition", -1)?;
    data.i32(position);
    data.u16(given.number("autoFormatId", 1)?);
    data.u16(0);
    data.u32(given.number("chartFormat", 0)?);
    data.u32(given.number("cacheId", 0)?);
    data.wide(&given.text("name")?);
    data.extend(texts);
    given.done()?;
    Some(data)
}

fn view_extension(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut flags = u32::from(is_set(node, "fillDownLabelsDefault", false));
    given.get("fillDownLabelsDefault");
    if !is_set(node, "hideValuesRow", false) {
        flags |= 1 << 4;
    }
    given.get("hideValuesRow");
    let mut data = Vec::new();
    data.u32(0);
    data.u32(flags);
    data.push(0);
    data.wide_or_none(given.text("altText").as_deref());
    data.wide_or_none(given.text("altTextSummary").as_deref());
    data.wide_or_none(None);
    out.newer(|out| {
        out.put(1062, &data);
        out.mark(1063);
    });
    given.done().filter(|()| node.nodes().next().is_none())
}

fn field(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let axis = match given.get("axis") {
        Some(name) => 1 << AXES.iter().position(|a| *a == name).filter(|a| *a < 3)?,
        None => 0,
    };
    let is_data = is_set(node, "dataField", false);
    given.get("dataField");
    let mut look = given.flags(FIELD_LOOK) as u32;
    let mut flags = given.flags(FIELD) as u32;
    if look & OWN_SUBTOTALS == 0 && is_set(node, "defaultSubtotal", true) {
        look |= 1;
    }
    given.get("defaultSubtotal");
    let [sorted, upwards] = SORTED;
    match given.get("sortType") {
        None | Some("manual") => {}
        Some("ascending") => flags |= 1 << sorted | 1 << upwards,
        Some("descending") => flags |= 1 << sorted,
        Some(_) => return None,
    }
    let mut texts = Vec::new();
    for (name, bit) in [("name", 21), ("subtotalCaption", 22)] {
        if let Some(text) = given.text(name) {
            look |= 1 << bit;
            texts.wide(&text);
        }
    }
    let mut data = vec![axis | u8::from(is_data) << 3];
    data.extend(&look.to_le_bytes()[..3]);
    data.u32(given.number("numFmtId", 0)?);
    data.u32(flags);
    data.i32(given.number("itemPageCount", USUAL_SHOWN)?);
    data.i32(given.number("rankBy", -1)?);
    data.extend(texts);
    given.done()?;
    out.put(285, &data);
    for inner in node.nodes() {
        match inner.tag.name.as_str() {
            "items" => list(inner, "item", [283, 284], out, item)?,
            "autoSortScope" => {
                out.mark(459);
                rule(only(inner, "pivotArea")?, out)?;
                out.mark(460);
            }
            "extLst" => {}
            _ => return None,
        }
    }
    for (uri, node) in extensions(node) {
        let node = node.filter(|_| uri == FIELD_EXT)?;
        let mut given = Given::new(node);
        given.get("fillDownLabels");
        given.done()?;
        let mut data = Vec::new();
        data.u32(0);
        data.u32(u32::from(is_set(node, "fillDownLabels", false)));
        data.u32(0);
        out.newer(|out| out.put(1061, &data));
    }
    out.mark(286);
    Some(())
}

fn item(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = vec![given.word("t", &ITEM_TYPES)? as u8];
    let mut flags = given.flags(ITEM) as u16;
    let name = given.text("n");
    flags |= u16::from(name.is_some()) << 4;
    data.u16(flags);
    data.i32(given.number("x", -1)?);
    if let Some(name) = name {
        data.wide(&name);
    }
    given.done()?;
    out.put(282, &data);
    out.mark(281);
    Some(())
}

fn fields(node: &Node, kinds: [u16; 2], out: &mut Records) -> Option<()> {
    let mut data = Vec::new();
    data.u32(node.nodes().count() as u32);
    for field in node.nodes() {
        let mut given = Given::new(field);
        data.i32(given.number("x", 0)?);
        given.done().filter(|()| field.is("field"))?;
    }
    out.put(kinds[0], &data);
    out.mark(kinds[1]);
    Some(())
}

fn line(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let kind = given.word("t", &ITEM_TYPES)? as u8;
    let mut places = Vec::new();
    for item in node.nodes() {
        let mut given = Given::new(item);
        places.i32(given.number("v", 0)?);
        given.done().filter(|()| item.is("x"))?;
    }
    let mut data = Vec::new();
    data.u16(given.number("r", 0)?);
    data.extend([kind, 0]);
    data.u32(places.len() as u32 / 4);
    data.u32(given.number("i", 0)?);
    given.done()?;
    out.put(297, &data);
    if !places.is_empty() {
        out.put(388, &places);
        out.mark(389);
    }
    out.mark(298);
    Some(())
}

fn page(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.i32(given.number("fld", 0)?);
    data.u32(given.number("item", ALL_ITEMS)?);
    let hierarchy: i32 = given.number("hier", -1)?;
    // Only a cube has any; some programs write none as 0.
    (hierarchy <= 0).then_some(())?;
    data.i32(-1);
    data.push(0);
    given.done()?;
    out.put(289, &data);
    out.mark(290);
    Some(())
}

fn data_field(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u32(given.number("fld", 0)?);
    data.u32(given.word("subtotal", &FUNCTIONS)? as u32);
    data.u32(given.word("showDataAs", &SHOWN[..9])? as u32);
    data.i32(given.number("baseField", -1)?);
    data.u32(given.number("baseItem", 0x0010_0100)?);
    data.u32(given.number("numFmtId", 0)?);
    let name = given.text("name");
    data.push(u8::from(name.is_some()));
    if let Some(name) = name {
        data.wide(&name);
    }
    given.done()?;
    out.put(293, &data);
    if !node.nodes().all(|n| n.is("extLst")) {
        return None;
    }
    for (uri, node) in extensions(node) {
        let node = node.filter(|_| uri == DATA_EXT)?;
        let mut given = Given::new(node);
        let shown = given.word("pivotShowAs", &SHOWN).filter(|s| *s >= 9)?;
        given.done()?;
        let mut data = Vec::new();
        data.u32(0);
        data.u32(shown as u32);
        data.i32(-1);
        data.push(0);
        out.newer(|out| out.put(1044, &data));
    }
    out.mark(294);
    Some(())
}

/// The cells of a table a format, a sort or a formula is about.
fn rule(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.i32(given.number("field", -1)?);
    data.push(match given.get("type") {
        None => 1,
        Some("topEnd") => 6,
        Some(name) => AREA_TYPES.iter().position(|t| *t == name)? as u8,
    });
    let mut flags = given.flags(AREA) as u8;
    let offset = match given.get("offset") {
        Some(text) => Some(rect(text)?),
        None => None,
    };
    flags |= u8::from(offset.is_some()) << 6;
    data.push(flags);
    let axis = match given.get("axis") {
        Some(name) => 1 << AXES.iter().position(|a| *a == name)?,
        None => 0,
    };
    let position: u8 = given.number("fieldPosition", 0xFF)?;
    data.u16(axis | u16::from(position) << 4);
    if let Some(offset) = offset {
        data.range(offset);
    }
    given.done()?;
    out.put(247, &data);
    if node.nodes().next().is_some() {
        list(
            only(node, "references")?,
            "reference",
            [249, 250],
            out,
            reference,
        )?;
    }
    out.mark(248);
    Some(())
}

fn reference(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    // -2, where the values are, is said without a sign.
    data.u32(given.number("field", u32::MAX)?);
    given.get("count");
    data.u32(node.nodes().count() as u32);
    let kinds = given.flags(RULE_SUBTOTALS) as u16;
    data.u16(if kinds == 0 { 1 } else { kinds });
    data.push(u8::from(is_set(node, "selected", true)));
    given.get("selected");
    given.done()?;
    out.put(251, &data);
    for item in node.nodes() {
        let mut given = Given::new(item);
        let mut data = Vec::new();
        data.u32(given.number("v", 0)?);
        given.done().filter(|()| item.is("x"))?;
        out.put(382, &data);
        out.mark(383);
    }
    out.mark(252);
    Some(())
}

fn format(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u16(match given.get("action") {
        None | Some("formatting") => 1,
        Some("blank") => 0,
        Some(_) => return None,
    });
    data.u32(given.number("dxfId", u32::MAX)?);
    given.done()?;
    out.put(303, &data);
    rule(only(node, "pivotArea")?, out)?;
    out.mark(304);
    Some(())
}

fn conditional(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u32(given.word("scope", &SCOPES)? as u32);
    data.u32(given.word("type", &RULE_TYPES)? as u32);
    data.u32(given.number("priority", 0)?);
    given.done()?;
    out.put(558, &data);
    list(
        only(node, "pivotAreas")?,
        "pivotArea",
        [641, 642],
        out,
        rule,
    )?;
    out.mark(559);
    Some(())
}

fn chart_format(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u32(given.number("chart", 0)?);
    data.u32(given.number("format", 0)?);
    data.u32(u32::from(is_set(node, "series", false)));
    given.get("series");
    given.done()?;
    out.put(481, &data);
    rule(only(node, "pivotArea")?, out)?;
    out.mark(482);
    Some(())
}

fn filter(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u32(given.number("fld", 0)?);
    data.i32(-1);
    let kind = given.get("type")?;
    data.u32(FILTERS.iter().position(|f| *f == kind)? as u32 + 1);
    data.i32(given.number("evalOrder", 0)?);
    data.u32(given.number("id", 0)?);
    data.i32(given.number("iMeasureFld", -1)?);
    data.i32(-1);
    let mut there = 0_u16;
    let mut texts = Vec::new();
    for (at, name) in ["name", "description", "stringValue1", "stringValue2"]
        .into_iter()
        .enumerate()
    {
        if let Some(text) = given.text(name) {
            there |= 1 << at;
            texts.wide(&text);
        }
    }
    data.u16(there);
    data.extend(texts);
    given.done()?;
    out.put(601, &data);
    for inner in node.nodes() {
        match inner.tag.name.as_str() {
            "autoFilter" => {
                let known = ["filters", "customFilters", "top10", "dynamicFilter"];
                let columns = || inner.nodes().flat_map(Node::nodes);
                if !columns().all(|n| known.iter().any(|k| n.is(k))) {
                    return None;
                }
                let mut lost = Lost::default();
                rules::filter(inner, out, &mut lost)?;
                lost.0.is_empty().then_some(())?;
            }
            "extLst" => {}
            _ => return None,
        }
    }
    for (uri, node) in extensions(node) {
        let node = node.filter(|_| uri == FILTER_EXT)?;
        let mut given = Given::new(node);
        given.get("useWholeDay");
        given.done()?;
        let whole = is_set(node, "useWholeDay", false);
        out.put(35, &[3, 15, 0, 0]);
        out.put(2079, &[u8::from(whole)]);
        out.mark(36);
    }
    out.mark(602);
    Some(())
}

// The caches.

/// A cache's definition, and what its records have for each field.
fn cache(root: &Node, from: f64, unknown: &mut bool) -> Option<(Vec<u8>, Vec<Stored>)> {
    if !root.is("pivotCacheDefinition") {
        return None;
    }
    let known = ["cacheSource", "cacheFields", "calculatedItems", "extLst"];
    if !root.nodes().all(|n| known.iter().any(|k| n.is(k))) {
        return None;
    }
    let mut out = Records::default();
    out.put(179, &cache_head(root)?);
    source(root.child("cacheSource")?, &mut out)?;
    let list = root.child("cacheFields")?;
    let mut names = PivotNames::default();
    let mut texts = Vec::new();
    for field in list.nodes() {
        let name = unescape_excel(field.get("name")?).into_owned();
        names.fields.push(name);
        texts.push(item_texts(field));
    }
    let mut links = Links::default();
    links.pivot = Some(names);
    let mut stored = Vec::new();
    let mut data = Vec::new();
    data.u32(list.nodes().count() as u32);
    out.put(181, &data);
    for field in list.nodes() {
        cache_field(field, from, &mut links, &mut stored, &mut out)?;
    }
    out.mark(182);
    if let Some(list) = root.child("calculatedItems") {
        if let Some(names) = &mut links.pivot {
            names.items = Some((texts, 0));
        }
        let mut data = Vec::new();
        data.u32(list.nodes().count() as u32);
        out.put(243, &data);
        for item in list.nodes() {
            calculated_item(item, &mut links, &mut out)?;
        }
        out.mark(244);
    }
    for (uri, node) in extensions(root) {
        match (uri, node) {
            (CACHE_EXT, Some(node)) => {
                let mut given = Given::new(node);
                let id: u32 = given.number("pivotCacheId", 0)?;
                *unknown |= given.done().is_none() || node.nodes().next().is_some();
                let mut data = vec![0; 5];
                data.u32(id);
                out.newer(|out| {
                    out.put(1066, &data);
                    out.mark(1067);
                });
            }
            (REFRESH_EXT, Some(node)) => {
                let on = !matches!(node.text().trim(), "0" | "false");
                out.put(35, &[0x4A, 0, 2, 0]);
                out.put(5132, &[u8::from(on)]);
                out.mark(36);
            }
            _ => *unknown |= !NOTES.contains(&uri),
        }
    }
    out.mark(180);
    Some((out.0, stored))
}

fn cache_head(root: &Node) -> Option<Vec<u8>> {
    let mut given = Given::new(root);
    let mut data = vec![
        given.number("refreshedVersion", 0)?,
        given.number("minRefreshableVersion", 0)?,
        given.number("createdVersion", 0)?,
        given.flags(CACHE) as u8,
    ];
    data.i32(given.number("missingItemsLimit", -1)?);
    data.f64(given.float("refreshedDate")?.unwrap_or(0.));
    let (by, relation) = (given.text("refreshedBy"), given.get("r:id"));
    let mut more = u8::from(by.is_some()) | u8::from(relation.is_some()) << 1;
    for (name, bit) in [("supportSubquery", 2), ("supportAdvancedDrill", 3)] {
        given.get(name);
        more |= u8::from(is_set(root, name, false)) << bit;
    }
    data.push(more);
    data.u32(given.number("recordCount", 0)?);
    if let Some(by) = &by {
        data.wide(by);
    }
    if let Some(relation) = relation {
        data.wide(relation);
    }
    if by.is_none() {
        data.u32(0);
    }
    given.done()?;
    Some(data)
}

/// Whether the connection a cache takes its values from, should it be one,
/// is among those written.
fn has_source(root: &Node, connections: &HashSet<u32>) -> bool {
    let id = root
        .child("cacheSource")
        .and_then(|s| s.get("connectionId"));
    id.is_none_or(|id| id == "0" || id.parse().is_ok_and(|id| connections.contains(&id)))
}

fn source(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let kind = given.get("type")?;
    let connection: u32 = given.number("connectionId", 0)?;
    given.done()?;
    if kind == "external" && connection != 0 && node.nodes().next().is_none() {
        out.put(
            185,
            &[1_u32.to_le_bytes(), connection.to_le_bytes()].concat(),
        );
        out.mark(186);
        return Some(());
    }
    let inner = node.nodes().next().filter(|_| node.nodes().count() == 1)?;
    let mut data = Vec::new();
    data.u32(if kind == "consolidation" { 2 } else { 0 });
    data.u32(connection);
    out.put(185, &data);
    match (kind, inner.tag.name.as_str()) {
        ("worksheet", "worksheetSource") => {
            let mut given = Given::new(inner);
            out.put(187, &place(&mut given)?);
            given.done()?;
            out.mark(188);
        }
        ("consolidation", "consolidation") => {
            let mut given = Given::new(inner);
            given.get("autoPage");
            given.done()?;
            out.put(207, &[u8::from(is_set(inner, "autoPage", true)), 0]);
            for part in inner.nodes() {
                match part.tag.name.as_str() {
                    "pages" => list(part, "page", [209, 210], out, |node, out| {
                        list(node, "pageItem", [211, 212], out, |node, out| {
                            let mut given = Given::new(node);
                            let mut data = Vec::new();
                            data.wide(&given.text("name")?);
                            given.done()?;
                            out.put(213, &data);
                            out.mark(214);
                            Some(())
                        })
                    })?,
                    "rangeSets" => list(part, "rangeSet", [215, 216], out, |node, out| {
                        let mut given = Given::new(node);
                        let mut data = Vec::new();
                        for name in ["i1", "i2", "i3", "i4"] {
                            data.u32(given.number(name, u32::MAX)?);
                        }
                        data.extend(place(&mut given)?);
                        given.done()?;
                        out.put(217, &data);
                        out.mark(218);
                        Some(())
                    })?,
                    _ => return None,
                }
            }
            out.mark(208);
        }
        _ => return None,
    }
    out.mark(186);
    Some(())
}

/// A range of cells or a name, on a sheet or in another workbook.
fn place(given: &mut Given) -> Option<Vec<u8>> {
    let (sheet, book) = (given.text("sheet"), given.get("r:id"));
    let (name, range) = (given.text("name"), given.get("ref"));
    // One of the names Excel has itself has a flag for it.
    if name.as_ref().is_some_and(|n| n.starts_with("_xlnm.")) {
        return None;
    }
    let there = u8::from(book.is_some()) | u8::from(sheet.is_some()) << 1;
    let mut data = vec![u8::from(name.is_some()), 0, there];
    if let Some(sheet) = &sheet {
        data.wide(sheet);
    }
    if let Some(book) = book {
        data.wide(book);
    }
    match (name, range) {
        (Some(name), _) => data.wide(&name),
        (None, Some(range)) => data.range(rect(range)?),
        (None, None) => return None,
    }
    Some(data)
}

/// What the items of a field are called: the groups of one that has them,
/// and otherwise its values.
fn item_texts(field: &Node) -> Vec<Option<String>> {
    let groups = field
        .child("fieldGroup")
        .and_then(|g| g.child("groupItems"))
        .filter(|g| g.nodes().next().is_some());
    let list = groups.or_else(|| field.child("sharedItems"));
    let text = |item: &Node| {
        let value = item.get("v")?;
        match item.tag.name.as_str() {
            "s" => Some(unescape_excel(value).into_owned()),
            "n" => Some(value.to_owned()),
            "b" => Some(
                if is_set(item, "v", false) {
                    "TRUE"
                } else {
                    "FALSE"
                }
                .to_owned(),
            ),
            _ => None,
        }
    };
    list.into_iter().flat_map(Node::nodes).map(text).collect()
}

/// The tokens of a formula and what it names.
fn formula(links: &mut Links, text: &str) -> Option<(Tokens, Vec<PivotName>)> {
    let cell = Place::Cell {
        sheet: 0,
        at: (0, 0),
    };
    let tokens = links.compile(text.trim_start_matches('='), cell);
    let names = std::mem::take(&mut links.pivot.as_mut()?.found);
    Some((tokens?, names))
}

/// The records of what a formula names.
fn formula_names(names: &[PivotName], out: &mut Records) {
    if names.is_empty() {
        return;
    }
    out.put(253, &(names.len() as u32).to_le_bytes());
    for name in names {
        let mut data = Vec::new();
        data.i32(match name {
            PivotName::Field(field) => *field as i32,
            PivotName::Item { .. } => -1,
        });
        data.extend([1, 0]);
        out.put(255, &data);
        if let PivotName::Item { field, kind, place } = name {
            out.put(257, &1_u32.to_le_bytes());
            let mut data = vec![*kind];
            data.u32(*field as u32);
            data.i32(*place);
            out.put(259, &data);
            out.mark(260);
            out.mark(258);
        }
        out.mark(256);
    }
    out.mark(254);
}

fn cache_field(
    node: &Node,
    from: f64,
    links: &mut Links,
    stored: &mut Vec<Stored>,
    out: &mut Records,
) -> Option<()> {
    if !node.is("cacheField") {
        return None;
    }
    let mut given = Given::new(node);
    let mut flags = given.flags(CACHE_FIELD) as u16;
    let caption = given.text("caption");
    flags |= u16::from(caption.is_some()) << 3;
    let formula = match given.text("formula") {
        Some(text) => Some(formula(links, &text)?),
        None => None,
    };
    flags |= u16::from(formula.is_some()) << 8;
    let mut data = Vec::new();
    data.u16(flags);
    data.u32(given.number("numFmtId", 0)?);
    data.extend(given.number("sqlType", 0_i16)?.to_le_bytes());
    // Those are of a server's cube.
    for name in ["hierarchy", "level", "mappingCount"] {
        given.number(name, 0_u32).filter(|n| *n == 0)?;
        data.u32(0);
    }
    data.wide(&given.text("name")?);
    given.done()?;
    if let Some(caption) = caption {
        data.wide(&caption);
    }
    if let Some((tokens, _)) = &formula {
        tokens.put(&mut data);
    }
    out.put(183, &data);
    if let Some((_, names)) = &formula {
        formula_names(names, out);
    }
    let mut held = Stored::Text;
    for inner in node.nodes() {
        match inner.tag.name.as_str() {
            "sharedItems" => held = shared_items(inner, from, out)?,
            "fieldGroup" => field_group(inner, from, out)?,
            _ => return None,
        }
    }
    if flags & 1 << 2 != 0 {
        stored.push(held);
    }
    out.mark(184);
    Some(())
}

fn shared_items(node: &Node, from: f64, out: &mut Records) -> Option<Stored> {
    let mut given = Given::new(node);
    // Excel writes the eleventh flag of every field.
    let mut flags = given.flags(SHARED) as u16 | 1 << 10;
    given.get("count");
    let numbers = [given.float("minValue")?, given.float("maxValue")?];
    let dates = ["minDate", "maxDate"].map(|name| given.get(name));
    given.done()?;
    let ends = match (numbers, dates) {
        ([Some(least), Some(most)], [None, None]) if flags & DATES == 0 => Some([least, most]),
        ([None, None], [Some(least), Some(most)]) if flags & DATES != 0 => {
            Some([cache_date(least)? - from, cache_date(most)? - from])
        }
        ([None, None], [None, None]) => None,
        _ => return None,
    };
    let count = node.nodes().count();
    let mut data = Vec::new();
    if ends.is_some() {
        flags |= BOUNDS;
    }
    data.u16(flags);
    data.u32(count as u32);
    for end in ends.into_iter().flatten() {
        data.f64(end);
    }
    out.put(189, &data);
    for item in node.nodes() {
        value(item, out)?;
    }
    out.mark(190);
    Some(Stored::of(flags, count))
}

/// The number of a value's record, and what it holds.
fn value_of(given: &mut Given) -> Option<(u16, Vec<u8>)> {
    let mut data = Vec::new();
    let name = given.node.tag.name.as_str();
    if name == "m" {
        return Some((20, data));
    }
    let text = given.get("v")?;
    let kind = match name {
        "n" => {
            let value: f64 = text.trim().parse().ok()?;
            data.f64(Some(value).filter(|v| v.is_finite())?);
            21
        }
        "b" => {
            data.push(u8::from(!matches!(text, "0" | "false")));
            22
        }
        "e" => {
            data.push(ERRORS.iter().find(|(name, _)| *name == text)?.1);
            23
        }
        "s" => {
            data.wide(&unescape_excel(text));
            24
        }
        "d" => {
            date(text, &mut data)?;
            25
        }
        _ => return None,
    };
    Some((kind, data))
}

fn value(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let (mut kind, mut data) = value_of(&mut given)?;
    let mut more = 0_u16;
    for (at, name) in ["u", "f"].into_iter().enumerate() {
        given.get(name);
        more |= u16::from(is_set(node, name, false)) << at;
    }
    given.done()?;
    if node.nodes().next().is_some() {
        return None;
    }
    if more != 0 {
        kind += 7;
        data.u16(more);
        data.u32(0);
    }
    out.put(kind, &data);
    Some(())
}

/// A date and time as `2024-01-15T00:00:00`.
pub(in crate::binary) fn date(text: &str, out: &mut Vec<u8>) -> Option<()> {
    let (day, time) = text.split_once('T').unwrap_or((text, "00:00:00"));
    let mut day = day.split('-').map(|n| n.parse::<u16>().ok());
    let (year, month, day) = (day.next()??, day.next()??, day.next()??);
    let time = time.split(['.', 'Z']).next()?;
    let mut time = time.split(':').map(|n| n.parse::<u8>().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    let whole = (1..=12).contains(&month) && (1..=31).contains(&day);
    (whole && hour < 24 && minute < 60 && second < 60).then_some(())?;
    out.u16(year);
    out.u16(month);
    out.extend([day as u8, hour, minute, second]);
    Some(())
}

/// How a field groups the values of another.
fn field_group(node: &Node, from: f64, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.i32(given.number("par", -1)?);
    data.i32(given.number("base", -1)?);
    given.done()?;
    out.put(219, &data);
    for inner in node.nodes() {
        match inner.tag.name.as_str() {
            "rangePr" => {
                let mut given = Given::new(inner);
                let mut flags = 0;
                for (at, name) in ["autoStart", "autoEnd"].into_iter().enumerate() {
                    given.get(name);
                    flags |= u8::from(is_set(inner, name, true)) << at;
                }
                let by = given.word("groupBy", &GROUPS)?;
                let numbers = [given.float("startNum")?, given.float("endNum")?];
                let dates = ["startDate", "endDate"].map(|name| given.get(name));
                let ends = if dates == [None, None] {
                    numbers.map(|n| n.unwrap_or(0.))
                } else {
                    flags |= 4;
                    [cache_date(dates[0]?)? - from, cache_date(dates[1]?)? - from]
                };
                let mut data = vec![by as u8, flags];
                for end in ends {
                    data.f64(end);
                }
                data.f64(given.float("groupInterval")?.unwrap_or(1.));
                given.done()?;
                out.put(223, &data);
                out.mark(224);
            }
            "discretePr" => list(inner, "x", [225, 226], out, |node, out| {
                let mut given = Given::new(node);
                let place: u32 = given.number("v", 0)?;
                given.done()?;
                out.put(26, &place.to_le_bytes());
                Some(())
            })?,
            "groupItems" => {
                let mut data = Vec::new();
                data.u32(inner.nodes().count() as u32);
                out.put(221, &data);
                for item in inner.nodes() {
                    value(item, out)?;
                }
                out.mark(222);
            }
            _ => return None,
        }
    }
    out.mark(220);
    Some(())
}

fn calculated_item(node: &Node, links: &mut Links, out: &mut Records) -> Option<()> {
    if !node.is("calculatedItem") {
        return None;
    }
    let area = only(node, "pivotArea")?;
    let own = area.child("references")?.nodes().next()?;
    if let Some((_, field)) = links.pivot.as_mut()?.items.as_mut() {
        *field = own.get("field")?.parse().ok()?;
    }
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.i32(given.number("field", -1)?);
    let (tokens, names) = formula(links, &given.text("formula")?)?;
    tokens.put(&mut data);
    given.done()?;
    out.put(245, &data);
    rule(area, out)?;
    formula_names(&names, out);
    out.mark(246);
    Some(())
}

/// The records of a cache whose fields have what `stored` says, read as a
/// stream: there may be as many as rows of a sheet.
fn records<R: BufRead>(mut pull: Pull<R>, stored: &[Stored]) -> Option<Vec<u8>> {
    let mut rows = Records::default();
    let mut count = 0_u32;
    loop {
        match pull.next() {
            Item::Open(tag) if tag.name == "pivotCacheRecords" => {}
            Item::Open(tag) if tag.name == "r" => {
                let row = pull.node(tag);
                pull.refill();
                record(&row, stored, &mut rows)?;
                count += 1;
            }
            Item::Open(_) => return None,
            Item::Close | Item::Text(_) => {}
            Item::Over => break,
        }
    }
    if pull.damaged {
        return None;
    }
    let mut out = Records::default();
    out.put(193, &count.to_le_bytes());
    out.0.extend(rows.0);
    out.mark(194);
    Some(out.0)
}

fn record(row: &Node, stored: &[Stored], out: &mut Records) -> Option<()> {
    let mut all = Vec::new();
    // Each value is of the kind its field has.
    let mut plain = true;
    let mut values = row.nodes();
    for one in stored {
        let node = values.next()?;
        let mut given = Given::new(node);
        let (kind, data) = if node.is("x") {
            let place: u32 = given.number("v", 0)?;
            (26, place.to_le_bytes().to_vec())
        } else {
            value_of(&mut given)?
        };
        given.done()?;
        let usual = match one {
            Stored::Listed => 26,
            Stored::Number => 21,
            Stored::Date => 25,
            Stored::Text => 24,
        };
        plain &= kind == usual;
        all.push((kind, data));
    }
    if values.next().is_some() {
        return None;
    }
    if plain {
        let data: Vec<u8> = all.into_iter().flat_map(|(_, data)| data).collect();
        out.put(33, &data);
    } else {
        out.mark(34);
        for (kind, data) in all {
            out.put(kind, &data);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::super::super::slicers::parsed;
    use super::*;

    fn fields(count: usize, formulas: &[String]) -> Node {
        let plain: String = (0..count)
            .map(|i| format!(r#"<cacheField name="f{i}"><sharedItems/></cacheField>"#))
            .collect();
        let own: String = formulas
            .iter()
            .enumerate()
            .map(|(i, f)| format!(r#"<cacheField name="own{i}" formula="{f}" databaseField="0"/>"#))
            .collect();
        let xml = format!(
            r#"<pivotCacheDefinition><cacheSource type="worksheet"><worksheetSource ref="A1:B2" sheet="S"/></cacheSource><cacheFields>{plain}{own}</cacheFields></pivotCacheDefinition>"#
        );
        parsed(&xml).unwrap()
    }

    /// Each name in a formula is looked for among all there are: a file
    /// can have thousands of both.
    #[test]
    fn many_names_among_many_fields_are_no_formula() {
        let started = std::time::Instant::now();
        let ordinary = fields(3, &["f0*'f1'+f2".into()]);
        assert!(cache(&ordinary, 0., &mut false).is_some());
        let last = vec!["f15999"; 1000].join("+");
        let crafted = fields(16_000, &vec![last; 40]);
        assert!(cache(&crafted, 0., &mut false).is_none());
        let took = started.elapsed();
        assert!(took.as_secs() < 30, "{took:?}");
    }
}
