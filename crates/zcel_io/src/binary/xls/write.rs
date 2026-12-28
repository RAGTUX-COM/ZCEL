//! Workbooks saved as .xls, for Excel 97 to 2003: the .xlsx package zcel
//! would save, said in the records of BIFF8 ([MS-XLS]) in a compound file.
//! It is the way back from `xls.rs`, and says things as Excel 365 does
//! when it saves one: what is newer than the format in records beside the
//! old ones, and what the format cannot say as the nearest it can.

mod about;
mod charts;
mod controls;
mod filter;
mod looks;
mod objects;
mod page;
mod pivots;
mod records;
mod rules;
mod shapes;
mod sheet;
mod styles;
mod tables;
mod tokens;

pub(super) use styles::PALETTE;

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Cursor, Write as _};

use super::super::source::{
    Link, Lost, Written, is_set, links, number, part, rect, rich_values, whole,
};
use super::super::xlsb::write::tokens::{
    ERRORS, OtherBook, Place, Table as Named, older_reference,
};
use super::super::xlsb::{DAYS_TO_1904, Range};
use super::super::xml::{Item, Node, Pull};
use super::pivots::STORAGE;
use super::{BEGIN, BUILTIN, END, SIGNATURE, macros};
use crate::Error;
use crate::archive::Archive;
use crate::cells::unescape_excel;
use crate::package::threads::read_persons;
use objects::Drawings;
use records::{MOST, Pieces, Put, Records};
use styles::{Styles, Text};
use tokens::{ADD_INS, Formulas, Narrow, Table};
use zcel_core::Person;

/// What of a workbook there is no room for.
const BEYOND: &str = "what is past row 65,536 or column IV";
const REFERENCES: &str = "references past row 65,536 or column IV, which become #REF!";
const GONE: &str = "some formulas Excel 97-2003 cannot hold, which become #VALUE!";
const PLAIN: &str = "some formulas, whose cells become plain values";
const NEWER_SIGNATURES: &str = "the newer signatures of the macros";
const PASSWORDS: &str = "the passwords of protected sheets, ranges and the workbook";

/// The most sheets a file may have: its names say theirs in two bytes, and
/// formulas in as many with a sign.
const MOST_SHEETS: usize = i16::MAX as usize;
/// The most names, which formulas number in two bytes.
const MOST_NAMES: usize = u16::MAX as usize;

/// The texts of cells, each once however many cells have it.
#[derive(Default)]
struct Strings {
    /// Those of the package.
    given: Vec<Node>,
    /// Their numbers in this file.
    places: Vec<Option<u32>>,
    list: Vec<Text>,
}

impl Strings {
    fn read(archive: &Archive) -> Self {
        let read = |r: &mut dyn BufRead| {
            let (mut pull, mut out) = (Pull::new(r), Vec::new());
            loop {
                match pull.next() {
                    Item::Open(tag) if tag.name == "sst" => {}
                    Item::Open(tag) if tag.name == "si" => {
                        pull.refill();
                        out.push(pull.node(tag));
                    }
                    Item::Open(_) => pull.skip(),
                    Item::Over => return out,
                    _ => {}
                }
            }
        };
        let given = archive
            .stream("xl/sharedStrings.xml", read)
            .unwrap_or_default();
        Self {
            places: vec![None; given.len()],
            given,
            list: Vec::new(),
        }
    }

    fn add(&mut self, text: Text) -> u32 {
        self.list.push(text);
        self.list.len() as u32 - 1
    }

    fn write(&self, out: &mut Records) {
        let mut data = Vec::new();
        data.u32(self.list.len() as u32);
        data.u32(self.list.len() as u32);
        let mut pieces = Pieces::new(data);
        for text in &self.list {
            pieces.text(&text.text, &text.runs);
        }
        out.pieces(0x00FC, &pieces.0);
    }
}

/// A name of the workbook's own.
struct Name {
    name: String,
    /// The place of its sheet among those written.
    sheet: Option<usize>,
    formula: String,
    hidden: bool,
    comment: Option<String>,
}

/// What a frame shows: a chart part, on which sheet, and how large.
type Framed = (String, usize, [f64; 2]);

/// What is known while the records are written.
struct Writer<'a> {
    archive: &'a Archive,
    formulas: Formulas,
    styles: Styles,
    strings: Strings,
    lost: Lost,
    /// The settings of calculation, which every sheet has a copy of.
    calculation: Vec<u8>,
    /// How many sheets are selected.
    selected: u16,
    names: Vec<Name>,
    /// The looks conditional formats and filters have by number.
    looks: Vec<Node>,
    /// Those of them that table styles and sorts name.
    named: tables::Named,
    /// Who threads of comments are by.
    persons: Vec<Person>,
    /// The sheets with a filter, and its cells.
    filters: Vec<(usize, Range)>,
    drawings: Drawings,
    looks_of_shapes: shapes::Looks,
    /// The parts of the charts written with their lengths, and the bytes left
    /// for more.
    charts: HashMap<String, usize>,
    room_of_charts: usize,
    /// The chart on a sheet written last: its part, the sheet, how large it
    /// is, and its records.
    last_chart: Option<(Framed, Vec<u8>)>,
    pivots: pivots::Pivots,
}

/// The .xls file that says what the .xlsx package `package` does.
pub(crate) fn write(package: Vec<u8>) -> Result<Written, Error> {
    let archive = Archive::from_bytes(package)?;
    let main = links(&archive, "")
        .into_values()
        .find(|link| link.kind == "officeDocument")
        .map(|link| link.target)
        .ok_or_else(|| Error::Corrupt("it holds no workbook".into()))?;
    let workbook = part(&archive, &main).unwrap_or_default();
    let book_links = links(&archive, &main);
    let mut lost = Lost::default();
    unsaid(&archive, &workbook, &mut lost);

    // The sheets, and each one's place among those written by its place in
    // the workbook.
    // Each with whether it is a chart.
    let mut sheets: Vec<(&Node, String, bool)> = Vec::new();
    let mut places: Vec<Option<usize>> = Vec::new();
    for node in workbook.child("sheets").into_iter().flat_map(Node::nodes) {
        let link = node.get("r:id").and_then(|id| book_links.get(id));
        match link.map(|l| (l.kind.as_str(), &l.target)) {
            Some((kind @ ("worksheet" | "chartsheet"), target)) if sheets.len() < MOST_SHEETS => {
                places.push(Some(sheets.len()));
                sheets.push((node, target.clone(), kind == "chartsheet"));
                continue;
            }
            Some(("worksheet" | "chartsheet", _)) => {
                lost.add("some sheets, of which there are too many")
            }
            _ => lost.add("sheets of macros and dialogs"),
        }
        places.push(None);
    }
    if sheets.iter().all(|(.., is_chart)| *is_chart) {
        return Err(Error::NoWorksheet);
    }

    let root = part(&archive, "xl/styles.xml").unwrap_or_default();
    let theme_part = book_links
        .values()
        .find(|link| link.kind == "theme")
        .map(|link| link.target.clone());
    let theme = theme_part.as_ref().and_then(|name| part(&archive, name));
    let theme_text =
        theme_part.and_then(|name| archive.read_entry(&name).map(|xml| xml.to_string()));
    let styles = Styles::new(&root, &theme.unwrap_or_default(), &mut lost);
    let later = (workbook.child("workbookPr")).is_some_and(|p| is_set(p, "date1904", false));
    let from = if later { DAYS_TO_1904 } else { 0. };
    let parts = sheets.iter().map(|(_, part, _)| &part[..]);
    let pivots = pivots::Pivots::read(&archive, parts, from);
    let mut writer = Writer {
        archive: &archive,
        formulas: Formulas::default(),
        styles,
        strings: Strings::read(&archive),
        lost,
        calculation: calculation(workbook.child("calcPr")),
        selected: 0,
        names: Vec::new(),
        looks: root
            .child("dxfs")
            .into_iter()
            .flat_map(|list| list.all("dxf"))
            .cloned()
            .collect(),
        named: tables::Named::default(),
        persons: read_persons(
            book_links
                .values()
                .filter(|link| link.kind == "person")
                .filter_map(|link| archive.read_entry(&link.target)),
        ),
        filters: Vec::new(),
        drawings: Drawings::default(),
        looks_of_shapes: shapes::Looks::new(theme_text.as_deref()),
        charts: HashMap::new(),
        room_of_charts: charts::MOST_BYTES,
        last_chart: None,
        pivots,
    };
    writer.formulas.links.sheets = sheets
        .iter()
        .map(|(node, ..)| unescape_excel(node.get("name").unwrap_or_default()).into_owned())
        .collect();
    for (place, (_, part, is_chart)) in sheets.iter().enumerate() {
        if !is_chart {
            writer.tables(part, place);
        }
    }
    let books = writer.books(&workbook, &main);
    writer.read_names(&workbook, &places);
    archive.check()?;

    let mut written = Vec::new();
    for (place, (_, part, is_chart)) in sheets.iter().enumerate() {
        written.push(if *is_chart {
            writer.chart_sheet(part, place)
        } else {
            writer.sheet(part, place)
        });
    }
    // The names' formulas may refer to more yet, and be the last to.
    let names = writer.write_names();
    archive.check()?;

    let mut macros = Macros::read(&archive, &book_links, &mut writer.lost);
    let mut before = Records::default();
    writer.beginning(&workbook, &places, macros.is_some(), &mut before);
    let mut own = Records::default();
    let count = writer.table_styles(&root, &mut own);
    let mut looks = Records::default();
    writer
        .named
        .write(&writer.looks, &writer.styles.colors, &mut looks);
    writer
        .styles
        .write(&root, &looks, (&own, count), &mut before);
    writer.pivots.globals(&mut before);
    before.number(0x0160, 0);
    let mut after = Records::default();
    after.put(0x008C, &[1, 0, 1, 0]);
    writer.references(&books, sheets.len(), &mut after);
    after.0.extend(names);
    if let Some(id) = workbook
        .child("calcPr")
        .filter(|c| !is_set(c, "fullCalcOnLoad", false))
        .and_then(|c| whole::<u32>(c, "calcId"))
    {
        // The program that worked the formulas out, as those of the 365
        // number themselves here: another one works them out again.
        let mut data = vec![0xC1, 1, 0, 0];
        data.u32(id.wrapping_add(0x000C_0000));
        after.put(0x01C1, &data);
    }
    writer.drawings.write(&mut after);
    writer.strings.write(&mut after);
    let mut data = Vec::new();
    data.u32(22);
    let properties = workbook.child("workbookPr");
    let private = properties.is_some_and(|p| is_set(p, "filterPrivacy", false));
    data.u32(if private { 4 } else { 0 });
    data.extend([2, 0]);
    after.newer(0x0863, &data);
    if let Some(theme) = theme_text {
        after_theme(&theme, &mut after)?;
    }
    after.mark(END);

    // Each sheet's record says where its own records are.
    let mut listed = Vec::new();
    for (node, _, is_chart) in &sheets {
        let mut data = vec![0; 4];
        data.extend([
            match node.get("state") {
                Some("hidden") => 1,
                Some("veryHidden") => 2,
                _ => 0,
            },
            if *is_chart { 2 } else { 0 },
        ]);
        let units = records::limited(&unescape_excel(node.get("name").unwrap_or_default()), 31);
        data.push(units.len() as u8);
        data.units(&units);
        listed.push(data);
    }
    let mut at = before.0.len() + after.0.len();
    at += listed.iter().map(|data| data.len() + 4).sum::<usize>();
    let mut stream = before;
    for (data, sheet) in listed.iter_mut().zip(&written) {
        let place = u32::try_from(at).map_err(|_| too_large())?;
        data[..4].copy_from_slice(&place.to_le_bytes());
        stream.put(0x0085, data);
        at += sheet.len();
    }
    // No Excel reads a stream of 2 GB or more.
    if at > i32::MAX as usize {
        return Err(too_large());
    }
    stream.0.append(&mut after.0);
    for sheet in written {
        stream.0.extend(sheet);
    }
    let signature = macros.as_mut().and_then(|m| m.signature.take());
    let [summary, more] = about::streams(&archive, signature.as_deref());
    let caches: Vec<_> = writer.pivots.streams().collect();
    let mut streams = vec![
        ("/Workbook", &stream.0[..]),
        (summary.0, &summary.1),
        (more.0, &more.1),
    ];
    streams.extend(caches.iter().map(|(name, data)| (&name[..], *data)));
    Ok(Written {
        bytes: compound(&streams, macros.as_mut())?,
        lost: writer.lost.0,
    })
}

/// A part that is no XML.
fn bytes(archive: &Archive, name: &str) -> Option<Vec<u8>> {
    let read = |r: &mut dyn BufRead| {
        let mut out = Vec::new();
        r.read_to_end(&mut out).ok()?;
        Some(out)
    };
    archive.stream(name, read)?
}

fn too_large() -> Error {
    Error::from(std::io::Error::other(
        "the workbook is too large for an .xls file",
    ))
}

/// The macros of the workbook, and the property that signs them.
struct Macros {
    project: macros::InMemory,
    signature: Option<Vec<u8>>,
}

impl Macros {
    /// Those of the workbook with the links `book`.
    fn read(archive: &Archive, book: &HashMap<String, Link>, lost: &mut Lost) -> Option<Self> {
        let link = book.values().find(|link| link.kind == "vbaProject")?;
        let project = bytes(archive, &link.target).and_then(|part| macros::of_part(&part));
        let Some(project) = project else {
            lost.add("macros");
            return None;
        };
        let mut signature = None;
        // The first way Office had of signing them is the one an .xls has
        // room for: what is said again in newer ways is left out.
        let links = links(archive, &link.target);
        let signed = (links.values()).filter(|l| l.kind.starts_with("vbaProjectSignature"));
        for link in signed {
            if link.kind == "vbaProjectSignature" {
                signature =
                    bytes(archive, &link.target).and_then(|part| macros::signature_property(&part));
                if signature.is_none() {
                    lost.add(SIGNATURE);
                }
            } else {
                lost.add(NEWER_SIGNATURES);
            }
        }
        Some(Self { project, signature })
    }
}

/// A compound file with the streams and the macros.
fn compound(streams: &[(&str, &[u8])], macros: Option<&mut Macros>) -> Result<Vec<u8>, Error> {
    // Excel 97 to 2003 write sectors of 512 bytes.
    let mut file =
        cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))?;
    if streams.iter().any(|(name, _)| name.starts_with(STORAGE)) {
        file.create_storage(STORAGE)?;
    }
    for (name, data) in streams {
        file.create_stream(name)?.write_all(data)?;
    }
    if let Some(macros) = macros {
        macros::put(&mut macros.project, &mut file)?;
    }
    file.flush()?;
    Ok(file.into_inner().into_inner())
}

/// What the records of the workbook (5) or a sheet (0x10) start with.
fn beginning(kind: u8) -> Vec<u8> {
    let mut out = vec![0, 6, kind, 0];
    // The build and the year of the program, and which versions wrote the
    // file and can read it.
    out.extend([0x5A, 0x4F, 0xCD, 0x07, 0xC1, 0, 2, 0, 6, 8, 0, 0]);
    out
}

/// What is in the workbook's parts that is not written.
fn unsaid(archive: &Archive, workbook: &Node, lost: &mut Lost) {
    rich_values(archive, lost);
    let names = archive.names();
    for (start, what) in [
        ("xl/slicers/", "slicers"),
        ("xl/timelines/", "timelines"),
        ("xl/activeX/", "ActiveX controls"),
        ("xl/embeddings/", "embedded objects"),
        ("xl/connections", "data connections"),
        ("xl/queryTables/", "data connections"),
        ("xl/theme/media/", "pictures of the theme"),
        (
            "xl/threadedComments/",
            "threads of comments, which become notes",
        ),
        ("customXml/", "custom XML data"),
        ("xl/xmlMaps", "XML maps"),
        ("docProps/custom.xml", "custom document properties"),
        ("xl/model/", "the data model"),
        ("xl/revisions/", "the history of changes"),
        ("xl/webextensions/", "add-ins of the web"),
        ("customUI/", "changes to the ribbon"),
        ("userCustomization/", "changes to the ribbon"),
    ] {
        if names.iter().any(|n| n.starts_with(start)) {
            lost.add(what);
        }
    }
    if workbook.child("customWorkbookViews").is_some() {
        lost.add("custom views");
    }
    if workbook.child("webPublishObjects").is_some() {
        lost.add("what is published as web pages");
    }
    let styles = part(archive, "xl/styles.xml").unwrap_or_default();
    let formats = styles.child("cellXfs").into_iter().flat_map(Node::nodes);
    if formats
        .filter_map(|xf| xf.child("extLst"))
        .flat_map(Node::nodes)
        .any(|e| e.child("xfpb:xfComplement").is_some())
    {
        lost.add("checkboxes, which become TRUE and FALSE");
    }
}

/// The settings of calculation, in the records each sheet starts with.
fn calculation(node: Option<&Node>) -> Vec<u8> {
    let nothing = Node::default();
    let node = node.unwrap_or(&nothing);
    let mut out = Records::default();
    out.number(
        0x000D,
        match node.get("calcMode") {
            Some("manual") => 0,
            Some("autoNoTable") => 0xFFFF,
            _ => 1,
        },
    );
    out.number(0x000C, whole(node, "iterateCount").unwrap_or(100));
    out.number(0x000F, u16::from(node.get("refMode") != Some("R1C1")));
    out.number(0x0011, u16::from(is_set(node, "iterate", false)));
    let delta = number(node, "iterateDelta").unwrap_or(0.001);
    out.put(0x0010, &delta.to_le_bytes());
    out.number(0x005F, u16::from(is_set(node, "calcOnSave", true)));
    out.0
}

/// The theme, as the package it is in here.
fn after_theme(theme: &str, out: &mut Records) -> Result<(), Error> {
    let package = super::super::zip_parts(
        [
            (
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/theme/theme/themeManager.xml" ContentType="application/vnd.openxmlformats-officedocument.themeManager+xml"/><Override PartName="/theme/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/></Types>"#,
            ),
            (
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="theme/theme/themeManager.xml"/></Relationships>"#,
            ),
            (
                "theme/theme/themeManager.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:themeManager xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"/>"#,
            ),
            ("theme/theme/theme1.xml", theme),
            (
                "theme/theme/_rels/themeManager.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme1.xml"/></Relationships>"#,
            ),
        ]
        .into_iter()
        .map(|(name, data)| (name.to_owned(), data.as_bytes().to_vec())),
    )?;
    let mut data = vec![0; 4];
    data.extend(package);
    // Its head is only in the first record.
    let mut whole = Vec::new();
    whole.u16(0x0896);
    whole.extend([0; 10]);
    whole.extend(data);
    out.put(0x0896, &whole);
    Ok(())
}

impl Writer<'_> {
    /// The tables of the sheet `sheet`, for the formulas that name them.
    fn tables(&mut self, sheet: &str, place: usize) {
        let links = links(self.archive, sheet);
        for link in links.values().filter(|l| l.kind == "table") {
            let Some(root) = part(self.archive, &link.target) else {
                continue;
            };
            let Some(cells) = root.get("ref").and_then(rect) else {
                continue;
            };
            let id = whole(&root, "id").unwrap_or(0);
            let name = root.get("displayName").or(root.get("name"));
            let columns = root.child("tableColumns").into_iter();
            let named = Named {
                id,
                sheet: place,
                columns: columns
                    .flat_map(|c| c.all("tableColumn"))
                    .map(|c| unescape_excel(c.get("name").unwrap_or_default()).into_owned())
                    .collect(),
            };
            let name = unescape_excel(name.unwrap_or_default()).to_lowercase();
            self.formulas.links.tables.insert(name, named);
            let table = Table {
                cells,
                sheet: place,
                header: whole(&root, "headerRowCount").unwrap_or(1),
                totals: whole(&root, "totalsRowCount").unwrap_or(0),
            };
            self.formulas.tables.insert(id, table);
        }
    }

    /// The other workbooks formulas refer to: each one's address and
    /// element, `None` for what is no workbook.
    fn books(&mut self, workbook: &Node, main: &str) -> Vec<Option<(String, Node)>> {
        let of_book = links(self.archive, main);
        let mut out = Vec::new();
        for node in workbook
            .child("externalReferences")
            .into_iter()
            .flat_map(Node::nodes)
        {
            let link = node.get("r:id").and_then(|id| of_book.get(id));
            let mut root = link.and_then(|l| part(self.archive, &l.target));
            let mut book = OtherBook::default();
            let mut found = None;
            if let Some(link) = link
                && let Some(root) = root.take().and_then(|r| r.child("externalBook").cloned())
            {
                let list = |list: &str, name: &'static str| {
                    root.child(list)
                        .into_iter()
                        .flat_map(Node::nodes)
                        .filter_map(move |s| Some(unescape_excel(s.get(name)?).into_owned()))
                        .collect::<Vec<_>>()
                };
                book.sheets = list("sheetNames", "val");
                book.names = list("definedNames", "name");
                let address = root.get("r:id").and_then(|id| {
                    let mut links = links(self.archive, &link.target);
                    let link = links.remove(id)?;
                    // One that is only a name has a mark for `encoded`.
                    let missing = link.kind == "xlPathMissing";
                    Some(if missing { "\0" } else { "" }.to_owned() + &link.target)
                });
                found = Some((address.unwrap_or_default(), root));
            } else {
                self.lost.add("links to other programs");
                book.gone = true;
            }
            self.formulas.links.books.push(book);
            out.push(found);
        }
        out
    }

    fn read_names(&mut self, workbook: &Node, places: &[Option<usize>]) {
        for node in workbook
            .child("definedNames")
            .into_iter()
            .flat_map(Node::nodes)
        {
            let sheet = match whole::<usize>(node, "localSheetId") {
                Some(id) => match places.get(id).copied().flatten() {
                    Some(place) => Some(place),
                    None => continue,
                },
                None => None,
            };
            if is_set(node, "xlm", false) {
                self.lost.add("names of macros");
                continue;
            }
            if self.names.len() >= MOST_NAMES {
                self.lost.add("some names, of which there are too many");
                break;
            }
            let name = unescape_excel(node.get("name").unwrap_or_default()).into_owned();
            let text = |of: &str| node.get(of).map(|t| unescape_excel(t).into_owned());
            self.formulas.links.add_name(&name, sheet);
            self.names.push(Name {
                name,
                sheet,
                formula: unescape_excel(&node.text()).into_owned(),
                hidden: is_set(node, "hidden", false),
                comment: text("comment"),
            });
        }
        // Formulas with a name whose own formula the format cannot hold
        // cannot be held either, and nor can names with such names.
        let mut users: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut gone = Vec::new();
        for (place, name) in self.names.iter().enumerate() {
            let of = Place::Name { sheet: name.sheet };
            self.formulas.asked.clear();
            let found = self.formulas.compile(&name.formula, of);
            if found.is_some_and(|found| found.gone) {
                gone.push(place);
            }
            for used in std::mem::take(&mut self.formulas.asked) {
                users.entry(used).or_default().push(place);
            }
        }
        while let Some(place) = gone.pop() {
            if self.formulas.gone.insert(place) {
                gone.extend(users.remove(&place).unwrap_or_default());
            }
        }
    }

    /// The records of the names, once every formula has been written.
    fn write_names(&mut self) -> Vec<u8> {
        let mut out = Records::default();
        let mut comments = Records::default();
        let names = std::mem::take(&mut self.names);
        for name in &names {
            let of = Place::Name { sheet: name.sheet };
            let formula = if name.formula.trim().is_empty() {
                Narrow::default()
            } else {
                self.compile(&name.formula, of).unwrap_or_default()
            };
            put_name(&name.name, name.sheet, name.hidden, &formula, &mut out);
            if let Some(comment) = &name.comment {
                let units = records::limited(comment, 255);
                let own = records::limited(&name.name, 255);
                let mut data = Vec::new();
                data.u16(own.len() as u16);
                data.u16(units.len() as u16);
                data.units(&own);
                data.units(&units);
                comments.newer(0x0894, &data);
            }
        }
        let added = self.formulas.links.names.iter().filter(|n| n.added);
        for name in added {
            let special = name.name.starts_with("_xl");
            let formula = Narrow {
                tokens: if special {
                    vec![0x1C, 0x1D]
                } else {
                    Vec::new()
                },
                ..Narrow::default()
            };
            put_name(&name.name, name.sheet, special, &formula, &mut out);
        }
        // A filter's cells have a name, by which Excel knows them.
        for (sheet, cells) in std::mem::take(&mut self.filters) {
            const FILTER: &str = "_xlnm._FilterDatabase";
            let named = |n: &Name| n.sheet == Some(sheet) && n.name.eq_ignore_ascii_case(FILTER);
            if names.iter().any(named) {
                continue;
            }
            let formula = objects::name_of_filter(&self.formulas.links.sheets[sheet], cells);
            let of = Place::Name { sheet: Some(sheet) };
            if let Some(formula) = self.compile(&formula, of) {
                put_name(FILTER, Some(sheet), true, &formula, &mut out);
            }
        }
        out.0.append(&mut comments.0);
        out.0
    }

    /// The first records of the workbook, before its formats.
    fn beginning(
        &mut self,
        root: &Node,
        places: &[Option<usize>],
        macros: bool,
        out: &mut Records,
    ) {
        let nothing = Node::default();
        let properties = root.child("workbookPr").unwrap_or(&nothing);
        out.put(BEGIN, &beginning(5));
        // The characters are Unicode's.
        out.number(0x00E1, 1200);
        out.number(0x00C1, 0);
        out.mark(0x00E2);
        // Who has the file open is nobody.
        let mut user = vec![0, 0, 0];
        user.resize(112, b' ');
        out.put(0x005C, &user);
        out.number(0x0042, 1200);
        out.number(0x0161, 0);
        out.mark(0x01C0);
        // The numbers sheets keep, by which the next save finds them.
        let nodes = root.child("sheets").into_iter().flat_map(Node::nodes);
        let kept = nodes.zip(places).filter(|(_, place)| place.is_some());
        let mut numbers: Vec<u16> = kept
            .map(|(node, _)| whole(node, "sheetId").unwrap_or(0))
            .collect();
        let different: HashSet<u16> = numbers.iter().copied().filter(|n| *n > 0).collect();
        if different.len() != numbers.len() {
            numbers = (1..=numbers.len() as u16).collect();
        }
        let numbers: Vec<u8> = numbers.into_iter().flat_map(u16::to_le_bytes).collect();
        out.put(0x013D, &numbers[..numbers.len().min(MOST)]);
        if macros {
            out.mark(0x00D3);
        }
        if let Some(name) = properties.get("codeName") {
            let mut data = Vec::new();
            data.long(&unescape_excel(name));
            out.put(0x01BA, &data);
        }
        out.number(0x009C, 17);
        self.sharing(root.child("fileSharing"), out);
        let protection = root.child("workbookProtection").unwrap_or(&nothing);
        for (kind, name) in [(0x0019, "lockWindows"), (0x0012, "lockStructure")] {
            out.number(kind, is_set(protection, name, false).into());
        }
        if protection.get("workbookHashValue").is_some() {
            self.lost.add(PASSWORDS);
        }
        out.number(0x0013, page::password(protection, "workbookPassword"));
        out.number(0x01AF, 0);
        out.number(0x01BC, 0);
        // A sheet's number in the file to its place among those written.
        let place = |node: &Node, name: &str| {
            let at = whole::<usize>(node, name).unwrap_or(0);
            places.get(at).copied().flatten().unwrap_or(0) as u16
        };
        let views = root.child("bookViews").into_iter();
        let views: Vec<&Node> = views.flat_map(|v| v.all("workbookView")).collect();
        if views.len() > 1 {
            self.lost.add("the views of further windows");
        }
        let node = views.first().copied().unwrap_or(&nothing);
        let mut data = Vec::new();
        for (name, usual) in [
            ("xWindow", 0),
            ("yWindow", 0),
            ("windowWidth", 16000),
            ("windowHeight", 9600),
        ] {
            let value = whole::<i32>(node, name).unwrap_or(usual);
            data.u16(value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16 as u16);
        }
        let mut flags = match node.get("visibility") {
            Some("hidden") => 1,
            Some("veryHidden") => 5,
            _ => 0,
        } | u16::from(is_set(node, "minimized", false)) << 1;
        for (bit, name) in [
            (3, "showHorizontalScroll"),
            (4, "showVerticalScroll"),
            (5, "showSheetTabs"),
        ] {
            flags |= u16::from(is_set(node, name, true)) << bit;
        }
        flags |= u16::from(!is_set(node, "autoFilterDateGrouping", true)) << 6;
        data.u16(flags);
        data.u16(place(node, "activeTab"));
        data.u16(place(node, "firstSheet"));
        data.u16(self.selected.max(1));
        data.u16(whole(node, "tabRatio").unwrap_or(600));
        out.put(0x003D, &data);
        out.number(0x0040, is_set(properties, "backupFile", false).into());
        out.number(
            0x008D,
            match properties.get("showObjects") {
                Some("placeholders") => 1,
                Some("none") => 2,
                _ => 0,
            },
        );
        out.number(0x0022, is_set(properties, "date1904", false).into());
        let precise = root
            .child("calcPr")
            .is_none_or(|c| is_set(c, "fullPrecision", true));
        out.number(0x000E, precise.into());
        out.number(
            0x01B7,
            is_set(properties, "refreshAllConnections", false).into(),
        );
        let links = match properties.get("updateLinks") {
            Some("never") => 1,
            Some("always") => 2,
            _ => 0,
        } << 5;
        let saved = is_set(properties, "saveExternalLinkValues", true);
        out.number(0x00DA, links | u16::from(!saved));
    }

    /// That a file is better opened to be read, and the password to write
    /// it.
    fn sharing(&mut self, node: Option<&Node>, out: &mut Records) {
        let Some(node) = node else { return };
        if node.get("hashValue").is_some() {
            self.lost.add("the password to modify the workbook");
        }
        let advised = is_set(node, "readOnlyRecommended", false);
        let password = page::password(node, "reservationPassword");
        if !advised && password == 0 {
            return;
        }
        let user = unescape_excel(node.get("userName").unwrap_or_default());
        if password != 0 {
            out.mark(0x0086);
        }
        let mut data = Vec::new();
        data.u16(advised.into());
        data.u16(password);
        data.long(&user);
        out.put(0x005B, &data);
    }

    /// The books formulas refer to, this one and the add-ins among them,
    /// and the runs of their sheets.
    fn references(&mut self, books: &[Option<(String, Node)>], count: usize, out: &mut Records) {
        if self.formulas.links.runs.is_empty() && books.iter().all(Option::is_none) {
            return;
        }
        let mut numbers: HashMap<u32, u16> = HashMap::new();
        for (i, book) in books.iter().enumerate() {
            let Some((address, node)) = book else {
                continue;
            };
            numbers.insert(i as u32 + 1, numbers.len() as u16);
            other_book(address, node, &self.formulas.links.books[i], out);
        }
        if !self.formulas.functions.is_empty() {
            numbers.insert(ADD_INS, numbers.len() as u16);
            out.put(0x01AE, &[1, 0, 1, 0x3A]);
            for name in &self.formulas.functions {
                let mut data = vec![0; 6];
                data.short(name);
                // `#REF!`, as Excel has it.
                data.extend([2, 0, 0x1C, 0x17]);
                out.put(0x0023, &data);
            }
        }
        numbers.insert(0, numbers.len() as u16);
        let mut data = Vec::new();
        data.u16(count as u16);
        data.extend([1, 4]);
        out.put(0x01AE, &data);
        let runs = &self.formulas.links.runs;
        let mut data = Vec::new();
        data.u16(runs.len().min(usize::from(u16::MAX)) as u16);
        for (book, first, last) in runs.iter().take(usize::from(u16::MAX)) {
            data.u16(numbers.get(book).copied().unwrap_or(0));
            data.u16(*first as i16 as u16);
            data.u16(*last as i16 as u16);
        }
        out.put(0x0017, &data);
    }
}

fn put_name(name: &str, sheet: Option<usize>, hidden: bool, formula: &Narrow, out: &mut Records) {
    let mut flags = u16::from(hidden);
    let mut units = records::limited(name, 255);
    if let Some(builtin) = name.strip_prefix("_xlnm.")
        && let Some(place) = BUILTIN.iter().position(|b| b.eq_ignore_ascii_case(builtin))
    {
        flags |= 0x20;
        units = vec![place as u16];
    }
    if name.starts_with("_xlfn.") || name.starts_with("_xludf.") {
        // A macro's function, as far as an older Excel knows.
        flags |= 0x0A;
    } else if name.starts_with("_xl") && flags & 0x20 == 0 {
        flags |= 0x08;
    }
    let mut data = Vec::new();
    data.u16(flags);
    data.push(0);
    data.push(units.len() as u8);
    data.u16(formula.tokens.len() as u16);
    data.u16(0);
    data.u16(sheet.map_or(0, |s| s as u16 + 1));
    data.u32(0);
    data.units(&units);
    data.extend(&formula.tokens);
    let mut pieces = Pieces::new(data);
    let ends = formula.starts.iter().skip(1).copied();
    for (start, end) in formula
        .starts
        .iter()
        .zip(ends.chain([formula.arrays.len()]))
    {
        pieces.whole(&formula.arrays[*start..end]);
    }
    out.pieces(0x0018, &pieces.0);
}

/// Another book's address as the format writes it ([MS-XLS] 2.5.277): the
/// drive or server, then the folders one by one.
fn encoded(address: &str) -> String {
    let plain = percent_decoded(address);
    if let Some(name) = plain.strip_prefix('\0') {
        return name.to_owned();
    }
    let file = plain
        .strip_prefix("file:///")
        .or_else(|| plain.strip_prefix("file:"));
    let path = match file {
        Some(path) => path.replace('\\', "/"),
        None if plain.contains("://") => {
            let count = plain.encode_utf16().count().min(255) as u32;
            let count = char::from_u32(count).unwrap_or('\u{1}');
            return format!("\u{1}\u{5}{count}{plain}");
        }
        None => plain.replace('\\', "/"),
    };
    let mut out = String::from("\u{1}");
    let mut rest = path.as_str();
    if let Some(server) = rest.strip_prefix("//") {
        out += "\u{1}@";
        rest = server;
    } else if rest.get(1..3) == Some(":/") {
        out.push('\u{1}');
        out += &rest[..1];
        rest = &rest[3..];
    } else if let Some(root) = rest.strip_prefix('/') {
        out.push('\u{2}');
        rest = root;
    }
    while let Some(up) = rest.strip_prefix("../") {
        out.push('\u{4}');
        rest = up;
    }
    out + &rest.replace('/', "\u{3}")
}

/// An address without its `%20`s.
fn percent_decoded(address: &str) -> String {
    let bytes = address.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| address.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match code {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| address.to_owned())
}

/// Another workbook: its sheets, its names and the values last read.
fn other_book(address: &str, node: &Node, book: &OtherBook, out: &mut Records) {
    let mut data = Vec::new();
    data.u16(book.sheets.len().min(usize::from(u16::MAX)) as u16);
    data.long(&encoded(address));
    let mut pieces = Pieces::new(data);
    for sheet in &book.sheets {
        pieces.text(sheet, &[]);
    }
    out.pieces(0x01AE, &pieces.0);
    let list = |name: &str| node.child(name).into_iter().flat_map(Node::nodes);
    let mut names: Vec<&Node> = list("definedNames").collect();
    names.retain(|n| n.get("name").is_some());
    for (i, name) in book.names.iter().enumerate() {
        let node = names.get(i);
        let tokens = older_reference(
            &unescape_excel(node.and_then(|n| n.get("refersTo")).unwrap_or_default()),
            &book.sheets,
        );
        let sheet = node.and_then(|n| whole::<u16>(n, "sheetId"));
        let mut data = vec![0; 2];
        data.u16(sheet.map_or(0, |s| s.saturating_add(1)));
        data.u16(0);
        data.short(name);
        data.u16(tokens.len() as u16);
        data.extend(tokens);
        out.put(0x0023, &data);
    }
    for sheet in list("sheetDataSet") {
        let mut rows = Records::default();
        let mut count = 0_u16;
        for cell in sheet.all("row").flat_map(|row| row.all("cell")) {
            let Some(at) = sheet::cell(cell, "r").filter(|_| count < u16::MAX) else {
                continue;
            };
            let text = cell.child("v").map(Node::text).unwrap_or_default();
            let mut data = vec![at.col as u8, at.col as u8];
            data.u16(at.row as u16);
            match cell.get("t").unwrap_or("n") {
                "b" => data.extend([4, u8::from(text.trim() == "1"), 0, 0, 0, 0, 0, 0, 0]),
                "e" => {
                    let code = ERRORS.iter().find(|(n, _)| *n == text.trim());
                    let code = code.map_or(0x0F, |(_, code)| *code);
                    data.extend([0x10, code, 0, 0, 0, 0, 0, 0, 0]);
                }
                "n" => {
                    data.push(1);
                    data.f64(text.trim().parse().unwrap_or(0.));
                }
                _ => {
                    data.push(2);
                    // As much as fits in the record.
                    let units = records::limited(&unescape_excel(&text), 4000);
                    data.u16(units.len() as u16);
                    data.units(&units);
                }
            }
            rows.put(0x005A, &data);
            count += 1;
        }
        // Excel has no record of a sheet without values either.
        if count == 0 {
            continue;
        }
        let mut data = Vec::new();
        // Less than nothing says that they could not be read again.
        let failed = is_set(sheet, "refreshError", false);
        let signed = i32::from(count).min(i32::from(i16::MAX));
        data.u16(if failed { -signed } else { signed } as i16 as u16);
        data.u16(whole(sheet, "sheetId").unwrap_or(0));
        out.put(0x0059, &data);
        out.0.append(&mut rows.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names each of which is said with the next, the last with what the
    /// format cannot hold, are each looked at once.
    #[test]
    fn a_chain_of_names_is_followed_once() {
        const COUNT: usize = 60_000;
        let names: String = (0..COUNT)
            .map(|i| match i + 1 {
                COUNT => format!(
                    r#"<definedName name="n_{i}">_xlfn.LAMBDA(_xlpm.x,_xlpm.x)</definedName>"#
                ),
                next => format!(r#"<definedName name="n_{i}">n_{next}</definedName>"#),
            })
            .collect();
        let of = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let link = |kind: &str, target: &str| {
            format!(
                r#"<Relationships><Relationship Id="a" Type="{of}/{kind}" Target="{target}"/></Relationships>"#
            )
        };
        let parts = [
            ("_rels/.rels", link("officeDocument", "xl/workbook.xml")),
            (
                "xl/_rels/workbook.xml.rels",
                link("worksheet", "worksheets/sheet1.xml"),
            ),
            (
                "xl/workbook.xml",
                format!(
                    r#"<workbook xmlns:r="{of}"><sheets><sheet name="S" r:id="a"/></sheets><definedNames>{names}</definedNames></workbook>"#
                ),
            ),
            (
                "xl/worksheets/sheet1.xml",
                r#"<worksheet><sheetData><row r="1"><c r="A1"><f>n_0</f></c></row></sheetData></worksheet>"#.to_owned(),
            ),
        ];
        let parts = parts.map(|(name, xml)| (name.to_owned(), xml.into_bytes()));
        let package = super::super::super::zip_parts(parts.into_iter()).unwrap();
        assert_eq!(write(package).unwrap().lost, [GONE]);
    }

    #[test]
    fn an_address_is_written_folder_by_folder() {
        for (address, expected) in [
            ("/oracle/nf.xlsx", "\u{1}\u{2}oracle\u{3}nf.xlsx"),
            ("file:///C:\\a%20b\\c.xlsx", "\u{1}\u{1}Ca b\u{3}c.xlsx"),
            (
                "file:///\\\\host\\share\\c.xls",
                "\u{1}\u{1}@host\u{3}share\u{3}c.xls",
            ),
            ("../../a/c.xlsx", "\u{1}\u{4}\u{4}a\u{3}c.xlsx"),
            ("c.xlsx", "\u{1}c.xlsx"),
        ] {
            assert_eq!(encoded(address), expected);
        }
    }
}
