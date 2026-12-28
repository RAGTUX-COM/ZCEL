//! .xlsb: a package like .xlsx whose own parts are streams of records
//! ([MS-XLSB]) and whose drawings, charts, theme, pictures and macros are
//! the very parts an .xlsx file has.

mod connections;
pub(super) mod pivots;
mod slicers;
pub(super) mod sorts;
mod views;
pub(super) mod write;

pub(crate) use write::write;

use std::collections::hash_map::Entry;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write;

use connections::{CONNECTIONS, Connections, PARAMETERS};
use slicers::Kept;
use sorts::{Consolidation, Scenarios, Sorting};
use views::{VIEWS, Views};

use super::Converted;
use super::extended::{Extended, guid};
use super::filters::Filter;
use super::formula::{
    Formula, Refs, SheetRef, TableNames, decode, error_name, external_name, number,
};
use super::model::*;
use super::reader::Bytes;
use crate::Error;
use crate::archive::zip_error;
use crate::cells::unescape_excel;
use crate::layout::elements;
use crate::package::damage::{Reading, read, types_for};
use crate::package::{CONTENT_TYPES, Doc, escape};

const PHONETIC: &str = "phonetic guides";
const CONSOLIDATED: &str = "what a sheet remembers of Consolidate";
pub(super) const SORTING: &str = "the sorting a table or a sheet remembers";

const BINARY: &str = "application/vnd.ms-excel.";
const XML: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

/// The records of a part: each one's number and what it holds.
struct Records<'a>(&'a [u8]);

/// The records of a part, each with its number.
pub(super) fn records(part: &[u8]) -> impl Iterator<Item = (u16, Bytes<'_>)> {
    Records(part)
}

impl<'a> Iterator for Records<'a> {
    type Item = (u16, Bytes<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let mut r = Bytes(self.0);
        let first = r.u8()?;
        let kind = if first & 0x80 != 0 {
            u16::from(first & 0x7F) | u16::from(r.u8()? & 0x7F) << 7
        } else {
            u16::from(first)
        };
        let mut size = 0;
        for i in 0..4 {
            let byte = r.u8()?;
            size |= usize::from(byte & 0x7F) << (7 * i);
            if byte & 0x80 == 0 {
                break;
            }
        }
        let data = r.take(size)?;
        self.0 = r.0;
        Some((kind, Bytes(data)))
    }
}

/// The records but those the format lets a reader pass over: what newer
/// versions of Excel put between the marks for "newer than this" and for
/// "one of these".
struct Known<'a> {
    records: Records<'a>,
    depth: usize,
}

fn known(part: &[u8]) -> Known<'_> {
    Known {
        records: Records(part),
        depth: 0,
    }
}

impl<'a> Iterator for Known<'a> {
    type Item = (u16, Bytes<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let (kind, data) = self.records.next()?;
            match kind {
                35 | 37 => self.depth += 1,
                36 | 38 => self.depth = self.depth.saturating_sub(1),
                _ if self.depth == 0 || kind == COMPLEMENT || kind == ICON_KEY => {
                    return Some((kind, data));
                }
                _ => {}
            }
        }
    }
}

/// What a cell's format has besides, a checkbox: written among what older
/// programs skip.
const COMPLEMENT: u16 = 5116;
/// A key of a sort by icons that came after Excel 2007, written the same
/// way.
const ICON_KEY: u16 = 1152;

/// The parts of a package by name, in its order.
#[derive(Default)]
struct Parts {
    list: Vec<(String, Vec<u8>)>,
    /// Where each is, by its name in lower case.
    places: HashMap<String, usize>,
}

impl Parts {
    /// Adds a part, unless there is one of that name: names that differ in
    /// their case alone are the same.
    fn add(&mut self, name: String, data: Vec<u8>) {
        if let Entry::Vacant(place) = self.places.entry(name.to_ascii_lowercase()) {
            place.insert(self.list.len());
            self.list.push((name, data));
        }
    }

    fn get(&self, name: &str) -> Option<&[u8]> {
        let place = *self.places.get(&name.to_ascii_lowercase())?;
        Some(&self.list[place].1)
    }

    fn get_mut(&mut self, name: &str) -> Option<&mut Vec<u8>> {
        let place = *self.places.get(&name.to_ascii_lowercase())?;
        Some(&mut self.list[place].1)
    }

    /// Takes the contents of a part to read while the rest is changed, to
    /// be put back.
    fn take(&mut self, name: &str) -> Vec<u8> {
        self.get_mut(name).map(std::mem::take).unwrap_or_default()
    }

    fn put(&mut self, name: &str, data: Vec<u8>) {
        if let Some(part) = self.get_mut(name) {
            *part = data;
        }
    }

    fn text(&self, name: &str) -> &str {
        self.get(name)
            .and_then(|data| std::str::from_utf8(data).ok())
            .unwrap_or_default()
    }

    /// The relationships of the part `name`: id, type, target as written
    /// and the part it names, `None` for one outside the package.
    fn relationships(&self, name: &str) -> Vec<Relationship> {
        elements(self.text(&relationships_of(name)), "Relationship")
            .into_iter()
            .filter_map(|mut a| {
                let target = a.remove("Target")?;
                let external = a.get("TargetMode").is_some_and(|m| m == "External");
                Some(Relationship {
                    id: a.remove("Id")?,
                    kind: a.remove("Type")?,
                    part: (!external).then(|| resolve(name, &target)),
                    target,
                })
            })
            .collect()
    }
}

struct Relationship {
    id: String,
    kind: String,
    target: String,
    part: Option<String>,
}

fn relationships_of(name: &str) -> String {
    let (dir, file) = name.rsplit_once('/').unwrap_or(("", name));
    let slash = if dir.is_empty() { "" } else { "/" };
    format!("{dir}{slash}_rels/{file}.rels")
}

/// The part `target` names from the part `from`.
fn resolve(from: &str, target: &str) -> String {
    if let Some(whole) = target.strip_prefix('/') {
        return whole.to_owned();
    }
    let mut dirs: Vec<&str> = from.split('/').collect();
    dirs.pop();
    for step in target.split('/') {
        match step {
            "." => {}
            ".." => {
                dirs.pop();
            }
            _ => dirs.push(step),
        }
    }
    dirs.join("/")
}

/// The .xlsx package that says what the .xlsb package `bytes` does, or
/// `None` when it is not one.
pub(super) fn convert(bytes: &[u8]) -> Result<Option<Converted>, Error> {
    let Some(main) = main_part(bytes) else {
        return Ok(None);
    };
    crate::archive::check_bytes(bytes)?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(zip_error)?;
    let mut parts = Parts::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(zip_error)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(zip_error)?
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_owned();
        let mut data = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut data)?;
        parts.add(name, data);
    }
    drop(zip);
    Converter::new(parts, main, bytes.len()).finish().map(Some)
}

/// The workbook part of an .xlsb package: the one its relationships name,
/// or else the one Excel would write.
fn main_part(bytes: &[u8]) -> Option<String> {
    const USUAL: &str = "xl/workbook.bin";
    named_main_part(bytes).or_else(|| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
        zip.by_name(USUAL).is_ok().then(|| USUAL.to_owned())
    })
}

fn named_main_part(bytes: &[u8]) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut rels = String::new();
    {
        let entry = zip.by_name("_rels/.rels").ok()?;
        // A list of a few parts; more than this is no such file.
        std::io::Read::read_to_string(&mut std::io::Read::take(entry, 1 << 20), &mut rels).ok()?;
    }
    elements(&rels, "Relationship")
        .into_iter()
        .find(|a| {
            a.get("Type")
                .is_some_and(|t| t.ends_with("/officeDocument"))
        })
        .and_then(|a| Some(a.get("Target")?.trim_start_matches('/').to_owned()))
        .filter(|target| target.to_ascii_lowercase().ends_with(".bin"))
}

pub(super) struct Converter {
    parts: Parts,
    main: String,
    /// The type of each part, by its name in lower case.
    types: HashMap<String, String>,
    refs: Refs,
    /// The sheets: name, id, relationship and state.
    sheets: Vec<(String, u32, String, u32)>,
    fonts: Vec<Font>,
    /// Which cells' metadata say their formula spills.
    dynamic: Vec<bool>,
    /// The parts of PivotTables that could be read, as they are in .xlsx,
    /// by their name in lower case.
    pivots: HashMap<String, Vec<u8>>,
    /// The slicers and timelines that hang on them or on tables.
    slicers: Kept,
    connections: Connections,
    /// The query tables that could be read, by their part's name in lower
    /// case.
    queries: HashMap<String, String>,
    /// Formulas were left out.
    lost: bool,
    /// What else the file has that is not read, as the load report says it.
    missing: BTreeSet<&'static str>,
}

impl Converter {
    /// `size` is that of the file.
    fn new(parts: Parts, main: String, size: usize) -> Self {
        // What a damaged list does not say, the parts' names do, and what
        // names them.
        let types_xml = parts.text(CONTENT_TYPES);
        let whole = matches!(read(CONTENT_TYPES, types_xml), Reading::Whole);
        let filled = (!whole).then(|| {
            let names = parts.list.iter().map(|(name, _)| name.clone());
            types_for(types_xml, &names.collect::<Vec<_>>())
        });
        let types_xml = filled.as_deref().unwrap_or(types_xml);
        let defaults: HashMap<String, String> = elements(types_xml, "Default")
            .into_iter()
            .filter_map(|mut a| {
                Some((
                    a.remove("Extension")?.to_ascii_lowercase(),
                    a.remove("ContentType")?,
                ))
            })
            .collect();
        let mut types: HashMap<String, String> = HashMap::new();
        for (name, _) in &parts.list {
            if let Some(kind) = name
                .rsplit_once('.')
                .and_then(|(_, e)| defaults.get(&e.to_ascii_lowercase()))
            {
                types.insert(name.to_ascii_lowercase(), kind.clone());
            }
        }
        for mut a in elements(types_xml, "Override") {
            if let (Some(name), Some(kind)) = (a.remove("PartName"), a.remove("ContentType")) {
                types.insert(name.trim_start_matches('/').to_ascii_lowercase(), kind);
            }
        }
        if !whole {
            for (name, _) in &parts.list {
                for link in parts.relationships(name) {
                    if let Some(part) = link.part
                        && let Some(kind) = link.kind.strip_prefix(RELATIONSHIPS)
                        && new_type(kind).is_some()
                        && part.to_ascii_lowercase().ends_with(".bin")
                    {
                        types.insert(part.to_ascii_lowercase(), format!("{BINARY}{kind}"));
                    }
                }
            }
        }
        Self {
            parts,
            main,
            types,
            refs: Refs {
                wide: true,
                room: Refs::room_for(size),
                ..Refs::default()
            },
            sheets: Vec::new(),
            fonts: Vec::new(),
            dynamic: Vec::new(),
            pivots: HashMap::new(),
            slicers: Kept::default(),
            connections: Connections::default(),
            queries: HashMap::new(),
            lost: false,
            missing: BTreeSet::new(),
        }
    }

    /// What kind of binary part `name` is: `worksheet`, `styles` and so
    /// on. `None` for one that is not a stream of records.
    fn binary(&self, name: &str) -> Option<&str> {
        if name.eq_ignore_ascii_case(&self.main) {
            return Some("main");
        }
        let kind = self
            .types
            .get(&name.to_ascii_lowercase())?
            .strip_prefix(BINARY)?;
        // Those are in every file with macros or controls, as they are.
        (!kind.starts_with("vbaProject")
            && !kind.starts_with("controlproperties")
            && !kind.starts_with("attachedToolbars")
            && !kind.contains("+xml")
            && kind != "sheet.binary.macroEnabled.main")
            .then_some(kind)
    }

    /// The parts read here that are damaged: records that break off, or
    /// that end before what they are the records of does.
    fn damaged(&self) -> Vec<String> {
        let whole = |name: &str, data: &[u8]| {
            let Some(kind) = self.binary(name) else {
                let mine = name.ends_with(".rels") || name == CONTENT_TYPES;
                let text = std::str::from_utf8(data);
                return !mine || text.is_ok_and(|t| matches!(read(name, t), Reading::Whole));
            };
            let mut records = Records(data);
            let last = records.by_ref().last().map(|(kind, _)| kind);
            let end = match kind {
                "main" => 132,
                "styles" => 279,
                "sharedStrings" => 160,
                "sheetMetadata" => 333,
                "comments" => 629,
                "table" => 344,
                "pivotTable" => 315,
                "pivotCacheDefinition" => 180,
                "pivotCacheRecords" => 194,
                "slicerCache" => 1076,
                "slicer" => 1116,
                "connections" => 430,
                "queryTable" => 448,
                "worksheet" | "chartsheet" => 130,
                // Those zcel does not read, or that it has seen too few of.
                kind if new_type(kind).is_none() => return true,
                _ => return records.0.is_empty() && last.is_some(),
            };
            records.0.is_empty() && last == Some(end)
        };
        let list = self.parts.list.iter();
        list.filter(|(name, data)| !whole(name, data))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// The name the converted part gets, or the part's own when it stays
    /// as it is; `None` for one that is left out.
    fn new_name(&self, name: &str) -> Option<String> {
        self.parts.get(name)?;
        match self.binary(name) {
            _ if self.slicer_part(name).is_some() && !self.slicers.has(name) => None,
            None => Some(name.to_owned()),
            // A table without its cache is none, nor one half read.
            Some(kind) if kind.starts_with("pivot") && !self.has_pivot(name) => None,
            Some("connections") if !self.has_connections(name) => None,
            Some("queryTable") if !self.has_query(name) => None,
            Some(kind) => new_type(kind).map(|_| {
                let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
                format!("{stem}.xml")
            }),
        }
    }

    fn finish(mut self) -> Result<Converted, Error> {
        let damaged = self.damaged();
        self.read_metadata();
        self.read_tables();
        self.read_connections();
        self.read_pivots();
        self.read_slicers();
        let workbook = self.workbook();
        let styles_part = self.part_of(&self.main, "styles");
        let styles = styles_part.as_deref().map(|name| self.styles(name));

        let names: Vec<String> = self.parts.list.iter().map(|(n, _)| n.clone()).collect();
        let mut out: Vec<(String, Vec<u8>)> = Vec::new();
        let mut kinds = String::new();
        for name in &names {
            if name == "[Content_Types].xml" || name.ends_with(".rels") {
                continue;
            }
            let Some(new) = self.new_name(name) else {
                continue;
            };
            let kind = self.binary(name).map(str::to_owned);
            let data = match kind.as_deref() {
                _ if self.slicer_part(name).is_some() => {
                    let part = self.slicers.parts.get_mut(&name.to_ascii_lowercase());
                    part.map(std::mem::take).unwrap_or_default().into_bytes()
                }
                None => self.copied(name),
                Some("main") => workbook.clone().into_bytes(),
                Some("styles") => styles.clone().unwrap_or_default().into_bytes(),
                Some("sharedStrings") => self.strings(name).into_bytes(),
                Some("sheetMetadata") => self.metadata().into_bytes(),
                Some("comments") => self.comments(name).into_bytes(),
                Some("table") => self.table(name).into_bytes(),
                Some("externalLink") => self.external(name).into_bytes(),
                Some("connections") => self.connections_part().into_bytes(),
                Some("queryTable") => {
                    let part = self.queries.get_mut(&name.to_ascii_lowercase());
                    part.map(std::mem::take).unwrap_or_default().into_bytes()
                }
                Some("chartsheet") => self.chart_sheet(name).into_bytes(),
                Some(kind) if kind.starts_with("pivot") => {
                    let part = self.pivots.get_mut(&name.to_ascii_lowercase());
                    part.map(std::mem::take).unwrap_or_default()
                }
                Some(_) => self.sheet(name).into_bytes(),
            };
            let kind = match kind.as_deref() {
                None => self.types.get(&name.to_ascii_lowercase()).cloned(),
                Some("main") => Some(if self.has_macros() {
                    "application/vnd.ms-excel.sheet.macroEnabled.main+xml".to_owned()
                } else {
                    format!("{XML}sheet.main+xml")
                }),
                Some(kind) if kind.starts_with("slicer") => Some(format!("{BINARY}{kind}+xml")),
                Some(kind) => new_type(kind).map(|k| format!("{XML}{k}+xml")),
            };
            if let Some(kind) = kind {
                let _ = write!(
                    kinds,
                    r#"<Override PartName="/{}" ContentType="{}"/>"#,
                    escape(&new),
                    escape(&kind)
                );
            }
            out.push((new.clone(), data));
            if let Some(rels) = self.relationships_xml(name) {
                out.push((relationships_of(&new), rels.into_bytes()));
            }
        }
        let root = self
            .relationships_xml("")
            .unwrap_or_else(|| {
                // The file has lost them, and the workbook has its usual name.
                format!(
                    r#"{DECLARATION}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
                )
            })
            .into_bytes();
        let types = format!(
            r#"{DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>{kinds}</Types>"#
        );
        let head = [
            ("[Content_Types].xml".to_owned(), types.into_bytes()),
            ("_rels/.rels".to_owned(), root),
        ];
        let mut lost = Vec::new();
        if self.lost {
            lost.push("some formulas");
        }
        lost.extend(&self.missing);
        // Form controls are only in the drawings that hold the notes'
        // boxes, where .xlsx has parts of their own for them. Signature
        // lines are only there in .xlsx too, and are read.
        let controls = out
            .iter()
            .filter(|(name, _)| name.ends_with(".vml"))
            .map(|(_, data)| {
                let xml = String::from_utf8_lossy(data);
                let kinds = xml.split("ObjectType=\"").skip(1);
                let lines = xml.matches("<o:signatureline ").count();
                kinds
                    .filter(|rest| !rest.starts_with("Note\""))
                    .count()
                    .saturating_sub(lines)
            })
            .sum();
        Ok(Converted {
            bytes: super::zip_parts(head.into_iter().chain(out))?,
            lost,
            damaged,
            controls,
        })
    }

    fn has_macros(&self) -> bool {
        self.types.values().any(|t| t.ends_with(".vbaProject"))
    }

    /// The relationships of the part `old` for the part it became, without
    /// those to parts left out.
    fn relationships_xml(&self, old: &str) -> Option<String> {
        let mut out = String::new();
        for r in self.parts.relationships(old) {
            let (target, mode) = match &r.part {
                None => (r.target.clone(), r#" TargetMode="External""#),
                // A shape's link to a place in the workbook, which is no
                // part.
                Some(_) if r.target.starts_with('#') => (r.target.clone(), ""),
                Some(part) => {
                    let Some(renamed) = self.new_name(part) else {
                        // The package's own list may name parts that are
                        // not there; the rest name what was left out.
                        continue;
                    };
                    if renamed == *part {
                        (r.target.clone(), "")
                    } else {
                        (format!("/{renamed}"), "")
                    }
                }
            };
            let _ = write!(
                out,
                r#"<Relationship Id="{}" Type="{}" Target="{}"{mode}/>"#,
                escape(&r.id),
                escape(&r.kind),
                escape(&target)
            );
        }
        (!out.is_empty()).then(|| {
            format!(
                r#"{DECLARATION}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{out}</Relationships>"#
            )
        })
    }

    /// The part `from` names by a relationship of the kind `kind`.
    fn part_of(&self, from: &str, kind: &str) -> Option<String> {
        self.parts
            .relationships(from)
            .into_iter()
            .find(|r| r.kind.strip_prefix(RELATIONSHIPS) == Some(kind))
            .and_then(|r| r.part)
    }

    /// The text of a formula stored as its size, its tokens, the size of
    /// its arrays and those. Counts one that cannot be said as lost.
    fn formula(&mut self, r: &mut Bytes, at: (u32, u32)) -> Option<Formula> {
        let size = r.u32()? as usize;
        let tokens = r.take(size)?;
        let size = r.u32()? as usize;
        let extra = r.take(size)?;
        let formula = decode(&self.refs, tokens, extra, at);
        self.lost |= formula.is_none();
        formula
    }

    pub(super) fn text_of(
        &mut self,
        tokens: &[u8],
        extra: &[u8],
        at: (u32, u32),
    ) -> Option<String> {
        match decode(&self.refs, tokens, extra, at) {
            Some(Formula::Text(text)) => Some(text),
            _ => {
                self.lost = true;
                None
            }
        }
    }

    fn formula_text(&mut self, r: &mut Bytes, at: (u32, u32)) -> Option<String> {
        match self.formula(r, at)? {
            Formula::Text(text) => Some(text),
            _ => None,
        }
    }

    // The workbook.

    fn workbook(&mut self) -> String {
        let main = self.main.clone();
        let data = self.parts.take(&main);
        let mut properties = String::new();
        let mut protection = String::new();
        let mut sharing = String::new();
        let mut views = String::new();
        let mut calculation = String::new();
        let mut caches = String::new();
        let mut custom = String::new();
        // The parts the workbook names, by the relationship.
        let mut relations: HashMap<String, Option<String>> = HashMap::new();
        for r in self.parts.relationships(&main) {
            relations.entry(r.id).or_insert(r.part);
        }
        let mut books: Vec<Option<String>> = Vec::new();
        let mut names: Vec<NameRecord> = Vec::new();
        let mut externs = Vec::new();
        for (kind, mut r) in known(&data) {
            let _ = (|| -> Option<()> {
                match kind {
                    153 => {
                        let flags = r.u32()?;
                        let theme = r.u32()?;
                        properties = book_flags(flags);
                        if let Some(name) = r.wide().filter(|n| !n.is_empty()) {
                            properties += &attr("codeName", name);
                        }
                        if theme != 0 {
                            properties += &attr("defaultThemeVersion", theme);
                        }
                    }
                    156 => {
                        let state = r.u32()?;
                        let id = r.u32()?;
                        let relation = r.wide_or_none()?.unwrap_or_default();
                        self.sheets.push((r.wide()?, id, relation, state));
                    }
                    158 => {
                        let mut view = String::from("<workbookView");
                        for name in ["xWindow", "yWindow", "windowWidth", "windowHeight"] {
                            view += &attr(name, r.i32()?);
                        }
                        let ratio = r.u32()?;
                        let (first, active) = (r.u32()?, r.u32()?);
                        let flags = r.u8()?;
                        if ratio != 600 {
                            view += &attr("tabRatio", ratio);
                        }
                        if first != 0 {
                            view += &attr("firstSheet", first);
                        }
                        if active != 0 {
                            view += &attr("activeTab", active);
                        }
                        for (bit, name) in [
                            (8, "showHorizontalScroll"),
                            (16, "showVerticalScroll"),
                            (32, "showSheetTabs"),
                        ] {
                            if flags & bit == 0 {
                                view += &attr(name, 0);
                            }
                        }
                        views += &(view + "/>");
                    }
                    157 => {
                        r.u32()?;
                        let mode = r.u32()?;
                        let count = r.u32()?;
                        let delta = r.f64()?;
                        r.u32()?;
                        let flags = r.u16()?;
                        calculation = String::from("<calcPr");
                        match mode {
                            0 => calculation += &attr("calcMode", "manual"),
                            2 => calculation += &attr("calcMode", "autoNoTable"),
                            _ => {}
                        }
                        calculation += &flag("fullCalcOnLoad", flags & 1 != 0);
                        if flags & 2 == 0 {
                            calculation += &attr("refMode", "R1C1");
                        }
                        calculation += &flag("iterate", flags & 4 != 0);
                        calculation += &attr("iterateCount", count);
                        calculation += &attr("iterateDelta", number(delta));
                        if flags & 8 == 0 {
                            calculation += &attr("fullPrecision", 0);
                        }
                        if flags & 32 == 0 {
                            calculation += &attr("calcOnSave", 0);
                        }
                        calculation += "/>";
                    }
                    548 => {
                        let advised = r.u16()? != 0;
                        let password = r.u16()?;
                        if sharing.is_empty() {
                            sharing = flag("readOnlyRecommended", advised);
                            sharing += &user_name(&mut r);
                            if password != 0 {
                                sharing += &attr("reservationPassword", format!("{password:04X}"));
                            }
                        }
                    }
                    676 => {
                        let spin = r.u32()?;
                        let mut out = flag("readOnlyRecommended", r.u16()? != 0);
                        out += &user_name(&mut r);
                        out += &hash_attributes(&mut r, "", spin)?;
                        sharing = out;
                    }
                    534 => {
                        let password = r.u16()?;
                        let revisions = r.u16()?;
                        let flags = r.u16()?;
                        if protection.is_empty() {
                            protection = book_protection(flags);
                            if password != 0 {
                                protection += &attr("workbookPassword", format!("{password:04X}"));
                            }
                            if revisions != 0 {
                                protection +=
                                    &attr("revisionsPassword", format!("{revisions:04X}"));
                            }
                        }
                    }
                    677 => {
                        let spin = r.u32()?;
                        let revision_spin = r.u32()?;
                        let flags = r.u16()?;
                        let mut out = book_protection(flags);
                        out += &hash_attributes(&mut r, "workbook", spin)?;
                        out += &hash_attributes(&mut r, "revisions", revision_spin)?;
                        protection = out;
                    }
                    355 => books.push(Some(r.wide()?)),
                    357 | 358 | 667 => books.push(None),
                    362 => {
                        for _ in 0..r.u32()? {
                            externs.push((r.u32()?, r.i32()?, r.i32()?));
                        }
                    }
                    39 => names.push(NameRecord::read(r)?),
                    386 => {
                        let id = r.u32()?;
                        let relation = r.wide()?;
                        let part = relations.get(&relation)?.as_deref()?;
                        if self.has_pivot(part) {
                            caches += &format!(
                                "<pivotCache{}{}/>",
                                attr("cacheId", id),
                                attr("r:id", relation)
                            );
                        }
                    }
                    397 => {
                        let view = views::book_view(&mut r);
                        if view.is_none() {
                            self.missing.insert(VIEWS);
                        }
                        custom += &view?;
                    }
                    _ => {}
                }
                Some(())
            })();
        }
        let extensions = self.slicer_references(&main, slicers::all_named(&data));
        self.parts.put(&main, data);

        // What sheet references go to, then the names' formulas, which
        // may use any of them and each other.
        // How many books there are, and the parts read for one: a file has
        // each book once.
        let mut count = 0;
        let mut read: HashSet<String> = HashSet::new();
        let mut numbers: Vec<Option<usize>> = Vec::new();
        let mut external_sheets: Vec<Vec<String>> = Vec::new();
        let mut references = String::new();
        for book in &books {
            let Some(relation) = book else {
                numbers.push(None);
                external_sheets.push(Vec::new());
                continue;
            };
            let part = relations
                .get(relation)
                .cloned()
                .flatten()
                .filter(|part| read.insert(part.to_ascii_lowercase()));
            count += 1;
            let number = count;
            numbers.push(Some(number));
            let mut sheets = Vec::new();
            if let Some(data) = part.as_deref().and_then(|p| self.parts.get(p)) {
                let (tabs, defined) = external_names(data);
                sheets = tabs;
                for (i, (name, _)) in defined.into_iter().enumerate() {
                    self.refs.others.insert((number, i as u32 + 1), name);
                }
            }
            external_sheets.push(sheets);
            references += &format!(r#"<externalReference{}/>"#, attr("r:id", relation));
        }
        let own: Vec<String> = self.sheets.iter().map(|s| s.0.clone()).collect();
        self.refs.sheets = externs
            .into_iter()
            .map(|(book, first, last)| {
                let number = numbers.get(book as usize).copied().flatten();
                let sheets = match number {
                    Some(_) => &external_sheets[book as usize],
                    None => &own,
                };
                SheetRef::new(number, sheets, first, last)
            })
            .collect();
        self.refs.names = names
            .iter()
            .map(|n| {
                let scope = n.sheet.and_then(|sheet| {
                    let sheet = i32::try_from(sheet).ok()?;
                    SheetRef::new(None, &own, sheet, sheet).prefix
                });
                (n.text.clone(), scope.unwrap_or_default())
            })
            .collect();
        let mut defined = String::new();
        for name in &names {
            if name.special {
                continue;
            }
            // One that refers to nothing is no name.
            if name.formula.starts_with(&[0; 4]) {
                continue;
            }
            let mut r = Bytes(&name.formula);
            let Some(text) = self.formula_text(&mut r, (0, 0)) else {
                continue;
            };
            let mut out = String::from("<definedName");
            out += &format!(r#" name="{}""#, text_value(&name.full));
            if let Some(sheet) = name.sheet {
                out += &attr("localSheetId", sheet);
            }
            out += &flag("hidden", name.hidden);
            if let Some(comment) = r.wide_or_none().flatten().filter(|c| !c.is_empty()) {
                out += &format!(r#" comment="{}""#, text_value(&comment));
            }
            out += &flag("publishToServer", name.flags & 0x8000 != 0);
            out += &flag("workbookParameter", name.flags & 0x1_0000 != 0);
            if name.flags & 8 != 0 {
                out += &flag("function", name.flags & 2 != 0);
                out += &flag("vbProcedure", name.flags & 4 != 0);
                out += &flag("xlm", true);
                if name.key.is_ascii_alphanumeric() {
                    out += &attr("shortcutKey", char::from(name.key));
                }
                for of in ["customMenu", "description", "help", "statusBar"] {
                    if let Some(text) = r.wide_or_none().flatten().filter(|t| !t.is_empty()) {
                        out += &format!(r#" {of}="{}""#, text_value(&text));
                    }
                }
            }
            let _ = write!(defined, "{out}>{}</definedName>", text_value(&text));
        }

        let mut sheets = String::new();
        for (name, id, relation, state) in &self.sheets {
            let state = match state {
                1 => r#" state="hidden""#,
                2 => r#" state="veryHidden""#,
                _ => "",
            };
            let _ = write!(
                sheets,
                r#"<sheet name="{}" sheetId="{id}"{state} r:id="{}"/>"#,
                text_value(name),
                escape(relation)
            );
        }
        let wrap = |tag: &str, inner: &str| {
            if inner.is_empty() {
                String::new()
            } else {
                format!("<{tag}>{inner}</{tag}>")
            }
        };
        [
            DECLARATION,
            &format!("<workbook {MAIN}>"),
            &if sharing.is_empty() {
                String::new()
            } else {
                format!("<fileSharing{sharing}/>")
            },
            &format!("<workbookPr{properties}/>"),
            &if protection.is_empty() {
                String::new()
            } else {
                format!("<workbookProtection{protection}/>")
            },
            &wrap("bookViews", &views),
            &wrap("sheets", &sheets),
            &wrap("externalReferences", &references),
            &wrap("definedNames", &defined),
            &calculation,
            &wrap("customWorkbookViews", &custom),
            &wrap("pivotCaches", &caches),
            &wrap("extLst", &extensions),
            "</workbook>",
        ]
        .concat()
    }

    // Metadata: only which cells' formulas spill, all zcel reads of it.

    fn read_metadata(&mut self) {
        let Some(part) = self.part_of(&self.main, "sheetMetadata") else {
            return;
        };
        let mut kinds = Vec::new();
        let mut of_cells = false;
        for (kind, mut r) in known(self.parts.get(&part).unwrap_or_default()) {
            match kind {
                335 => {
                    r.take(8);
                    kinds.push(r.wide().is_some_and(|name| name == "XLDAPR"));
                }
                337 => {
                    r.u32();
                    of_cells = r.u32() == Some(1);
                }
                51 if of_cells => {
                    r.u32();
                    let kind = r.u32().and_then(|k| k.checked_sub(1));
                    self.dynamic
                        .push(kind.is_some_and(|k| kinds.get(k as usize) == Some(&true)));
                }
                _ => {}
            }
        }
    }

    fn metadata(&self) -> String {
        super::DYNAMIC_ARRAYS.to_owned()
    }

    // Styles.

    fn styles(&mut self, name: &str) -> String {
        let data = self.parts.get(name).unwrap_or_default();
        let mut out = StylesXml::default();
        // The list the formats and table styles read are in.
        let mut of_styles = false;
        let mut table_styles = String::new();
        let mut in_table_style = false;
        let mut table_style_defaults = String::new();
        for (kind, mut r) in known(data) {
            let _ = (|| -> Option<()> {
                match kind {
                    44 => {
                        let id = r.u16()?;
                        out.numbers.push(format!(
                            r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
                            text_value(&r.wide()?)
                        ));
                    }
                    43 => out.fonts.push(read_font(&mut r).unwrap_or_default()),
                    45 => {
                        let fill = read_fill(&mut r).map_or("<fill/>".into(), |f| f.xml());
                        out.fills.push(fill);
                    }
                    46 => {
                        let border = read_border(&mut r).unwrap_or_default();
                        out.borders.push(border.xml());
                    }
                    626 => of_styles = true,
                    617 => of_styles = false,
                    47 => {
                        let xf = read_xf(&mut r, of_styles).unwrap_or_default();
                        if of_styles {
                            out.style_formats.push(xf.xml());
                        } else {
                            out.formats.push(xf.xml());
                        }
                    }
                    // The checkbox of the format before.
                    COMPLEMENT if !of_styles => {
                        r.take(4)?;
                        let which = r.u32()?;
                        let xf = out.formats.last_mut()?;
                        let inside = format!(
                            r#"<extLst><ext uri="{{C7286773-470A-42A8-94C5-96B5CB345126}}" xmlns:xfpb="http://schemas.microsoft.com/office/spreadsheetml/2022/featurepropertybag"><xfpb:xfComplement i="{which}"/></ext></extLst></xf>"#
                        );
                        if let Some(open) = xf.strip_suffix("/>") {
                            *xf = format!("{open}>{inside}");
                        } else if let Some(open) = xf.strip_suffix("</xf>") {
                            *xf = format!("{open}{inside}");
                        }
                    }
                    48 => {
                        let format = r.u32()?;
                        let flags = r.u16()?;
                        let builtin = r.u8()?;
                        let level = r.u8()?;
                        let mut style = String::from("<cellStyle");
                        style += &format!(r#" name="{}""#, text_value(&r.wide()?));
                        style += &attr("xfId", format);
                        if flags & 1 != 0 {
                            style += &attr("builtinId", builtin);
                            if matches!(builtin, 1 | 2) {
                                style += &attr("iLevel", level);
                            }
                        }
                        style += &flag("hidden", flags & 2 != 0);
                        style += &flag("customBuiltin", flags & 4 != 0);
                        out.styles.push(style + "/>");
                    }
                    507 => out.conditional.push(dxf_xml(r).unwrap_or("<dxf/>".into())),
                    475 => {
                        let c = r.take(4)?;
                        out.palette
                            .push(format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
                    }
                    508 => {
                        r.u32()?;
                        if let Some(name) = r.wide_or_none()? {
                            table_style_defaults +=
                                &format!(r#" defaultTableStyle="{}""#, text_value(&name));
                        }
                        if let Some(name) = r.wide_or_none()? {
                            table_style_defaults +=
                                &format!(r#" defaultPivotStyle="{}""#, text_value(&name));
                        }
                    }
                    510 => {
                        let flags = r.u16()?;
                        let count = r.u32()?;
                        let name = r.wide()?;
                        if std::mem::replace(&mut in_table_style, true) {
                            table_styles += "</tableStyle>";
                        }
                        table_styles += &table_style(&name, flags, count);
                    }
                    512 if in_table_style => {
                        let element = r.u32()?;
                        let size = r.u32()?;
                        let look = r.u32()?;
                        table_styles +=
                            &table_style_element(element, size, look).unwrap_or_default();
                    }
                    511 if std::mem::take(&mut in_table_style) => {
                        table_styles += "</tableStyle>";
                    }
                    _ => {}
                }
                Some(())
            })();
        }
        if in_table_style {
            table_styles += "</tableStyle>";
        }
        out.table_styles =
            format!("<tableStyles{table_style_defaults}>{table_styles}</tableStyles>");
        out.extensions = slicers::styles(data);
        let xml = out.xml();
        self.fonts = out.fonts;
        xml
    }

    fn strings(&mut self, name: &str) -> String {
        let mut out = format!("{DECLARATION}<sst {MAIN}>");
        let mut missed = false;
        for (kind, mut r) in known(self.parts.get(name).unwrap_or_default()) {
            if kind == 19 {
                let (text, whole) = string_xml(&mut r, &self.fonts);
                missed |= !whole;
                let _ = write!(out, "<si>{text}</si>");
            }
        }
        if missed {
            self.missing.insert(PHONETIC);
        }
        out + "</sst>"
    }

    // Notes.

    fn comments(&mut self, name: &str) -> String {
        let mut missed = false;
        let mut authors = String::new();
        let mut list = String::new();
        let mut open = false;
        for (kind, mut r) in known(self.parts.get(name).unwrap_or_default()) {
            match kind {
                632 => {
                    let author = r.wide().unwrap_or_default();
                    let _ = write!(authors, "<author>{}</author>", text_value(&author));
                }
                635 => {
                    let author = r.u32().unwrap_or_default();
                    let range = read_range(&mut r).unwrap_or_default();
                    if std::mem::replace(&mut open, true) {
                        list += "</comment>";
                    }
                    let _ = write!(
                        list,
                        r#"<comment ref="{}" authorId="{author}">"#,
                        range_of(range)
                    );
                }
                637 if open => {
                    let (text, whole) = string_xml(&mut r, &self.fonts);
                    missed |= !whole;
                    let _ = write!(list, "<text>{text}</text>");
                }
                636 if std::mem::take(&mut open) => list += "</comment>",
                _ => {}
            }
        }
        if open {
            list += "</comment>";
        }
        if missed {
            self.missing.insert(PHONETIC);
        }
        format!(
            "{DECLARATION}<comments {MAIN}><authors>{authors}</authors><commentList>{list}</commentList></comments>"
        )
    }

    // PivotTables.

    fn has_pivot(&self, name: &str) -> bool {
        self.pivots.contains_key(&name.to_ascii_lowercase())
    }

    /// Reads the caches of the PivotTables and then those whose cache could
    /// be read.
    fn read_pivots(&mut self) {
        let of = |converter: &Self, kind: &str| -> Vec<String> {
            let names = converter.parts.list.iter().map(|(name, _)| name);
            let names = names.filter(|name| converter.binary(name) == Some(kind));
            names.cloned().collect()
        };
        let main = self.parts.get(&self.main).unwrap_or_default();
        let mut properties = known(main).filter(|(kind, _)| *kind == 153);
        let later = properties.next().and_then(|(_, mut r)| r.u32());
        let from = if later.is_some_and(|flags| flags & 1 != 0) {
            DAYS_TO_1904
        } else {
            0.
        };
        let mut unknown = false;
        // The records are those of one cache: a file could give one long
        // list to as many as it likes.
        let mut lists = HashSet::new();
        for name in of(self, "pivotCacheDefinition") {
            let Some(part) = self.parts.get(&name) else {
                continue;
            };
            let Some(cache) = pivots::cache(part, from, &self.connections.ids, &mut self.refs)
            else {
                continue;
            };
            if let Some(list) = self.part_of(&name, "pivotCacheRecords") {
                if !lists.insert(list.to_ascii_lowercase()) {
                    continue;
                }
                let part = self.parts.get(&list).unwrap_or_default();
                let Some(records) = pivots::records(part, &cache.stored) else {
                    continue;
                };
                self.pivots.insert(list.to_ascii_lowercase(), records);
            }
            unknown |= cache.unknown;
            self.pivots
                .insert(name.to_ascii_lowercase(), cache.xml.into_bytes());
        }
        for name in of(self, "pivotTable") {
            let cache = self.part_of(&name, "pivotCacheDefinition");
            let table = cache
                .filter(|cache| self.has_pivot(cache))
                .and_then(|_| pivots::table(self.parts.get(&name)?));
            let Some(table) = table else {
                self.missing
                    .insert("PivotTables, whose cells are plain values now,");
                continue;
            };
            unknown |= table.unknown;
            self.pivots
                .insert(name.to_ascii_lowercase(), table.xml.into_bytes());
        }
        if unknown {
            self.missing.insert("some settings of PivotTables");
        }
    }

    // Connections to data elsewhere.

    /// Reads the connections, the workbook's one list of them, and the
    /// query tables that have theirs.
    fn read_connections(&mut self) {
        if let Some(name) = self.part_of(&self.main, "connections") {
            self.connections = Connections::read(&name, self.parts.get(&name).unwrap_or_default());
        }
        let mut lost = self.connections.lost;
        for (name, part) in &self.parts.list {
            match self.binary(name) {
                Some("queryTable") => match connections::query_table(part, &self.connections.ids) {
                    Some(xml) => {
                        self.queries.insert(name.to_ascii_lowercase(), xml);
                    }
                    None => lost = true,
                },
                Some("connections") => lost |= !self.has_connections(name),
                _ => {}
            }
        }
        if lost {
            self.missing.insert(CONNECTIONS);
        }
    }

    fn has_connections(&self, name: &str) -> bool {
        let part = self.connections.part.as_ref();
        part.is_some_and(|part| part.eq_ignore_ascii_case(name))
    }

    fn has_query(&self, name: &str) -> bool {
        self.queries.contains_key(&name.to_ascii_lowercase())
    }

    fn connections_part(&mut self) -> String {
        let mut lost = false;
        let refs = &self.refs;
        let xml = self
            .connections
            .xml(|tokens, extra| match decode(refs, tokens, extra, (0, 0)) {
                Some(Formula::Text(text)) => Some(text),
                _ => {
                    lost = true;
                    None
                }
            });
        if lost {
            self.missing.insert(PARAMETERS);
        }
        xml
    }

    // Slicers and timelines.

    fn slicer_part(&self, name: &str) -> Option<slicers::Part> {
        slicers::Part::of(self.types.get(&name.to_ascii_lowercase())?)
    }

    /// Reads the slicers and timelines, those whose tables could be read.
    fn read_slicers(&mut self) {
        let names = self.parts.list.iter().map(|(name, _)| name);
        let found: Vec<_> = names
            .filter_map(|name| Some((name.clone(), self.slicer_part(name)?)))
            .collect();
        if found.is_empty() {
            return;
        }
        let parts = found.into_iter().map(|(name, kind)| {
            let data = self.parts.get(&name).unwrap_or_default();
            let xml = match kind {
                slicers::Part::SlicerCache => slicers::cache(data),
                slicers::Part::Slicers => slicers::slicers(data),
                _ => Some(self.parts.text(&name).to_owned()),
            };
            (name, kind, xml)
        });
        self.slicers = Kept::new(parts.collect(), &self.pivots_there());
        if self.slicers.lost_slicers {
            self.missing.insert("slicers");
        }
        if self.slicers.lost_timelines {
            self.missing.insert("timelines");
        }
    }

    /// The PivotTables that could be read and the sheets they are on.
    fn pivots_there(&self) -> slicers::Tables {
        let mut out = slicers::Tables::default();
        let xml = |name: &str| {
            let data = self.pivots.get(&name.to_ascii_lowercase())?;
            slicers::parsed(std::str::from_utf8(data).ok()?)
        };
        for (name, _) in &self.parts.list {
            if self.binary(name) == Some("pivotCacheDefinition")
                && let Some(cache) = xml(name)
            {
                out.cache(&cache);
            }
        }
        let links = self.parts.relationships(&self.main).into_iter();
        let mut sheets: HashMap<String, String> = links
            .filter_map(|link| Some((link.id, link.part?)))
            .collect();
        for (kind, mut r) in known(self.parts.get(&self.main).unwrap_or_default()) {
            if kind != 156 {
                continue;
            }
            r.u32();
            let (Some(id), Some(relation)) = (r.u32(), r.wide()) else {
                continue;
            };
            // Each is one sheet's.
            let Some(sheet) = sheets.remove(&relation) else {
                continue;
            };
            for part in self.parts.relationships(&sheet) {
                if part.kind.ends_with("/pivotTable")
                    && let Some(table) = part.part.as_deref().and_then(xml)
                {
                    let name = unescape_excel(table.get("name").unwrap_or_default());
                    out.tables.insert((id, name.into_owned()));
                }
            }
        }
        out
    }

    /// Those of `found`, named by the part `from`, that are kept, as the
    /// extensions of a workbook or a sheet.
    fn slicer_references(&self, from: &str, mut found: Vec<(usize, bool, String)>) -> String {
        if found.is_empty() {
            return String::new();
        }
        let links = self.parts.relationships(from);
        let there: HashSet<&str> = links
            .iter()
            .filter(|link| link.part.as_deref().is_some_and(|p| self.slicers.has(p)))
            .map(|link| link.id.as_str())
            .collect();
        found.retain(|(_, _, id)| there.contains(id.as_str()));
        slicers::references(&found)
    }

    /// A part that is the same in both formats: a drawing without the
    /// slicers that are left out.
    fn copied(&mut self, name: &str) -> Vec<u8> {
        let gone = self.slicers.lost_slicers || self.slicers.lost_timelines;
        let kind = self.types.get(&name.to_ascii_lowercase());
        if gone && kind.is_some_and(|k| k.ends_with(".drawing+xml")) {
            let doc = Doc::parse(self.parts.text(name));
            if let Some(mut doc) = doc {
                doc.children.retain(|c| !self.slicers.is_gone(&c.xml));
                return doc.to_xml().into_bytes();
            }
        }
        self.parts.take(name)
    }

    // Tables.

    /// The names of every table and its columns, for the formulas.
    fn read_tables(&mut self) {
        let names: Vec<String> = self
            .parts
            .list
            .iter()
            .map(|(n, _)| n.clone())
            .filter(|n| self.binary(n) == Some("table"))
            .collect();
        for name in names {
            let mut id = 0;
            let mut table = TableNames::default();
            for (kind, r) in known(self.parts.get(&name).unwrap_or_default()) {
                match kind {
                    343 => {
                        if let Some(head) = TableHead::read(r) {
                            id = head.id;
                            table.name = head.display;
                        }
                    }
                    347 => table
                        .columns
                        .push(TableColumn::read(r).map(|c| c.caption).unwrap_or_default()),
                    _ => {}
                }
            }
            self.refs.tables.insert(id, table);
        }
    }

    fn table(&mut self, name: &str) -> String {
        let data = self.parts.get(name).unwrap_or_default().to_vec();
        let mut out = String::new();
        let mut columns: Vec<(String, String)> = Vec::new();
        let mut look = String::new();
        let mut filter: Option<Filter> = None;
        // The filter's records are not at their end.
        let mut filtering = false;
        let mut sorting: Option<Sorting> = None;
        let mut sorted = true;
        let mut table_sorting = String::new();
        let mut start = (0, 0);
        // It shows what a query gives.
        let query = self
            .part_of(name, "queryTable")
            .is_some_and(|part| self.has_query(&part));
        for (kind, mut r) in known(&data) {
            let _ = (|| -> Option<()> {
                match kind {
                    343 => {
                        let head = TableHead::read(r)?;
                        start = (head.range[0], head.range[2]);
                        out = String::from("<table ");
                        out += MAIN;
                        out += &attr("id", head.id);
                        out += &format!(
                            r#" name="{}" displayName="{}""#,
                            text_value(&head.name),
                            text_value(&head.display)
                        );
                        if let Some(comment) = head.comment.filter(|c| !c.is_empty()) {
                            out += &format!(r#" comment="{}""#, text_value(&comment));
                        }
                        out += &attr("ref", range_of(head.range));
                        if query {
                            out += &attr("tableType", "queryTable");
                        }
                        if head.headers != 1 {
                            out += &attr("headerRowCount", head.headers);
                        }
                        if head.totals != 0 {
                            out += &attr("totalsRowCount", head.totals);
                        } else {
                            // Whether a totals row was ever shown.
                            out += &attr("totalsRowShown", head.flags & 1);
                        }
                        for (name, look) in [
                            "headerRowDxfId",
                            "dataDxfId",
                            "totalsRowDxfId",
                            "headerRowBorderDxfId",
                            "tableBorderDxfId",
                            "totalsRowBorderDxfId",
                        ]
                        .iter()
                        .zip(head.looks)
                        {
                            if look != u32::MAX {
                                out += &attr(name, look);
                            }
                        }
                        for (name, style) in
                            ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"]
                                .iter()
                                .zip(head.styles)
                        {
                            if let Some(style) = style {
                                out += &format!(r#" {name}="{}""#, text_value(&style));
                            }
                        }
                        out.push('>');
                    }
                    161 => {
                        filter = Some(Filter::new(range_of(read_range(&mut r)?)));
                        filtering = true;
                    }
                    162 => filtering = false,
                    163..=175 | 1181 | 5081..=5083 | 5094 => {
                        if let Some(filter) = &mut filter {
                            filter.record(kind, r);
                        }
                    }
                    347 => {
                        let column = TableColumn::read(r)?;
                        let mut tag = String::new();
                        tag += &attr("id", column.id);
                        if query && column.field != 0 {
                            if let Some(name) = &column.unique {
                                tag += &format!(r#" uniqueName="{}""#, text_value(name));
                            }
                            tag += &attr("queryTableFieldId", column.field);
                        }
                        tag += &format!(
                            r#" name="{}""#,
                            text_value(&column.caption).replace('\n', "_x000a_")
                        );
                        const FUNCTIONS: [&str; 10] = [
                            "none",
                            "average",
                            "count",
                            "countNums",
                            "max",
                            "min",
                            "sum",
                            "stdDev",
                            "var",
                            "custom",
                        ];
                        if let Some(name) = FUNCTIONS
                            .get(column.function as usize)
                            .filter(|f| **f != "none")
                        {
                            tag += &attr("totalsRowFunction", name);
                        }
                        if let Some(label) = column.total {
                            tag += &format!(r#" totalsRowLabel="{}""#, text_value(&label));
                        }
                        for (name, look) in ["headerRowDxfId", "dataDxfId", "totalsRowDxfId"]
                            .iter()
                            .zip(column.looks)
                        {
                            if look != u32::MAX {
                                tag += &attr(name, look);
                            }
                        }
                        for (name, style) in
                            ["headerRowCellStyle", "dataCellStyle", "totalsRowCellStyle"]
                                .iter()
                                .zip(column.styles)
                        {
                            if let Some(style) = style {
                                tag += &format!(r#" {name}="{}""#, text_value(&style));
                            }
                        }
                        columns.push((tag, String::new()));
                    }
                    351 | 352 => {
                        let array = r.u8()? & 1 != 0;
                        let text = self.formula_text(&mut r, start)?;
                        let tag = if kind == 351 {
                            "calculatedColumnFormula"
                        } else {
                            "totalsRowFormula"
                        };
                        let array = flag("array", array);
                        columns.last_mut()?.1 +=
                            &format!("<{tag}{array}>{}</{tag}>", text_value(&text));
                    }
                    530 => sorting = Some(Sorting::new(&mut r)?),
                    532 | ICON_KEY => sorting.as_mut()?.key(&mut r, kind == ICON_KEY),
                    531 => {
                        let done = sorting.take().filter(|s| !s.broken);
                        sorted &= done.is_some();
                        let done = done.map(Sorting::xml).unwrap_or_default();
                        match &mut filter {
                            Some(filter) if filtering => filter.sorted(&done),
                            _ => table_sorting = done,
                        }
                    }
                    513 => {
                        let flags = r.u16()?;
                        look = String::from("<tableStyleInfo");
                        if let Some(name) = r.wide_or_none()? {
                            look += &format!(r#" name="{}""#, text_value(&name));
                        }
                        for (bit, name) in [
                            (1, "showFirstColumn"),
                            (2, "showLastColumn"),
                            (4, "showRowStripes"),
                            (8, "showColumnStripes"),
                        ] {
                            look += &attr(name, u8::from(flags & bit != 0));
                        }
                        look += "/>";
                    }
                    _ => {}
                }
                Some(())
            })();
        }
        let filter = filter.map(Filter::xml).unwrap_or_default();
        if !sorted {
            self.missing.insert(SORTING);
        }
        let count = columns.len();
        let columns: String = columns
            .into_iter()
            .map(|(tag, inner)| format!("<tableColumn{tag}>{inner}</tableColumn>"))
            .collect();
        format!(
            r#"{DECLARATION}{out}{filter}{table_sorting}<tableColumns count="{count}">{columns}</tableColumns>{look}</table>"#
        )
    }

    // Other books.

    fn external(&self, name: &str) -> String {
        let mut relation = String::new();
        let mut sheets = String::new();
        let mut data = String::new();
        // What is written must end what it begins, whatever is left out.
        let (mut sheet_open, mut row_open) = (false, false);
        let mut row = 0;
        let mut ordinary = false;
        let (tabs, defined) = external_names(self.parts.get(name).unwrap_or_default());
        for (kind, mut r) in known(self.parts.get(name).unwrap_or_default()) {
            let _ = (|| -> Option<()> {
                let mut cell = |value: Value| -> Option<()> {
                    let col = r.u32()?;
                    let (kind, text) = match value {
                        Value::Number(_) => ("", number(r.f64()?)),
                        Value::Bool(_) => (r#" t="b""#, (r.u8()? & 1).to_string()),
                        Value::Error(_) => (
                            r#" t="e""#,
                            error_name(r.u8()?).unwrap_or("#VALUE!").to_owned(),
                        ),
                        _ => (r#" t="str""#, text_value(&r.wide()?)),
                    };
                    let _ = write!(
                        data,
                        r#"<cell r="{}{}"{kind}><v>{text}</v></cell>"#,
                        zcel_core::column_name(col),
                        u64::from(row) + 1
                    );
                    Some(())
                };
                match kind {
                    360 => {
                        ordinary = r.u16()? == 0;
                        relation = r.wide_or_none()?.unwrap_or_default();
                    }
                    359 => {
                        for _ in 0..r.u32()? {
                            let _ =
                                write!(sheets, r#"<sheetName val="{}"/>"#, text_value(&r.wide()?));
                        }
                    }
                    363 => {
                        let sheet = r.u32()?;
                        let failed = r.u8()? & 1 != 0;
                        if row_open {
                            data += "</row>";
                        }
                        if std::mem::replace(&mut sheet_open, true) {
                            data += "</sheetData>";
                        }
                        data += &format!(
                            r#"<sheetData sheetId="{sheet}"{}>"#,
                            flag("refreshError", failed)
                        );
                        row_open = false;
                    }
                    364 if std::mem::take(&mut sheet_open) => {
                        if std::mem::take(&mut row_open) {
                            data += "</row>";
                        }
                        data += "</sheetData>";
                    }
                    366 if sheet_open => {
                        if std::mem::take(&mut row_open) {
                            data += "</row>";
                        }
                        row = r.u32()?;
                        row_open = true;
                        let _ = write!(data, r#"<row r="{}">"#, u64::from(row) + 1);
                    }
                    368 if row_open => cell(Value::Number(0.))?,
                    369 if row_open => cell(Value::Bool(false))?,
                    370 if row_open => cell(Value::Error(""))?,
                    371 if row_open => cell(Value::None)?,
                    _ => {}
                }
                Some(())
            })();
        }
        if row_open {
            data += "</row>";
        }
        if sheet_open {
            data += "</sheetData>";
        }
        if !ordinary {
            return format!("{DECLARATION}<externalLink {MAIN}/>");
        }
        let names: String = defined
            .iter()
            .map(|(name, meaning)| external_name(name, meaning, &tabs))
            .collect();
        let names = if names.is_empty() {
            names
        } else {
            format!("<definedNames>{names}</definedNames>")
        };
        // Excel refuses a file with a list of no sheets' values.
        if !data.is_empty() {
            data = format!("<sheetDataSet>{data}</sheetDataSet>");
        }
        format!(
            r#"{DECLARATION}<externalLink {MAIN}><externalBook r:id="{}"><sheetNames>{sheets}</sheetNames>{names}{data}</externalBook></externalLink>"#,
            escape(&relation)
        )
    }

    // Sheets.

    fn chart_sheet(&mut self, name: &str) -> String {
        let data = self.parts.get(name).unwrap_or_default();
        let mut color = String::new();
        let mut sheet = SheetXml::default();
        let (mut view, mut protection) = (String::new(), String::new());
        let mut custom = Views::default();
        for (kind, mut r) in known(data) {
            if custom.record(kind, &mut r) {
                continue;
            }
            let _ = (|| -> Option<()> {
                match kind {
                    651 => {
                        r.u16()?;
                        color = read_color(&mut r)?.xml("tabColor");
                    }
                    141 => {
                        let flags = r.u16()?;
                        let zoom = r.u32()?;
                        view = flag("tabSelected", flags & 1 != 0);
                        if zoom != 100 {
                            view += &attr("zoomScale", zoom);
                        }
                        view += &flag("zoomToFit", flags & 2 != 0);
                    }
                    669 => {
                        let password = r.u16()?;
                        let mut out = String::from("<sheetProtection");
                        if password != 0 {
                            out += &format!(r#" password="{password:04X}""#);
                        }
                        out += &flag("content", r.u32()? != 0);
                        out += &flag("objects", r.u32()? != 0);
                        protection = out + "/>";
                    }
                    652 => {
                        sheet.page = chart_page(&mut r)?;
                    }
                    _ => sheet_end(&mut sheet, kind, &mut r)?,
                }
                Some(())
            })();
        }
        if custom.broken {
            self.missing.insert(VIEWS);
        }
        [
            DECLARATION,
            &format!("<chartsheet {MAIN}><sheetPr>{color}</sheetPr><sheetViews><sheetView"),
            &view,
            r#" workbookViewId="0"/></sheetViews>"#,
            &protection,
            &custom.xml(),
            &sheet.margins,
            &sheet.page,
            &sheet.header_footer,
            &sheet.drawing,
            &sheet.legacy_drawing,
            &sheet.header_drawing,
            "</chartsheet>",
        ]
        .concat()
    }

    fn sheet(&mut self, name: &str) -> String {
        let data = self.parts.take(name);
        let mut sheet = SheetXml::default();
        self.read_cells(&data, &mut sheet);
        let named = self.read_sheet(&data, &mut sheet);
        sheet.extensions += &self.slicer_references(name, named);
        self.parts.put(name, data);
        sheet.xml()
    }

    /// The rows and cells.
    fn read_cells(&mut self, data: &[u8], sheet: &mut SheetXml) {
        let mut default_height = 300;
        let mut row = 0;
        let mut open = false;
        let mut dynamic = false;
        // Shared formulas' tokens and arrays, by their first cell.
        let mut shared: HashMap<(u32, u32), (Vec<u8>, Vec<u8>)> = HashMap::new();
        let mut table: Option<((u32, u32), String)> = None;
        let mut records = known(data).peekable();
        let out = &mut sheet.rows;
        while let Some((kind, mut r)) = records.next() {
            let _ = (|| -> Option<()> {
                match kind {
                    485 => {
                        r.take(6)?;
                        default_height = r.u16()?;
                    }
                    0 => {
                        if std::mem::take(&mut open) {
                            out.push_str("</row>");
                        }
                        row = r.u32()?;
                        let style = r.u32()?;
                        let height = r.u16()?;
                        r.u8()?;
                        let flags = r.u8()?;
                        let look = RowLook {
                            row,
                            style: (flags & 0x40 != 0).then_some(style),
                            height,
                            custom_height: flags & 0x20 != 0,
                            hidden: flags & 0x10 != 0,
                            level: flags & 7,
                            collapsed: flags & 8 != 0,
                        };
                        out.push_str(&look.open(default_height));
                        open = true;
                    }
                    428 => {
                        let mut ahead = r;
                        let first = read_range(&mut ahead)?;
                        table = Some(((first[0], first[2]), data_table(r)?));
                    }
                    49 => {
                        let index = r.u32()?.checked_sub(1)?;
                        dynamic = self.dynamic.get(index as usize) == Some(&true);
                    }
                    1..=11 | 62 => {
                        let spills = std::mem::take(&mut dynamic);
                        let col = r.u32()?;
                        let style = r.u32()? & 0xFF_FFFF;
                        let value = match kind {
                            1 => Value::None,
                            2 => Value::Number(rk(r.u32()?)),
                            3 | 11 => Value::Error(error_name(r.u8()?).unwrap_or("#VALUE!")),
                            4 | 10 => Value::Bool(r.u8()? != 0),
                            5 | 9 => Value::Number(r.f64()?),
                            6 | 8 => Value::Text(r.wide()?),
                            62 => Value::Text(read_rich(&mut r)?.text),
                            _ => Value::Shared(r.u32()?),
                        };
                        let mut formula = None;
                        if (8..=11).contains(&kind) {
                            r.u16();
                            formula = match self.formula(&mut r, (row, col)) {
                                Some(Formula::Text(text)) => Some(CellFormula::Plain(text)),
                                Some(Formula::DataTable(..)) | None => None,
                                Some(Formula::At(first_row, first_col)) => {
                                    match records.next_if(|(k, _)| matches!(k, 426 | 427)) {
                                        Some((426, r)) => self.array(r, (row, col)),
                                        next => {
                                            if let Some((_, mut r)) = next {
                                                read_range(&mut r)?;
                                                let tokens = sized(&mut r)?.to_vec();
                                                let extra = sized(&mut r)?.to_vec();
                                                shared.insert((row, col), (tokens, extra));
                                            }
                                            // A cell inside an array has
                                            // no formula of its own.
                                            shared.get(&(first_row, first_col)).and_then(
                                                |(tokens, extra)| match decode(
                                                    &self.refs,
                                                    tokens,
                                                    extra,
                                                    (row, col),
                                                ) {
                                                    Some(Formula::Text(text)) => {
                                                        Some(CellFormula::Plain(text))
                                                    }
                                                    _ => {
                                                        self.lost = true;
                                                        None
                                                    }
                                                },
                                            )
                                        }
                                    }
                                }
                            };
                        }
                        // A data table says so before its first cell.
                        if let Some((_, text)) = table.take_if(|(at, _)| *at == (row, col)) {
                            formula = Some(CellFormula::DataTable(text));
                        }
                        write_cell(out, (row, col), style, &value, formula.as_ref(), spills);
                    }
                    _ => {}
                }
                Some(())
            })();
        }
        if open {
            out.push_str("</row>");
        }
    }

    fn array(&mut self, mut r: Bytes, at: (u32, u32)) -> Option<CellFormula> {
        let range = read_range(&mut r)?;
        r.u8()?;
        let text = self.formula_text(&mut r, at)?;
        Some(CellFormula::Array(text, range_of(range)))
    }

    /// Everything but the cells.
    ///
    /// Gives the parts of slicers and timelines it names.
    fn read_sheet(&mut self, data: &[u8], sheet: &mut SheetXml) -> Vec<(usize, bool, String)> {
        let mut named = Vec::new();
        let mut version = 0;
        let mut view = View::default();
        let mut filter: Option<Filter> = None;
        let mut sorting: Option<Sorting> = None;
        let mut sorted = true;
        let mut scenarios = Scenarios::default();
        let mut consolidation = Consolidation::default();
        let mut custom = Views::default();
        let mut rules = Conditional::default();
        let mut extended = Extended::default();
        // The ranges with a hash come again without it.
        let mut hashed: HashSet<String> = HashSet::new();
        let (mut in_rows, mut newer) = (true, false);
        for (kind, mut r) in Records(data) {
            let _ = (|| -> Option<()> {
                match kind {
                    // The cells, read already.
                    145 => in_rows = false,
                    146 => in_rows = true,
                    _ if !in_rows => {}
                    _ if !newer && custom.record(kind, &mut r) => {}
                    35 => {
                        newer = true;
                        version = r.u8()?;
                    }
                    36 => newer = false,
                    1146 if newer => {
                        r.u32()?;
                        rules.rule.id = guid(&mut r);
                    }
                    1081 | 2089 if newer => named.extend(slicers::named(kind, version, r)),
                    _ if newer => extended.record(self, kind, r)?,
                    147 => sheet.properties = sheet_properties(&mut r)?,
                    137 => view = View::read(&mut r)?,
                    151 => view.pane = pane(&mut r)?,
                    152 => view.selections += &selection(&mut r)?,
                    138 => sheet.views += &std::mem::take(&mut view).xml(),
                    485 => sheet.format = sheet_format(&mut r)?,
                    60 => sheet.columns += &column(&mut r)?,
                    535 if sheet.protection.is_empty() => {
                        let password = r.u16()?;
                        if let Some(mut out) = sheet_protection(&mut r)? {
                            if password != 0 {
                                out += &attr("password", format!("{password:04X}"));
                            }
                            sheet.protection = format!("<sheetProtection{out}/>");
                        }
                    }
                    678 => {
                        let spin = r.u32()?;
                        if let Some(mut out) = sheet_protection(&mut r)? {
                            out += &hash_attributes(&mut r, "", spin)?;
                            sheet.protection = format!("<sheetProtection{out}/>");
                        }
                    }
                    536 | 680 => {
                        let spin = if kind == 680 { r.u32()? } else { 0 };
                        let password = if kind == 536 { r.u16()? } else { 0 };
                        let ranges = read_ranges(&mut r)?;
                        let name = r.wide()?;
                        let mut out = attr("sqref", ranges_of(&ranges));
                        out += &format!(r#" name="{}""#, text_value(&name));
                        // Who may edit it without the password.
                        let descriptor = sized(&mut r)?;
                        if kind == 680 {
                            out += &hash_attributes(&mut r, "", spin)?;
                            hashed.insert(name);
                        } else if hashed.contains(&name) {
                            return None;
                        } else if password != 0 {
                            out += &attr("password", format!("{password:04X}"));
                        }
                        if !descriptor.is_empty() {
                            self.missing
                                .insert("which accounts may edit a range without its password");
                        }
                        sheet.editable += &format!("<protectedRange{out}/>");
                    }
                    161 => filter = Some(Filter::new(range_of(read_range(&mut r)?))),
                    163..=175 | 1181 | 5081..=5083 | 5094 => {
                        if let Some(filter) = &mut filter {
                            filter.record(kind, r);
                        }
                    }
                    162 => sheet.filter = filter.take().map(Filter::xml).unwrap_or_default(),
                    176 => sheet.merges.push(format!(
                        r#"<mergeCell ref="{}"/>"#,
                        range_of(read_range(&mut r)?)
                    )),
                    537 => {
                        let font = r.u16()?;
                        let (kind, place) = (r.u32()? as usize, r.u32()? as usize);
                        if kind < 4 && place < 4 {
                            sheet.phonetic = guide_look(font, kind, place);
                        }
                    }
                    461..=472 | 564 => rules.record(self, kind, r)?,
                    64 => {
                        let flags = r.u32()?;
                        let ranges = read_ranges(&mut r)?;
                        let at = top_left(&ranges);
                        let mut texts = [(); 4].map(|()| r.wide_or_none().flatten());
                        let formulas = [(); 2].map(|()| {
                            let mut ahead = r;
                            let empty = ahead.u32() == Some(0);
                            if empty {
                                ahead.u32();
                                r = ahead;
                                return None;
                            }
                            self.formula_text(&mut r, at)
                        });
                        sheet.validations.push(
                            Validation {
                                flags,
                                ranges: ranges_of(&ranges),
                                error_title: texts[0].take(),
                                error: texts[1].take(),
                                prompt_title: texts[2].take(),
                                prompt: texts[3].take(),
                                formulas,
                            }
                            .xml(),
                        );
                    }
                    494 => {
                        let range = read_range(&mut r)?;
                        let mut out = attr("ref", range_of(range));
                        for name in ["r:id", "location", "tooltip", "display"] {
                            if let Some(text) = r.wide_or_none()?.filter(|t| !t.is_empty()) {
                                let text = text_value(&text).replace('\n', "&#10;");
                                out += &format!(r#" {name}="{text}""#);
                            }
                        }
                        sheet.links += &format!("<hyperlink{out}/>");
                    }
                    495..=499 => consolidation.record(kind, &mut r),
                    kind if Scenarios::KINDS.contains(&kind) => scenarios.record(kind, &mut r),
                    530 => sorting = Some(Sorting::new(&mut r)?),
                    532 | ICON_KEY => sorting.as_mut()?.key(&mut r, kind == ICON_KEY),
                    531 => {
                        let done = sorting.take().filter(|s| !s.broken);
                        sorted &= done.is_some();
                        let done = done.map(Sorting::xml).unwrap_or_default();
                        match &mut filter {
                            Some(filter) => filter.sorted(&done),
                            _ => sheet.sorting = done,
                        }
                    }
                    607 => {
                        let (row, col) = (r.u32()?, r.u32()?);
                        let cell = attr("r", range_of([row, row, col, col]));
                        sheet.watches += &format!("<cellWatch{cell}/>");
                    }
                    649 => {
                        let flags = r.u32()?;
                        let ranges = read_ranges(&mut r)?;
                        let mut out = attr("sqref", ranges_of(&ranges));
                        for (bit, name) in IGNORED.iter().enumerate() {
                            out += &flag(name, flags >> bit & 1 != 0);
                        }
                        sheet.ignored += &format!("<ignoredError{out}/>");
                    }
                    661 => {
                        let id = r.wide()?;
                        sheet
                            .tables
                            .push(format!(r#"<tablePart r:id="{}"/>"#, escape(&id)));
                    }
                    _ => sheet_end(sheet, kind, &mut r)?,
                }
                Some(())
            })();
        }
        sheet.conditional = rules.xml();
        sheet.extensions = extended.xml();
        if !sorted || custom.unsorted {
            self.missing.insert(SORTING);
        }
        if custom.broken {
            self.missing.insert(VIEWS);
        }
        if consolidation.broken {
            self.missing.insert(CONSOLIDATED);
        }
        sheet.consolidation = consolidation.xml();
        sheet.custom = custom.xml();
        if scenarios.broken {
            self.missing.insert("scenarios");
        }
        sheet.scenarios = scenarios.xml();
        named
    }
}

/// `<sheetFormatPr>`, the sizes of rows and columns with none of their
/// own.
pub(super) fn sheet_format(r: &mut Bytes) -> Option<String> {
    let wide = r.u32()?;
    let characters = r.u16()?;
    let height = r.u16()?;
    let flags = r.u16()?;
    let (rows, columns) = (r.u8()?, r.u8()?);
    let mut out = String::from("<sheetFormatPr");
    if characters != 8 {
        out += &attr("baseColWidth", characters);
    }
    if wide != u32::MAX {
        out += &attr("defaultColWidth", f64::from(wide) / 256.);
    }
    out += &attr("defaultRowHeight", f64::from(height) / 20.);
    out += &flag("customHeight", flags & 1 != 0);
    out += &flag("zeroHeight", flags & 2 != 0);
    if rows != 0 {
        out += &attr("outlineLevelRow", rows);
    }
    if columns != 0 {
        out += &attr("outlineLevelCol", columns);
    }
    Some(out + "/>")
}

/// `<col>`, a run of columns' width and look.
pub(super) fn column(r: &mut Bytes) -> Option<String> {
    let (first, last) = (r.u32()?, r.u32()?);
    let (width, style, flags) = (r.u32()?, r.u32()?, r.u16()?);
    let mut out = String::from("<col");
    out += &attr("min", first.saturating_add(1));
    out += &attr("max", last.saturating_add(1));
    out += &attr("width", f64::from(width) / 256.);
    if style != 0 {
        out += &attr("style", style);
    }
    out += &flag("hidden", flags & 1 != 0);
    out += &flag("customWidth", flags & 2 != 0);
    out += &flag("bestFit", flags & 4 != 0);
    if flags >> 8 & 7 != 0 {
        out += &attr("outlineLevel", flags >> 8 & 7);
    }
    out += &flag("collapsed", flags & 0x1000 != 0);
    Some(out + "/>")
}

/// `<pageSetup>` of a chart sheet.
fn chart_page(r: &mut Bytes) -> Option<String> {
    let paper = r.u32()?;
    r.take(8)?;
    let copies = r.u32()?;
    let first_page = i32::from(r.u16()?);
    let flags = r.u16()?;
    // The bits a chart sheet has, where others have them.
    let bit = |from: u16, to: u16| (flags >> from & 1) << to;
    let page = Page {
        paper,
        scale: 100,
        first_page,
        wide: 1,
        tall: 1,
        copies,
        flags: bit(0, 1) | bit(2, 3) | bit(3, 6) | bit(4, 7) | bit(5, 4),
        printer: r.wide_or_none().flatten().filter(|id| !id.is_empty()),
    };
    Some(page.xml())
}

/// The names of the checks a cell can be spared, in the order of their
/// bits.
pub(super) const IGNORED: [&str; 9] = [
    "evalError",
    "emptyCellReference",
    "numberStoredAsText",
    "formulaRange",
    "formula",
    "twoDigitTextYear",
    "unlockedFormula",
    "listDataValidation",
    "calculatedColumn",
];

/// The records a worksheet and a chart sheet both have after what they
/// show: the page and the drawings.
pub(super) fn sheet_end(sheet: &mut SheetXml, kind: u16, r: &mut Bytes) -> Option<()> {
    let related = |r: &mut Bytes, tag: &str| {
        let id = r.wide()?;
        Some(format!(r#"<{tag} r:id="{}"/>"#, escape(&id)))
    };
    match kind {
        477 => {
            let flags = r.u16()?;
            let mut out = String::new();
            for (bit, name) in [
                (1, "horizontalCentered"),
                (2, "verticalCentered"),
                (4, "headings"),
                (8, "gridLines"),
            ] {
                out += &flag(name, flags & bit != 0);
            }
            if !out.is_empty() {
                sheet.print_options = format!("<printOptions{out}/>");
            }
        }
        476 => {
            let mut out = String::from("<pageMargins");
            for name in ["left", "right", "top", "bottom", "header", "footer"] {
                out += &attr(name, r.f64()?);
            }
            sheet.margins = out + "/>";
        }
        478 => {
            let (paper, scale) = (r.u32()?, r.u32()?);
            r.take(8)?;
            let copies = r.u32()?;
            let first_page = r.i32()?;
            let (wide, tall) = (r.u32()?, r.u32()?);
            let flags = r.u16()?;
            sheet.page = Page {
                paper,
                scale,
                first_page,
                wide,
                tall,
                copies,
                flags,
                printer: r.wide_or_none().flatten().filter(|id| !id.is_empty()),
            }
            .xml();
        }
        479 => {
            let flags = r.u16()?;
            let mut out = String::from("<headerFooter");
            out += &flag("differentOddEven", flags & 1 != 0);
            out += &flag("differentFirst", flags & 2 != 0);
            if flags & 4 == 0 {
                out += &attr("scaleWithDoc", 0);
            }
            if flags & 8 == 0 {
                out += &attr("alignWithMargins", 0);
            }
            out.push('>');
            for name in [
                "oddHeader",
                "oddFooter",
                "evenHeader",
                "evenFooter",
                "firstHeader",
                "firstFooter",
            ] {
                if let Some(text) = r.wide_or_none()? {
                    let _ = write!(
                        out,
                        r#"<{name} xml:space="preserve">{}</{name}>"#,
                        text_value(&text)
                    );
                }
            }
            sheet.header_footer = out + "</headerFooter>";
        }
        396 => {
            let (at, first, last) = (r.u32()?, r.u32()?, r.u32()?);
            let manual = r.u32()?;
            let pivot = r.u32()?;
            let mut out = attr("id", at);
            if first != 0 {
                out += &attr("min", first);
            }
            out += &attr("max", last);
            out += &flag("man", manual != 0);
            out += &flag("pt", pivot != 0);
            let out = format!("<brk{out}/>");
            // A break's list begins with a record of its own.
            if sheet.in_columns {
                sheet.column_breaks.push(out);
            } else {
                sheet.row_breaks.push(out);
            }
        }
        392 => sheet.in_columns = false,
        394 => sheet.in_columns = true,
        550 => sheet.drawing = related(r, "drawing")?,
        551 => sheet.legacy_drawing = related(r, "legacyDrawing")?,
        552 => sheet.header_drawing = related(r, "legacyDrawingHF")?,
        562 => sheet.picture = related(r, "picture")?,
        _ => {}
    }
    Some(())
}

/// The kind of XML part a kind of binary one becomes; `None` for one that
/// is left out: indexes, the calculation order, and what is not read yet.
fn new_type(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "main" => "sheet.main",
        // The other kinds hold cells too, and other sheets' numbers count
        // them.
        "worksheet" | "dialogsheet" | "macrosheet" | "intlmacrosheet" => "worksheet",
        "chartsheet" => "chartsheet",
        "styles" => "styles",
        "sharedStrings" => "sharedStrings",
        "sheetMetadata" => "sheetMetadata",
        "comments" => "comments",
        "table" => "table",
        "externalLink" => "externalLink",
        "pivotTable" => "pivotTable",
        "pivotCacheDefinition" => "pivotCacheDefinition",
        "pivotCacheRecords" => "pivotCacheRecords",
        "connections" => "connections",
        "queryTable" => "queryTable",
        "slicerCache" => "slicerCache",
        "slicer" => "slicer",
        _ => return None,
    })
}

/// Bytes after their count.
fn sized<'a>(r: &mut Bytes<'a>) -> Option<&'a [u8]> {
    let size = r.u32()? as usize;
    r.take(size)
}

/// First and last row, first and last column.
pub(super) type Range = [u32; 4];

fn read_range(r: &mut Bytes) -> Option<Range> {
    Some([r.u32()?, r.u32()?, r.u32()?, r.u32()?])
}

pub(super) fn range_of([r1, r2, c1, c2]: Range) -> String {
    range_text(r1, r2, c1, c2)
}

pub(super) fn read_ranges(r: &mut Bytes) -> Option<Vec<Range>> {
    let count = r.u32()? as usize;
    // Each takes 16 bytes, so a count the record cannot hold ends here.
    (count <= r.0.len() / 16).then_some(())?;
    (0..count).map(|_| read_range(r)).collect()
}

pub(super) fn ranges_of(ranges: &[Range]) -> String {
    let texts: Vec<String> = ranges.iter().map(|&r| range_of(r)).collect();
    texts.join(" ")
}

/// How many days after that of 1900 the first day of a workbook is that
/// counts from 1904.
pub(super) const DAYS_TO_1904: f64 = 1462.;

/// The cell the formulas of a rule for these ranges are written for.
pub(super) fn top_left(ranges: &[Range]) -> (u32, u32) {
    (
        ranges.iter().map(|r| r[0]).min().unwrap_or(0),
        ranges.iter().map(|r| r[2]).min().unwrap_or(0),
    )
}

/// A number packed into 30 bits.
pub(super) fn rk(bits: u32) -> f64 {
    let value = if bits & 2 != 0 {
        f64::from(bits as i32 >> 2)
    } else {
        f64::from_bits(u64::from(bits & !3) << 32)
    };
    if bits & 1 != 0 { value / 100. } else { value }
}

pub(super) fn read_color(r: &mut Bytes) -> Option<Color> {
    let head = r.u8()?;
    let index = u32::from(r.u8()?);
    let tint = r.i16()?;
    let rgba = r.take(4)?;
    Some(match head >> 1 {
        // Automatic, with an index or, in .xls, a bit that says it was set.
        0 if index != 0 || head & 1 != 0 => Color::Auto,
        1 => Color::Indexed(index),
        2 => Color::Rgb([rgba[0], rgba[1], rgba[2]]),
        3 => Color::Theme(index, f64::from(tint) / 32767.),
        _ => Color::None,
    })
}

fn read_font(r: &mut Bytes) -> Option<Font> {
    let size = r.u16()?;
    let flags = r.u16()?;
    let weight = r.u16()?;
    let vertical = r.u16()?;
    let (underline, family, charset) = (r.u8()?, r.u8()?, r.u8()?);
    r.u8()?;
    let color = read_color(r)?;
    let scheme = r.u8()?;
    Some(Font {
        size,
        bold: weight >= 600,
        italic: flags & 2 != 0,
        strike: flags & 8 != 0,
        outline: flags & 16 != 0,
        shadow: flags & 32 != 0,
        underline,
        vertical,
        family,
        charset,
        color,
        scheme,
        name: r.wide()?,
    })
}

fn read_fill(r: &mut Bytes) -> Option<Fill> {
    let pattern = r.u32()?;
    let front = read_color(r)?;
    let back = read_color(r)?;
    if pattern != 40 {
        return Some(Fill::Pattern {
            pattern,
            front,
            back,
        });
    }
    let path = r.u32()? != 0;
    let degree = r.f64()?;
    let sides = [r.f64()?, r.f64()?, r.f64()?, r.f64()?];
    let mut stops = Vec::new();
    for _ in 0..r.u32()? {
        stops.push((read_color(r)?, r.f64()?));
    }
    Some(Fill::Gradient {
        path,
        degree,
        sides,
        stops,
    })
}

fn read_border(r: &mut Bytes) -> Option<Border> {
    let flags = r.u8()?;
    let mut side = || -> Option<(u8, Color)> {
        let line = r.u8()?;
        r.u8()?;
        Some((line, read_color(r)?))
    };
    let (top, bottom, left, right, diagonal) = (side()?, side()?, side()?, side()?, side()?);
    Some(Border {
        down: flags & 1 != 0,
        up: flags & 2 != 0,
        sides: [left, right, top, bottom, diagonal],
    })
}

fn read_xf(r: &mut Bytes, of_style: bool) -> Option<Xf> {
    let style = r.u16()?;
    let (number, font, fill, border) = (r.u16()?, r.u16()?, r.u16()?, r.u16()?);
    let (rotation, indent) = (r.u8()?, r.u8()?);
    let bits = r.u32()?;
    let bit = |n: u32| bits >> n & 1 != 0;
    // For a style the bits say what it leaves alone.
    let own = (bits >> 16 & 0x3F) as u8;
    Some(Xf {
        style: (!of_style).then_some(style),
        number,
        font,
        fill,
        border,
        rotation,
        indent,
        horizontal: (bits & 7) as u16,
        vertical: (bits >> 3 & 7) as u16,
        wrap: bit(6),
        justify_last: bit(7),
        shrink: bit(8),
        reading: (bits >> 10 & 3) as u16,
        locked: bit(12),
        hidden: bit(13),
        pivot: bit(14),
        quote: bit(15),
        applied: if of_style { !own & 0x3F } else { own },
    })
}

fn read_rich(r: &mut Bytes) -> Option<Rich> {
    let flags = r.u8()?;
    let text = r.wide()?;
    let mut runs = Vec::new();
    if flags & 1 != 0 {
        for _ in 0..r.u32()? {
            runs.push((usize::from(r.u16()?), Some(usize::from(r.u16()?))));
        }
    }
    Some(Rich { text, runs })
}

/// The text of a string or a note with its phonetic guides, and whether
/// there are none that could not be read.
fn string_xml(r: &mut Bytes, fonts: &[Font]) -> (String, bool) {
    let guided = r.0.first().is_some_and(|flags| flags & 2 != 0);
    let Some(rich) = read_rich(r) else {
        return (Rich::default().xml(fonts), !guided);
    };
    let text = rich.xml(fonts);
    if !guided {
        return (text, true);
    }
    match guides_xml(r, rich.text.encode_utf16().count()) {
        Some(guides) => (text + &guides, true),
        None => (text, false),
    }
}

/// The phonetic guides of a string with `size` characters.
fn guides_xml(r: &mut Bytes, size: usize) -> Option<String> {
    let words: Vec<u16> = r.wide()?.encode_utf16().collect();
    let count = r.u32()?;
    // Where each begins in the words of all, and what it stands over.
    let mut guides = Vec::new();
    for _ in 0..count {
        let [start, over, long] = [r.u16()?, r.u16()?, r.u16()?].map(usize::from);
        guides.push((start.min(words.len()), over, over + long));
    }
    if guides.is_empty() && !words.is_empty() {
        // One over all of the text says no more than its words.
        guides.push((0, 0, size));
    }
    // Said without a guide, too: how one would look.
    let (font, look) = (r.u16()?, r.u16()?);
    let mut out = String::new();
    // Each starts after the last, or a file could say the same words over
    // and over.
    let mut done = 0;
    for (i, &(start, from, to)) in guides.iter().enumerate() {
        let start = start.max(done);
        let end = guides.get(i + 1).map_or(words.len(), |next| next.0);
        let end = end.max(start);
        done = end;
        let (from, to) = (from.min(size), to.min(size));
        let guide = Rich {
            text: String::from_utf16_lossy(&words[start..end]),
            runs: Vec::new(),
        };
        let _ = write!(
            out,
            r#"<rPh sb="{from}" eb="{to}">{}</rPh>"#,
            guide.xml(&[])
        );
    }
    let look = usize::from(look);
    Some(out + &guide_look(font, look & 3, look >> 2 & 3))
}

/// The look of a conditional format or a table's element: a list of
/// properties, each with its number and size.
pub(super) fn dxf_xml(mut r: Bytes) -> Option<String> {
    r.u16()?;
    r.u16()?;
    let count = r.u16()?;
    let mut font: Vec<(u8, String)> = Vec::new();
    let mut number_id = None;
    let mut number_code = None;
    let mut pattern = None;
    let mut colors = [Color::None; 2];
    let mut gradient: Option<(bool, f64, [f64; 4])> = None;
    let mut stops = Vec::new();
    let mut sides: Vec<(u8, String)> = Vec::new();
    let mut diagonal = String::new();
    let mut alignment = String::new();
    let mut protection = String::new();
    let on = |name: &str, value: u8| {
        if value != 0 {
            format!("<{name}/>")
        } else {
            format!(r#"<{name} val="0"/>"#)
        }
    };
    for _ in 0..count {
        let kind = r.u16()?;
        let size = usize::from(r.u16()?).checked_sub(4)?;
        let mut p = Bytes(r.take(size)?);
        let _ = (|| -> Option<()> {
            match kind {
                0 => pattern = Some(u32::from(p.u8()?)),
                1 => colors[0] = read_color(&mut p)?,
                2 => colors[1] = read_color(&mut p)?,
                3 => {
                    let path = p.u32()? != 0;
                    let degree = p.f64()?;
                    gradient = Some((path, degree, [p.f64()?, p.f64()?, p.f64()?, p.f64()?]));
                }
                4 => {
                    p.u16()?;
                    let position = p.f64()?;
                    stops.push((read_color(&mut p)?, position));
                }
                5 => font.push((8, read_color(&mut p)?.xml("color"))),
                6..=12 => {
                    let (order, side) = [
                        (3, "top"),
                        (4, "bottom"),
                        (1, "left"),
                        (2, "right"),
                        (5, "diagonal"),
                        (6, "vertical"),
                        (7, "horizontal"),
                    ][usize::from(kind) - 6];
                    let color = read_color(&mut p)?;
                    sides.push((order, side_xml(side, p.u16()? as u8, color)));
                }
                13 => diagonal += &flag("diagonalUp", p.u8()? != 0),
                14 => diagonal += &flag("diagonalDown", p.u8()? != 0),
                15 => {
                    if let Some(name) = horizontal_name(p.u8()?.into()) {
                        alignment += &attr("horizontal", name);
                    }
                }
                16 => {
                    if let Some(name) = vertical_name(p.u8()?.into()) {
                        alignment += &attr("vertical", name);
                    }
                }
                17 => alignment += &attr("textRotation", p.u8()?),
                18 => alignment += &attr("indent", p.u16()?),
                20 => alignment += &attr("wrapText", p.u8()?),
                22 => alignment += &attr("shrinkToFit", p.u8()?),
                24 => {
                    let count = p.u16()?;
                    let name = p.utf16(usize::from(count))?;
                    font.push((9, format!(r#"<name val="{}"/>"#, text_value(&name))));
                }
                25 => font.push((0, on("b", u8::from(p.u16()? >= 600)))),
                26 => font.push((5, underline_xml(p.u16()?))),
                27 => {
                    let place = ["baseline", "superscript", "subscript"]
                        .get(usize::from(p.u16()?))
                        .copied()?;
                    font.push((6, format!(r#"<vertAlign val="{place}"/>"#)));
                }
                28 => font.push((1, on("i", p.u8()?))),
                29 => font.push((2, on("strike", p.u8()?))),
                30 => font.push((3, on("outline", p.u8()?))),
                31 => font.push((4, on("shadow", p.u8()?))),
                36 => {
                    let size = f64::from(p.u32()?) / 20.;
                    font.push((7, format!(r#"<sz val="{size}"/>"#)));
                }
                38 => {
                    let count = p.u16()?;
                    number_code = Some(p.utf16(usize::from(count))?);
                }
                41 => number_id = Some(p.u16()?),
                43 => protection += &attr("locked", p.u8()?),
                44 => protection += &attr("hidden", p.u8()?),
                _ => {}
            }
            Some(())
        })();
    }
    let mut out = String::from("<dxf>");
    if !font.is_empty() {
        font.sort_by_key(|f| f.0);
        let font: String = font.into_iter().map(|f| f.1).collect();
        let _ = write!(out, "<font>{font}</font>");
    }
    if let Some(id) = number_id {
        let code = number_code.unwrap_or_default();
        let _ = write!(
            out,
            r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
            text_value(&code)
        );
    }
    if let Some((path, degree, sides)) = gradient {
        out += &Fill::Gradient {
            path,
            degree,
            sides,
            stops,
        }
        .xml();
    } else if pattern.is_some() || colors != [Color::None; 2] {
        out += "<fill><patternFill";
        if let Some(pattern) = pattern {
            out += &attr("patternType", pattern_name(pattern));
        }
        let [front, back] = colors;
        let _ = write!(
            out,
            ">{}{}</patternFill></fill>",
            front.xml("fgColor"),
            back.xml("bgColor")
        );
    }
    if !alignment.is_empty() {
        let _ = write!(out, "<alignment{alignment}/>");
    }
    if !sides.is_empty() {
        sides.sort_by_key(|s| s.0);
        let sides: String = sides.into_iter().map(|s| s.1).collect();
        let _ = write!(out, "<border{diagonal}>{sides}</border>");
    }
    if !protection.is_empty() {
        let _ = write!(out, "<protection{protection}/>");
    }
    Some(out + "</dxf>")
}

/// The start of a table style, whose `flags` say what it is for.
pub(super) fn table_style(name: &str, flags: u16, count: u32) -> String {
    let mut out = format!(r#"<tableStyle name="{}""#, text_value(name));
    for (bit, of) in ["pivot", "table"].into_iter().enumerate() {
        if flags >> bit & 1 == 0 {
            out += &attr(of, 0);
        }
    }
    out + &attr("count", count) + ">"
}

/// The look a table style gives a part of a table.
pub(super) fn table_style_element(element: u32, size: u32, look: u32) -> Option<String> {
    let name = table_element_name(element)?;
    let mut out = format!(r#"<tableStyleElement type="{name}""#);
    if size != 1 {
        out += &attr("size", size);
    }
    Some(out + &attr("dxfId", look) + "/>")
}

/// The part of a table a style's element is for.
fn table_element_name(element: u32) -> Option<&'static str> {
    [
        "wholeTable",
        "headerRow",
        "totalRow",
        "firstColumn",
        "lastColumn",
        "firstRowStripe",
        "secondRowStripe",
        "firstColumnStripe",
        "secondColumnStripe",
        "firstHeaderCell",
        "lastHeaderCell",
        "firstTotalCell",
        "lastTotalCell",
        "firstSubtotalColumn",
        "secondSubtotalColumn",
        "thirdSubtotalColumn",
        "firstSubtotalRow",
        "secondSubtotalRow",
        "thirdSubtotalRow",
        "blankRow",
        "firstColumnSubheading",
        "secondColumnSubheading",
        "thirdColumnSubheading",
        "firstRowSubheading",
        "secondRowSubheading",
        "thirdRowSubheading",
        "pageFieldLabels",
        "pageFieldValues",
    ]
    .get(element as usize)
    .copied()
}

/// The names of the parts of a book another refers to: its sheets, and
/// the names it defines.
fn external_names(data: &[u8]) -> (Vec<String>, Vec<(String, Vec<u8>)>) {
    let mut sheets = Vec::new();
    let mut names: Vec<(String, Vec<u8>)> = Vec::new();
    for (kind, mut r) in known(data) {
        match kind {
            359 => {
                for _ in 0..r.u32().unwrap_or(0) {
                    let Some(name) = r.wide() else { break };
                    sheets.push(name);
                }
            }
            577 => names.push((r.wide().unwrap_or_default(), Vec::new())),
            585 => {
                let size = r.u32().unwrap_or(0) as usize;
                if let (Some(tokens), Some(name)) = (r.take(size), names.last_mut()) {
                    name.1 = tokens.to_vec();
                }
            }
            _ => {}
        }
    }
    (sheets, names)
}

struct NameRecord {
    /// As formulas have it, and as the file's list of names does.
    text: String,
    full: String,
    sheet: Option<u32>,
    hidden: bool,
    /// What else the file says of it.
    flags: u32,
    /// The key that runs the macro it is.
    key: u8,
    /// Not a name of the book's: a function newer than the format, a
    /// parameter of `LET`, a macro.
    special: bool,
    /// The formula and what follows it.
    formula: Vec<u8>,
}

impl NameRecord {
    fn read(mut r: Bytes) -> Option<Self> {
        let flags = r.u32()?;
        let key = r.u8()?;
        let sheet = r.u32()?;
        let text = r.wide()?;
        let builtin = flags & 0x20 != 0;
        let text_is_special = text.starts_with("_xl");
        Some(Self {
            full: if builtin {
                format!("_xlnm.{text}")
            } else {
                text.clone()
            },
            text,
            sheet: (sheet != u32::MAX).then_some(sheet),
            hidden: flags & 1 != 0,
            flags,
            key,
            // Of the macros those of the workbook's own refer to something.
            special: flags & 0x20000 != 0 || (flags & 0xA != 0 && text_is_special),
            formula: r.0.to_vec(),
        })
    }
}

struct TableHead {
    range: Range,
    id: u32,
    headers: u32,
    totals: u32,
    flags: u32,
    looks: [u32; 6],
    name: String,
    display: String,
    comment: Option<String>,
    styles: [Option<String>; 3],
}

impl TableHead {
    fn read(mut r: Bytes) -> Option<Self> {
        let range = read_range(&mut r)?;
        r.u32()?;
        let (id, headers, totals, flags) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        let mut looks = [u32::MAX; 6];
        for look in &mut looks {
            *look = r.u32()?;
        }
        r.u32()?;
        let name = r.wide_or_none()?;
        let display = r.wide_or_none()?.or_else(|| name.clone())?;
        let comment = r.wide_or_none()?;
        Some(Self {
            range,
            id,
            headers,
            totals,
            flags,
            looks,
            name: name.unwrap_or_else(|| display.clone()),
            display,
            comment,
            styles: [(); 3].map(|()| r.wide_or_none().flatten()),
        })
    }
}

struct TableColumn {
    id: u32,
    function: u32,
    looks: [u32; 3],
    /// The field of its query it shows, or none, and the name that has.
    field: u32,
    unique: Option<String>,
    caption: String,
    total: Option<String>,
    styles: [Option<String>; 3],
}

impl TableColumn {
    fn read(mut r: Bytes) -> Option<Self> {
        let (id, function) = (r.u32()?, r.u32()?);
        let looks = [r.u32()?, r.u32()?, r.u32()?];
        let field = r.u32()?;
        let unique = r.wide_or_none()?;
        let caption = r.wide_or_none()?.or_else(|| unique.clone())?;
        Some(Self {
            id,
            function,
            looks,
            field,
            unique,
            caption,
            total: r.wide_or_none()?,
            styles: [(); 3].map(|()| r.wide_or_none().flatten()),
        })
    }
}

/// The attributes of a what-if data table's formula.
pub(super) fn data_table(mut r: Bytes) -> Option<String> {
    let range = read_range(&mut r)?;
    let (row1, col1, row2, col2) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?);
    let flags = r.u8()?;
    let mut out = attr("ref", range_of(range));
    out += &flag("dt2D", flags & 2 != 0);
    out += &flag("dtr", flags & 1 != 0);
    out += &flag("del1", flags & 4 != 0);
    out += &flag("del2", flags & 8 != 0);
    out += &attr("r1", range_of([row1, row1, col1, col1]));
    if flags & 2 != 0 {
        out += &attr("r2", range_of([row2, row2, col2, col2]));
    }
    Some(out)
}

/// What the flags of `BrtWbProp` say of a workbook, as `workbookPr` does.
fn book_flags(flags: u32) -> String {
    let mut out = flag("date1904", flags & 1 != 0);
    match flags >> 13 & 3 {
        1 => out += &attr("showObjects", "placeholders"),
        2 => out += &attr("showObjects", "none"),
        _ => {}
    }
    match flags >> 8 & 3 {
        1 => out += &attr("updateLinks", "never"),
        2 => out += &attr("updateLinks", "always"),
        _ => {}
    }
    for (bit, name, usual) in BOOK_FLAGS {
        let is_set = flags >> bit & 1 != 0;
        let value = is_set != is_opposite(name);
        if value != usual {
            out += &attr(name, u8::from(value));
        }
    }
    out
}

/// The bits of `BrtWbProp` that are attributes of `workbookPr`, with what
/// each is when it is not said.
const BOOK_FLAGS: [(u32, &str, bool); 11] = [
    (2, "showBorderUnselectedTables", true),
    // Personal information is left out of each save.
    (3, "filterPrivacy", false),
    (4, "promptedSolutions", false),
    (5, "showInkAnnotation", true),
    (6, "backupFile", false),
    (7, "saveExternalLinkValues", true),
    (10, "hidePivotFieldList", false),
    (11, "publishItems", false),
    (12, "checkCompatibility", false),
    (15, "showPivotChartFilter", false),
    (16, "autoCompressPictures", true),
];

/// Whether the bit of an attribute of `workbookPr` says the opposite.
fn is_opposite(name: &str) -> bool {
    matches!(
        name,
        "showBorderUnselectedTables" | "saveExternalLinkValues"
    )
}

/// Who set the password for writing.
fn user_name(r: &mut Bytes) -> String {
    let name = r.wide_or_none().flatten().filter(|n| !n.is_empty());
    name.map_or_else(String::new, |name| {
        format!(r#" userName="{}""#, text_value(&name))
    })
}

pub(super) fn book_protection(flags: u16) -> String {
    flag("lockStructure", flags & 1 != 0)
        + &flag("lockWindows", flags & 2 != 0)
        + &flag("lockRevision", flags & 4 != 0)
}

/// A password's hash, its salt and how it was made, as the attributes
/// whose names start with `prefix`.
fn hash_attributes(r: &mut Bytes, prefix: &str, spin: u32) -> Option<String> {
    use base64::Engine;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let hash = sized(r)?;
    let salt = sized(r)?;
    let algorithm = r.wide_or_none()?.unwrap_or_default();
    if hash.is_empty() {
        return Some(String::new());
    }
    let name = |name: &str| {
        if prefix.is_empty() {
            let mut chars = name.chars();
            chars
                .next()
                .map(|c| c.to_ascii_lowercase())
                .into_iter()
                .chain(chars)
                .collect()
        } else {
            format!("{prefix}{name}")
        }
    };
    Some(
        attr(&name("AlgorithmName"), algorithm)
            + &attr(&name("HashValue"), encode(hash))
            + &attr(&name("SaltValue"), encode(salt))
            + &attr(&name("SpinCount"), spin),
    )
}

/// What a protected sheet allows, `Some(None)` when it is not protected.
#[allow(clippy::option_option)]
pub(super) fn sheet_protection(r: &mut Bytes) -> Option<Option<String>> {
    let locked = r.u32()? != 0;
    let mut out = attr("sheet", 1);
    for (name, usual) in [
        ("objects", true),
        ("scenarios", true),
        ("formatCells", false),
        ("formatColumns", false),
        ("formatRows", false),
        ("insertColumns", false),
        ("insertRows", false),
        ("insertHyperlinks", false),
        ("deleteColumns", false),
        ("deleteRows", false),
        ("selectLockedCells", true),
        ("sort", false),
        ("autoFilter", false),
        ("pivotTables", false),
        ("selectUnlockedCells", true),
    ] {
        let allowed = r.u32()? != 0;
        if allowed != usual {
            out += &attr(name, u8::from(!allowed));
        }
    }
    Some(locked.then_some(out))
}

pub(super) fn sheet_properties(r: &mut Bytes) -> Option<String> {
    let low = r.u16()?;
    let high = r.u8()?;
    let bit = |n: u16| low >> n & 1 != 0;
    let color = read_color(r)?.xml("tabColor");
    let _ = (r.u32()?, r.u32()?);
    let code = r.wide_or_none().flatten().filter(|c| !c.is_empty());
    let mut out = String::from("<sheetPr");
    if let Some(code) = code {
        out += &format!(r#" codeName="{}""#, text_value(&code));
    }
    out += &flag("filterMode", high & 1 != 0);
    out.push('>');
    out += &color;
    let mut outline = flag("applyStyles", bit(5));
    for (n, name) in [
        (6, "summaryBelow"),
        (7, "summaryRight"),
        (10, "showOutlineSymbols"),
    ] {
        if !bit(n) {
            outline += &attr(name, 0);
        }
    }
    if !outline.is_empty() {
        let _ = write!(out, "<outlinePr{outline}/>");
    }
    let mut page = String::new();
    if !bit(0) {
        page += &attr("autoPageBreaks", 0);
    }
    page += &flag("fitToPage", bit(8));
    if !page.is_empty() {
        let _ = write!(out, "<pageSetUpPr{page}/>");
    }
    Some(out + "</sheetPr>")
}

#[derive(Default)]
pub(super) struct View {
    attributes: String,
    pub pane: String,
    pub selections: String,
}

impl View {
    pub(super) fn read(r: &mut Bytes) -> Option<Self> {
        let flags = r.u16()?;
        let kind = r.u32()?;
        let (top, left) = (r.u32()?, r.u32()?);
        let color = r.u8()?;
        r.take(3)?;
        let zooms = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
        let window = r.u32()?;
        let mut out = String::new();
        for (bit, name, usual) in [
            (0, "windowProtection", false),
            (1, "showFormulas", false),
            (2, "showGridLines", true),
            (3, "showRowColHeaders", true),
            (4, "showZeros", true),
            (5, "rightToLeft", false),
            (6, "tabSelected", false),
            (7, "showRuler", true),
            (8, "showOutlineSymbols", true),
            (9, "defaultGridColor", true),
            (10, "showWhiteSpace", true),
        ] {
            // The last bit says the space is hidden.
            let set = (flags >> bit & 1 != 0) != (bit == 10);
            if set != usual {
                out += &attr(name, u8::from(set));
            }
        }
        match kind {
            1 => out += &attr("view", "pageBreakPreview"),
            2 => out += &attr("view", "pageLayout"),
            _ => {}
        }
        if (top, left) != (0, 0) {
            out += &attr("topLeftCell", range_of([top, top, left, left]));
        }
        if flags & 0x200 == 0 {
            out += &attr("colorId", color);
        }
        for ((name, usual), zoom) in [
            ("zoomScale", 100),
            ("zoomScaleNormal", 0),
            ("zoomScaleSheetLayoutView", 0),
            ("zoomScalePageLayoutView", 0),
        ]
        .iter()
        .zip(zooms)
        {
            if zoom != *usual && zoom != 0 {
                out += &attr(name, zoom);
            }
        }
        out += &attr("workbookViewId", window);
        Some(Self {
            attributes: out,
            ..Self::default()
        })
    }

    pub(super) fn xml(&self) -> String {
        format!(
            "<sheetView{}>{}{}</sheetView>",
            self.attributes, self.pane, self.selections
        )
    }
}

pub(super) const PANES: [&str; 4] = ["bottomRight", "topRight", "bottomLeft", "topLeft"];

pub(super) fn pane(r: &mut Bytes) -> Option<String> {
    let (x, y) = (r.f64()?, r.f64()?);
    let (top, left) = (r.u32()?, r.u32()?);
    let active = r.u32()? as usize;
    let flags = r.u8()?;
    let mut out = String::from("<pane");
    if x != 0. {
        out += &attr("xSplit", x);
    }
    if y != 0. {
        out += &attr("ySplit", y);
    }
    out += &attr("topLeftCell", range_of([top, top, left, left]));
    out += &attr("activePane", PANES.get(active)?);
    match flags & 3 {
        0 => {}
        // Split first and then frozen, or frozen at once.
        1 => out += &attr("state", "frozenSplit"),
        _ => out += &attr("state", "frozen"),
    }
    Some(out + "/>")
}

pub(super) fn selection(r: &mut Bytes) -> Option<String> {
    let pane = r.u32()? as usize;
    let (row, col) = (r.u32()?, r.u32()?);
    let active = r.u32()?;
    let ranges = read_ranges(r)?;
    let mut out = String::from("<selection");
    if pane != 3 {
        out += &attr("pane", PANES.get(pane)?);
    }
    if (row, col) == (0, 0) && ranges == [[0; 4]] {
        // The cell a view starts on goes without saying.
        return Some(out + "/>");
    }
    out += &attr("activeCell", range_of([row, row, col, col]));
    if active != 0 {
        out += &attr("activeCellId", active);
    }
    out += &attr("sqref", ranges_of(&ranges));
    Some(out + "/>")
}

/// The conditional formats, as their records come.
#[derive(Default)]
struct Conditional {
    out: String,
    /// The element of some cells' rules is begun and not ended.
    open: bool,
    /// The cell the formulas are written for.
    at: (u32, u32),
    rule: Rule,
    /// The open scale's, bars' or icons' tag, its places and its colours.
    tag: String,
    places: String,
    colors: String,
}

impl Conditional {
    fn end(&mut self) {
        if std::mem::take(&mut self.open) {
            self.out += "</conditionalFormatting>";
        }
    }

    fn xml(mut self) -> String {
        self.end();
        self.out
    }

    fn record(&mut self, converter: &mut Converter, kind: u16, mut r: Bytes) -> Option<()> {
        match kind {
            461 => {
                self.end();
                r.u32()?;
                let pivot = r.u32()?;
                // One of a PivotTable may have no cells just now.
                let none = pivot != 0 && matches!(r.clone().u32(), Some(0 | u32::MAX));
                let ranges = if none {
                    Vec::new()
                } else {
                    read_ranges(&mut r)?
                };
                self.at = top_left(&ranges);
                self.out += "<conditionalFormatting";
                self.out += &flag("pivot", pivot != 0);
                if !none {
                    self.out += &attr("sqref", ranges_of(&ranges));
                }
                self.out.push('>');
                self.open = true;
            }
            462 => self.end(),
            463 => {
                self.rule = Rule::default();
                let (kind, template) = (r.u32()?, r.u32()?);
                let look = r.u32()?;
                let (priority, param) = (r.u32()?, r.u32()?);
                r.take(8)?;
                let flags = r.u16()?;
                let present = [r.u32()? != 0, r.u32()? != 0, r.u32()? != 0];
                let text = r.wide_or_none()?;
                let mut formulas = Vec::new();
                for _ in present.iter().filter(|p| **p) {
                    formulas.push(converter.formula_text(&mut r, self.at)?);
                }
                self.rule = Rule {
                    kind,
                    template,
                    look: (look != u32::MAX).then_some(look),
                    priority,
                    param,
                    text,
                    formulas,
                    ..Rule::default()
                };
                self.rule.set_flags(flags);
            }
            464 => {
                let rule = std::mem::take(&mut self.rule).xml();
                if let Some(rule) = rule.filter(|_| self.open) {
                    self.out += &rule;
                }
            }
            465 => {
                let set = r.u32()?;
                let flags = r.u16()?;
                self.tag = String::from("<iconSet");
                if set != 3 {
                    self.tag += &attr("iconSet", icon_set_name(set)?);
                }
                if flags & 2 != 0 {
                    self.tag += &attr("showValue", 0);
                }
                self.tag += &flag("reverse", flags & 4 != 0);
            }
            467 => {
                let (min, max, shown) = (r.u8()?, r.u8()?, r.u8()?);
                self.tag = String::from("<dataBar");
                if min != 10 {
                    self.tag += &attr("minLength", min);
                }
                if max != 90 {
                    self.tag += &attr("maxLength", max);
                }
                if shown == 0 {
                    self.tag += &attr("showValue", 0);
                }
            }
            469 => self.tag = String::from("<colorScale"),
            466 | 468 | 470 => {
                let name = self.tag.get(1..)?.split(' ').next().unwrap_or_default();
                self.rule.inner = format!("{}>{}{}</{name}>", self.tag, self.places, self.colors);
                self.tag.clear();
                self.places.clear();
                self.colors.clear();
            }
            471 => {
                let kind = r.u32()?;
                let value = r.f64()?;
                r.u32()?;
                let reached = r.u32()? != 0;
                let formula = r.u32()? != 0;
                let text = if formula {
                    converter.formula_text(&mut r, self.at)?
                } else {
                    number(value)
                };
                let kind = match kind {
                    1 => "num",
                    2 => "min",
                    3 => "max",
                    4 => "percent",
                    5 => "percentile",
                    _ => "formula",
                };
                self.places += &format!(r#"<cfvo type="{kind}""#);
                if !matches!(kind, "min" | "max") {
                    self.places += &format!(r#" val="{}""#, text_value(&text));
                }
                if !reached && self.tag.starts_with("<iconSet") {
                    self.places += &attr("gte", 0);
                }
                self.places += "/>";
            }
            564 => self.colors += &read_color(&mut r)?.xml("color"),
            _ => {}
        }
        Some(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The records `list`, each a kind and what it holds.
    pub(super) fn records(list: &[(u16, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, data) in list {
            if *kind < 0x80 {
                out.push(*kind as u8);
            } else {
                out.extend([(kind & 0x7F) as u8 | 0x80, (kind >> 7) as u8]);
            }
            let mut size = data.len();
            while size >= 0x80 {
                out.push(size as u8 | 0x80);
                size >>= 7;
            }
            out.push(size as u8);
            out.extend(*data);
        }
        out
    }

    pub(super) fn numbers(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    pub(super) fn text(s: &str) -> Vec<u8> {
        let units: Vec<u16> = s.encode_utf16().collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
        out
    }

    fn converter(part: Vec<u8>) -> Converter {
        let mut parts = Parts::default();
        parts.add("xl/part.bin".into(), part);
        Converter::new(parts, "xl/workbook.bin".into(), 1000)
    }

    /// `xml` ends every element it begins, and no other.
    fn assert_whole(xml: &str) {
        let mut reader = quick_xml::Reader::from_str(xml);
        loop {
            match reader.read_event() {
                Ok(quick_xml::events::Event::Eof) => break,
                Ok(_) => {}
                Err(e) => panic!("{e}: {xml}"),
            }
        }
    }

    #[test]
    fn parts_whose_names_differ_in_case_are_one() {
        let mut parts = Parts::default();
        parts.add("xl/A.bin".into(), vec![1]);
        parts.add("XL/a.BIN".into(), vec![2]);
        assert_eq!(parts.list.len(), 1);
        assert_eq!(parts.get("xl/a.bin"), Some(&[1][..]));
    }

    /// A record that is cut short is left out, and so is the end of what
    /// it would have begun; one that is never ended is ended all the same.
    #[test]
    fn what_is_written_is_whole_whatever_is_cut_short() {
        let cut: &[u8] = &[1];
        let area = numbers(&[0, 9, 0, 3]);
        let one_area = [numbers(&[1]), area.clone()].concat();
        // The rules of an area: a head of flags, its cells, no formulas.
        let begun = [numbers(&[0, 0]), one_area.clone()].concat();
        let newer = [numbers(&[2, 1, 0]), one_area].concat();
        // A sparkline group with a date axis whose formula cannot be said.
        let odd = [numbers(&[4, 1, 0, 1, 0]), vec![0x7F]].concat();
        for list in [
            &[(461, cut), (464, &[]), (462, &[])][..],
            &[(461, &begun), (461, &begun)],
            &[(462, &[]), (461, &begun)],
            &[(35, &[]), (1046, &odd), (1047, &[])],
            &[(35, &[]), (1046, &newer), (1046, &newer)],
            &[(35, &[]), (1041, &odd), (1043, &newer), (1042, &[])],
            &[(145, &[]), (0, cut), (0, cut), (146, &[])],
        ] {
            let part = records(list);
            for at in 0..=list.len() {
                let part = [&part[..], &records(&list[at..])].concat();
                assert_whole(&converter(part).sheet("xl/part.bin"));
            }
        }
        let comment = [numbers(&[0]), area.clone()].concat();
        let notes = [
            (635, &comment[..]),
            (636, &[]),
            (636, &[]),
            (637, &[]),
            (635, &comment),
        ];
        assert_whole(&converter(records(&notes)).comments("xl/part.bin"));
        let style = [vec![3, 0], numbers(&[1]), text("Mine")].concat();
        let styles = [(510, cut), (511, &[]), (510, &style), (510, &style)];
        assert_whole(&converter(records(&styles)).styles("xl/part.bin"));
        let book = [vec![0, 0], text("rId1")].concat();
        let sheet = [numbers(&[0]), vec![0]].concat();
        let row = numbers(&[4]);
        let number = [numbers(&[2]), 7f64.to_le_bytes().to_vec()].concat();
        let external = [
            (360, &book[..]),
            (368, &number),
            (364, &[]),
            (363, &sheet),
            (366, &row),
            (368, &number),
            (363, &sheet),
            (366, &row),
        ];
        let xml = converter(records(&external)).external("xl/part.bin");
        assert_whole(&xml);
        assert_eq!(xml.matches("<cell ").count(), 1);
    }

    #[test]
    fn a_view_is_written_once() {
        let mut one = vec![0; 30];
        one[14] = 100;
        let part = records(&[(137, &one), (138, &[]), (138, &[]), (138, &[])]);
        let xml = converter(part).sheet("xl/part.bin");
        assert_eq!(xml.matches("workbookViewId").count(), 1);
    }

    /// The part of another book is read for the first record that names
    /// it: a file could name one with many names many times.
    #[test]
    fn another_books_part_is_read_once() {
        let mut converter = converter(Vec::new());
        let relation = text("rId1");
        converter.parts.add(
            "xl/workbook.bin".into(),
            records(&[(355, &relation), (355, &relation), (355, &relation)]),
        );
        converter.parts.add(
            "xl/_rels/workbook.bin.rels".into(),
            br#"<Relationships><Relationship Id="rId1" Type="t" Target="other.bin"/></Relationships>"#
                .to_vec(),
        );
        converter.parts.add(
            "xl/other.bin".into(),
            records(&[(577, &text("One")), (577, &text("Two"))]),
        );
        converter.workbook();
        assert_eq!(converter.refs.others.len(), 2);
        assert_eq!(converter.refs.others[&(1, 2)], "Two");
    }

    #[test]
    fn phonetic_guides_are_read_or_missed() {
        let string = |guides: &[u8]| [vec![2], text("東京都"), guides.to_vec()].concat();
        let read = |guides: &[u8]| {
            let mut converter = converter(records(&[(19, &string(guides))]));
            let strings = converter.strings("xl/part.bin");
            // The same in a note.
            let note = [(635, &[0; 36][..]), (637, &string(guides)), (636, &[])];
            let mut notes = self::converter(records(&note));
            let list = notes.comments("xl/part.bin");
            let missed = converter.missing.contains(PHONETIC);
            assert_eq!(notes.missing.contains(PHONETIC), missed);
            let start = strings.find("<si>").unwrap() + 4;
            let strings = strings[start..].trim_end_matches("</si></sst>").to_owned();
            assert!(list.contains(&strings));
            (strings, missed)
        };
        let halves = |all: &[u16]| all.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
        let whole = [
            text("ab c"),
            numbers(&[2]),
            halves(&[0, 0, 2, 2, 2, 1, 0, 0x3A]),
        ]
        .concat();
        let guides = r#"<rPh sb="0" eb="2"><t>ab</t></rPh><rPh sb="2" eb="3"><t xml:space="preserve"> c</t></rPh><phoneticPr fontId="0" alignment="center"/>"#
            .replace("fontId=\"0\"", "fontId=\"0\" type=\"Hiragana\"");
        assert_eq!(read(&whole), (format!("<t>東京都</t>{guides}"), false));
        for cut in [0, 5, whole.len() - 1] {
            assert_eq!(read(&whole[..cut]), ("<t>東京都</t>".into(), true));
        }
        // One guide over all of it.
        let one = [text("ab"), numbers(&[0]), halves(&[0, 0x35])].concat();
        let guide = r#"<rPh sb="0" eb="3"><t>ab</t></rPh><phoneticPr fontId="0"/>"#;
        assert_eq!(read(&one), (format!("<t>東京都</t>{guide}"), false));
        // How one would look where there is none, and guides that would
        // say the same words again.
        let none = [text(""), numbers(&[0]), halves(&[1, 0x35])].concat();
        let look = r#"<t>東京都</t><phoneticPr fontId="1"/>"#;
        assert_eq!(read(&none), (look.into(), false));
        let mut again = [text(&"x".repeat(1000)), numbers(&[1000])].concat();
        for _ in 0..500 {
            again.extend(halves(&[0, 0, 9, 1000, 0, 9]));
        }
        again.extend(halves(&[0, 0x35]));
        let (again, _) = read(&again);
        assert_eq!(again.matches('x').count(), 1000);
    }

    #[test]
    fn views_and_sorts_are_missed() {
        let mut converter = converter(records(&[(145, &[]), (146, &[]), (530, &[]), (531, &[])]));
        converter
            .parts
            .add("xl/workbook.bin".into(), records(&[(397, &[])]));
        converter.workbook();
        assert!(converter.missing.contains("custom views"));
        assert!(!converter.missing.contains(SORTING));
        converter.sheet("xl/part.bin");
        assert!(converter.missing.contains(SORTING));
    }

    /// How a sheet looks in a view and how it was consolidated are named
    /// when they cannot be read, and a view that is never ended still is
    /// one.
    #[test]
    fn a_sheets_views_and_consolidation_are_read_or_missed() {
        let view = [
            &[7; 16][..],
            &numbers(&[1, 50, 64, 0x2000_003C, 0, 0, 0, 0]),
        ]
        .concat();
        let read = |list: &[(u16, &[u8])]| {
            let list = [&[(145, &[][..]), (146, &[])], list].concat();
            let mut converter = converter(records(&list));
            let sheet = converter.sheet("xl/part.bin");
            assert_whole(&sheet);
            (sheet, converter.missing)
        };
        let named = |missed: &BTreeSet<&'static str>, what| missed.iter().eq([&what]);
        let (sheet, missed) = read(&[(422, &[]), (423, &view)]);
        assert!(missed.is_empty(), "{missed:?}");
        assert!(sheet.contains(r#"-0707-070707070707}" scale="50"></customSheetView>"#));
        // One that is cut short, a selection in one that is, and a sort.
        let (sheet, missed) = read(&[(422, &[]), (423, &view[..30]), (424, &[]), (425, &[])]);
        assert!(!sheet.contains("customSheetView"));
        assert!(named(&missed, VIEWS), "{missed:?}");
        let (sheet, missed) = read(&[(423, &view), (152, &[1]), (424, &[])]);
        assert!(sheet.contains("customSheetView") && !sheet.contains("<selection"));
        assert!(named(&missed, VIEWS), "{missed:?}");
        let (_, missed) = read(&[(423, &view), (161, &[0; 16]), (530, &[]), (531, &[])]);
        assert!(named(&missed, SORTING), "{missed:?}");
        // One of a function there is none of.
        let (sheet, missed) = read(&[(495, &[8, 0xF4]), (496, &[])]);
        assert!(sheet.contains(r#"<dataConsolidate link="1"/>"#) && missed.is_empty());
        let (sheet, missed) = read(&[(495, &[11, 0]), (496, &[])]);
        assert!(!sheet.contains("dataConsolidate"));
        assert!(named(&missed, CONSOLIDATED), "{missed:?}");
    }

    /// A workbook can name a cache or a sheet as often as it likes: what
    /// the name leads to is looked for once.
    #[test]
    fn caches_and_sheets_named_often_are_looked_for_once() {
        let started = std::time::Instant::now();
        let mut converter = converter(Vec::new());
        let sheet = [numbers(&[0, 1]), text("rId1"), text("One")].concat();
        let cache = [numbers(&[1]), text("rId2")].concat();
        let mut main = records(&[(156, &sheet)]).repeat(20_000);
        main.extend(records(&[(386, &cache)]).repeat(20_000));
        converter.parts.add("xl/workbook.bin".into(), main);
        let mut links = String::from("<Relationships>");
        for i in 0..2000 {
            let _ = write!(
                links,
                r#"<Relationship Id="rId{i}" Type="t/pivotTable" Target="p{i}.bin"/>"#
            );
        }
        links += "</Relationships>";
        let links = links.into_bytes();
        converter
            .parts
            .add("xl/_rels/workbook.bin.rels".into(), links.clone());
        converter.parts.add("xl/_rels/p1.bin.rels".into(), links);
        converter.pivots.insert(
            "xl/p2.bin".into(),
            b"<pivotTableDefinition name=\"a\"/>".to_vec(),
        );
        assert_eq!(converter.pivots_there().tables.len(), 1);
        converter.workbook();
        let took = started.elapsed();
        assert!(took.as_secs() < 10, "{took:?}");
    }

    /// Records are those of one cache: a file could give one long list to
    /// a thousand of them.
    #[test]
    fn a_list_of_records_is_read_for_one_cache() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/xlsb/pivots-ranges.xlsb"
        );
        let bytes = std::fs::read(path).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
        let mut parts = Parts::default();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
            parts.add(name, data);
        }
        let one = "xl/pivotCache/pivotCacheDefinition1.bin";
        let (data, links) = (
            parts.get(one).unwrap().to_vec(),
            parts.get(&relationships_of(one)).unwrap().to_vec(),
        );
        let copy = "xl/pivotCache/copy.bin";
        parts.add(copy.into(), data);
        parts.add(relationships_of(copy), links);
        let mut converter = Converter::new(parts, "xl/workbook.bin".into(), bytes.len());
        let kind = format!("{BINARY}pivotCacheDefinition");
        converter.types.insert(copy.to_ascii_lowercase(), kind);
        converter.read_pivots();
        let caches = [one.to_ascii_lowercase(), copy.to_owned()];
        assert_eq!(caches.map(|name| converter.has_pivot(&name)), [true, false]);
    }
}
