//! Connections to data elsewhere and query tables as records: the way back
//! from `../connections.rs`.
//!
//! What no record says leaves out the connection it is said of, and a query
//! table goes with its connection.

use std::collections::{HashMap, HashSet};

use super::super::super::source::{is_set, part, whole};
use super::super::super::xml::Node;
use super::super::connections::{
    APPLIED, CELLS, CODE_PAGES, COLUMN_TYPES, CONNECTION, CREDENTIALS, CUBE, FIELD, FILE_TYPES,
    GROWS, GROWTH, NEWER, NEWER_EXT, OWN_LETTER, PAGE, PAGE_FORMATS, QUALIFIER, QUALIFIERS, QUERY,
    REFRESH, TEXT, is_kind, usual_page,
};
use super::pivots::{Given, only};
use super::records::{Put, Records};
use super::sorts::sorting;
use super::tokens::{Links, Place};
use crate::archive::Archive;

/// The connections of a workbook and its query tables, as far as they can
/// be written.
#[derive(Default)]
pub(super) struct Connections {
    list: Vec<Node>,
    /// The numbers of those.
    pub ids: HashSet<u32>,
    /// The part they are in, in lower case.
    part: Option<String>,
    /// The records of each query table, by its part's name in lower case.
    queries: HashMap<String, Vec<u8>>,
    /// Some are left out.
    pub lost: bool,
}

impl Connections {
    /// The parts of `kinds`, each with its type, that these are.
    pub(super) fn read(archive: &Archive, kinds: &[(String, String)]) -> Self {
        let mut out = Self::default();
        let of = |kind: &'static str| {
            let end = format!(".{kind}+xml");
            let parts = kinds.iter().filter(move |(_, k)| k.ends_with(&end));
            parts.map(|(name, _)| name)
        };
        // There is one list of them.
        for name in of("connections") {
            let root = part(archive, name).filter(|_| out.part.is_none());
            let Some(root) = root else {
                out.lost = true;
                continue;
            };
            for node in root.nodes() {
                let mut scratch = Records::default();
                let id = whole::<u32>(node, "id").filter(|id| *id > 0);
                match id.filter(|_| connection(node, &mut scratch, None).is_some()) {
                    Some(id) if out.ids.insert(id) => out.list.push(node.clone()),
                    _ => out.lost = true,
                }
            }
            if !out.list.is_empty() {
                out.part = Some(name.to_ascii_lowercase());
            }
        }
        for name in of("queryTable") {
            match part(archive, name).and_then(|root| query_table(&root, &out.ids)) {
                Some(records) => {
                    out.queries.insert(name.to_ascii_lowercase(), records);
                }
                None => out.lost = true,
            }
        }
        out
    }

    pub(super) fn has(&self, part: &str) -> bool {
        let part = part.to_ascii_lowercase();
        self.part.as_ref() == Some(&part) || self.queries.contains_key(&part)
    }

    pub(super) fn query(&self, part: &str) -> &[u8] {
        let records = self.queries.get(&part.to_ascii_lowercase());
        records.map_or(&[], Vec::as_slice)
    }

    /// The part with all connections, and whether a parameter's cell could
    /// not be said: that one is asked for.
    pub(super) fn records(&self, links: &mut Links) -> (Vec<u8>, bool) {
        let mut out = Records::default();
        let mut cells = Cells { links, lost: false };
        out.mark(429);
        for node in &self.list {
            let mut one = Records::default();
            if connection(node, &mut one, Some(&mut cells)).is_some() {
                out.0.extend(one.0);
            }
        }
        out.mark(430);
        (out.0, cells.lost)
    }
}

/// What the cells of parameters are written with, once the sheets are
/// known.
struct Cells<'a> {
    links: &'a mut Links,
    lost: bool,
}

/// One of the words `words`, or the one there is without any said.
fn word(given: &mut Given, name: &'static str, words: &[&str], usual: usize) -> Option<usize> {
    match given.get(name) {
        Some(text) => words.iter().position(|w| *w == text),
        None => Some(usual),
    }
}

fn connection(node: &Node, out: &mut Records, mut cells: Option<&mut Cells>) -> Option<()> {
    if !node.is("connection") {
        return None;
    }
    let mut given = Given::new(node);
    let kind: u32 = given.number("type", 0)?;
    if !is_kind(kind) {
        return None;
    }
    let mut data = vec![
        given.number("refreshedVersion", 0)?,
        given.number("minRefreshableVersion", 0)?,
        2 - given.flag("savePassword"),
        0,
    ];
    data.u16(given.number("interval", 0)?);
    data.u16(given.flags(CONNECTION) as u16);
    let name = given.text("name")?;
    let [file, list, about, sign] =
        ["sourceFile", "odcFile", "description", "singleSignOnId"].map(|name| given.text(name));
    // The bit of the name is always set.
    let mut there = 8;
    for (bit, text) in [(0, &file), (1, &list), (2, &about), (4, &sign)] {
        there |= u16::from(text.is_some()) << bit;
    }
    data.u16(there);
    data.u32(kind);
    data.u32(given.number("reconnectionMethod", 1)?);
    data.u32(given.number("id", 0)?);
    data.push(word(&mut given, "credentials", &CREDENTIALS, 0)? as u8);
    for text in [file, list, about, Some(name), sign].iter().flatten() {
        data.wide(text);
    }
    given.done()?;
    out.put(201, &data);
    let mut had = HashSet::new();
    let mut more = None;
    // In the order the records have.
    for name in ["dbPr", "olapPr", "webPr", "textPr", "parameters", "extLst"] {
        let mut all = node.all(name);
        let Some(child) = all.next() else {
            continue;
        };
        had.insert(name);
        if all.next().is_some() {
            return None;
        }
        match name {
            "dbPr" => database(child, out)?,
            "olapPr" => cube(child, out)?,
            "webPr" => page(child, out)?,
            "textPr" => text_file(child, out)?,
            "parameters" => {
                let mut given = Given::new(child);
                given.get("count");
                given.done()?;
                out.put(265, &(child.nodes().count() as u32).to_le_bytes());
                for node in child.nodes() {
                    out.put(267, &parameter(node, cells.as_deref_mut())?);
                    out.mark(268);
                }
                out.mark(266);
            }
            _ => more = Some(newer(child)?),
        }
    }
    if node
        .nodes()
        .any(|child| !had.contains(child.tag.name.as_str()))
    {
        return None;
    }
    // Cells of the data model are named only there.
    if kind == CELLS && more.is_none() {
        return None;
    }
    if let Some(more) = more {
        out.put(35, &[3, 15, 0, 0]);
        out.0.extend(more.0);
        out.mark(36);
    }
    out.mark(202);
    Some(())
}

/// What newer versions of Excel say of a connection.
fn newer(list: &Node) -> Option<Records> {
    let ext = only(list, "ext").filter(|ext| ext.get("uri") == Some(NEWER_EXT))?;
    let node = only(ext, "x15:connection")?;
    let mut given = Given::new(node);
    let mut data = vec![0; 4];
    data.push(given.flags(NEWER) as u8);
    let id = given.text("id").filter(|id| !id.is_empty());
    data.wide_or_none(id.as_deref());
    given.done()?;
    let mut out = Records::default();
    out.put(2109, &data);
    if node.nodes().next().is_some() {
        let mut given = Given::new(only(node, "x15:rangePr")?);
        let mut data = vec![0; 4];
        data.wide(&given.text("sourceName")?);
        given.done()?;
        out.put(2116, &data);
    }
    out.mark(2110);
    Some(out)
}

fn database(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = Vec::new();
    data.u32(given.number("commandType", 2)?);
    let connection = given.text("connection")?;
    let (command, server) = (given.text("command"), given.text("serverCommand"));
    given.done()?;
    data.push(u8::from(server.is_some()) | u8::from(command.is_some()) << 1);
    data.wide(&connection);
    for text in [command, server].into_iter().flatten() {
        data.wide(&text);
    }
    out.put(203, &data);
    out.mark(204);
    Some(())
}

fn cube(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut data = vec![given.flags(CUBE) as u8];
    data.u32(given.number("rowDrillCount", 1000)?);
    let local = given.text("localConnection");
    given.done()?;
    data.push(u8::from(local.is_some()));
    if let Some(local) = local {
        data.wide(&local);
    }
    out.put(205, &data);
    out.mark(206);
    Some(())
}

fn page(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let flags = given.flags(PAGE) as u16;
    let mut data = vec![word(&mut given, "htmlFormat", &PAGE_FORMATS, 0)? as u8];
    data.u16(flags);
    data.push(0);
    let [url, post, edit] = ["url", "post", "editPage"].map(|name| given.text(name));
    given.done()?;
    let mut there = 0;
    for (bit, text) in [(4, &url), (1, &post), (2, &edit)] {
        there |= if text.is_some() { bit } else { 0 };
    }
    data.push(there);
    for text in [url, post, edit].into_iter().flatten() {
        data.wide(&text);
    }
    out.put(261, &data);
    if node.nodes().next().is_some() {
        let tables = only(node, "tables")?;
        out.put(263, &(tables.nodes().count() as u32).to_le_bytes());
        for table in tables.nodes() {
            let mut given = Given::new(table);
            let mut data = Vec::new();
            match table.tag.name.as_str() {
                "m" => out.mark(20),
                "s" => {
                    data.wide(&given.text("v")?);
                    out.put(24, &data);
                }
                "x" => {
                    data.u32(given.number("v", 0)?);
                    out.put(26, &data);
                }
                _ => return None,
            }
            given.done()?;
        }
        out.mark(264);
    }
    out.mark(262);
    Some(())
}

fn text_file(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut flags = given.flags(TEXT) as u32 | 1 << 20;
    let file = word(&mut given, "fileType", &FILE_TYPES, 1)?;
    let page = match given.get("codePage") {
        // One Excel has no number for it takes for the usual one.
        Some(page) => {
            let page: u16 = page.trim().parse().ok().filter(|p| *p != 0)?;
            CODE_PAGES.iter().position(|p| *p == page)?
        }
        None => usual_page(file),
    };
    flags |= file as u32 | (page as u32) << 2;
    flags |= (word(&mut given, "qualifier", &QUALIFIERS, 0)? as u32) << QUALIFIER;
    let own = given.text("delimiter").filter(|text| !text.is_empty());
    let own = match own {
        Some(text) => {
            flags |= 1 << OWN_LETTER;
            let mut letters = text.encode_utf16();
            let first = letters.next()?;
            letters.next().is_none().then_some(first)?
        }
        None => 0,
    };
    let mut data = Vec::new();
    data.u32(flags);
    data.u16(own);
    data.u32(given.number("firstRow", 1)?);
    for (name, usual) in [("decimal", '.'), ("thousands", ',')] {
        let text = given.text(name);
        let mut letters = text.as_deref().unwrap_or_default().chars();
        let letter = letters.next().unwrap_or(usual);
        if letters.next().is_some() {
            return None;
        }
        data.push(u8::try_from(letter).ok()?);
    }
    data.wide(&given.text("sourceFile").unwrap_or_default());
    given.done()?;
    out.put(538, &data);
    if node.nodes().next().is_some() {
        let fields = only(node, "textFields")?;
        let mut given = Given::new(fields);
        given.get("count");
        given.done()?;
        out.put(540, &(fields.nodes().count() as u32).to_le_bytes());
        for field in fields.nodes() {
            let mut given = Given::new(field);
            let mut data = Vec::new();
            data.u32(word(&mut given, "type", &COLUMN_TYPES, 0)? as u32);
            data.u32(given.number("position", 0)?);
            given.done().filter(|()| field.is("textField"))?;
            out.put(542, &data);
        }
        out.mark(541);
    }
    out.mark(539);
    Some(())
}

/// A value of a query that is given when it runs.
fn parameter(node: &Node, cells: Option<&mut Cells>) -> Option<Vec<u8>> {
    let mut given = Given::new(node);
    let kind = word(&mut given, "parameterType", &["prompt", "value", "cell"], 0)?;
    let again = given.flag("refreshOnChange") << 3;
    let sql: i16 = given.number("sqlType", 0)?;
    let name = given.text("name").unwrap_or_default();
    let (prompt, cell) = (given.text("prompt"), given.text("cell"));
    let values = ["double", "string", "boolean", "integer"].map(|name| given.text(name));
    given.done().filter(|()| node.is("parameter"))?;
    let head = |kind: usize, more: u32| {
        let mut data = vec![kind as u8 | again, 0];
        data.extend(sql.to_le_bytes());
        data.u32(more);
        data.wide(&name);
        data
    };
    let asked = || {
        let mut data = head(0, u32::from(prompt.is_some()));
        if let Some(prompt) = &prompt {
            data.wide(prompt);
        }
        data
    };
    Some(match (kind, values) {
        (0, _) => asked(),
        (1, [Some(number), None, None, None]) => {
            let mut data = head(1, 1);
            data.f64(number.trim().parse().ok().filter(|n: &f64| n.is_finite())?);
            data
        }
        (1, [None, Some(text), None, None]) => {
            let mut data = head(1, 2);
            data.wide(&text);
            data
        }
        (1, [None, None, Some(set), None]) => {
            let mut data = head(1, 4);
            data.push(u8::from(matches!(set.trim(), "1" | "true")));
            data
        }
        (1, [None, None, None, Some(number)]) => {
            let mut data = head(1, 0x800);
            data.f64(f64::from(number.trim().parse::<i32>().ok()?));
            data
        }
        (2, _) => {
            let cell = cell?;
            let Some(cells) = cells else {
                return Some(Vec::new());
            };
            match cells.links.compile(&cell, Place::Name { sheet: None }) {
                Some(tokens) => {
                    let mut data = head(2, 0);
                    tokens.put(&mut data);
                    data
                }
                None => {
                    cells.lost = true;
                    asked()
                }
            }
        }
        _ => return None,
    })
}

/// A query table; `None` when no record says something of it, or when it
/// has none of the connections `there`.
fn query_table(root: &Node, there: &HashSet<u32>) -> Option<Vec<u8>> {
    let mut given = Given::new(root);
    let mut flags = given.flags(QUERY) as u32;
    flags |= (word(&mut given, "growShrinkType", &GROWTH, 1)? as u32) << GROWS;
    for (bit, name) in APPLIED {
        flags |= u32::from(given.flag(name)) << bit;
    }
    let connection = given.number("connectionId", 0)?;
    if !there.contains(&connection) {
        return None;
    }
    let mut data = Vec::new();
    data.u32(flags);
    data.u16(given.number("autoFormatId", 0)?);
    data.u32(connection);
    data.wide(&given.text("name")?);
    given.done().filter(|()| root.is("queryTable"))?;
    let mut out = Records::default();
    out.put(447, &data);
    if root.nodes().next().is_some() {
        refresh(only(root, "queryTableRefresh")?, &mut out)?;
    }
    out.mark(448);
    Some(out.0)
}

fn refresh(node: &Node, out: &mut Records) -> Option<()> {
    let mut given = Given::new(node);
    let mut flags = given.flags(REFRESH) as u16;
    // Three bits that are always alike.
    if flags & 1 != 0 {
        flags |= 6;
    }
    let version: u16 = given.number("minimumVersion", 0)?;
    flags |= Some(version).filter(|v| *v < 32)? << 5;
    let mut data = Vec::new();
    data.u16(flags);
    data.u32(given.number("nextId", 1)?);
    data.u16(given.number("unboundColumnsLeft", 0)?);
    data.u16(given.number("unboundColumnsRight", 0)?);
    given.done()?;
    out.put(449, &data);
    let mut parts = node.nodes();
    let fields = parts.next().filter(|n| n.is("queryTableFields"))?;
    out.put(455, &(fields.nodes().count() as u32).to_le_bytes());
    for field in fields.nodes() {
        let mut given = Given::new(field);
        let mut flags = given.flags(FIELD) as u32;
        let name = given.text("name");
        flags |= u32::from(name.is_some()) << 4;
        let mut data = Vec::new();
        data.u32(flags);
        data.u32(given.number("id", 0)?);
        data.u32(given.number("tableColumnId", 0)?);
        if let Some(name) = &name {
            data.wide(name);
        }
        given.done().filter(|()| field.is("queryTableField"))?;
        out.put(457, &data);
        out.mark(458);
    }
    out.mark(456);
    for part in parts {
        match part.tag.name.as_str() {
            "queryTableDeletedFields" => {
                out.put(451, &(part.nodes().count() as u32).to_le_bytes());
                for field in part.nodes() {
                    let mut data = Vec::new();
                    data.wide(&Given::new(field).text("name")?);
                    out.put(453, &data);
                    out.mark(454);
                }
                out.mark(452);
            }
            "sortState" => sorting(part, out)?,
            _ => return None,
        }
    }
    out.mark(450);
    Some(())
}

/// Whether `node`, a table, shows what a query gives.
pub(super) fn is_query(node: &Node) -> bool {
    node.get("tableType") == Some("queryTable")
}

/// A setting that is off unless it is said.
trait Flag {
    fn flag(&mut self, name: &'static str) -> u8;
}

impl Flag for Given<'_> {
    fn flag(&mut self, name: &'static str) -> u8 {
        self.get(name);
        u8::from(is_set(self.node, name, false))
    }
}
