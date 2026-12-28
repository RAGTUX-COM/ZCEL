//! .xls: the records of BIFF8 ([MS-XLS]) in the `Workbook` stream of a
//! compound file. What an .xlsx file has a part for is written as one;
//! settings the two binary formats share are rewritten as .xlsb's record
//! and read by its reader. Newer things than the format, such as colours
//! of the theme, are in records of their own beside the old ones, which
//! hold the nearest the format had. The records of older versions are
//! rewritten as these before they are read (`older.rs`).

mod chart_sums;
mod charts;
mod controls;
mod drawings;
mod macros;
mod pivots;
mod shape_kinds;
mod tables;
mod write;

pub(crate) use macros::has_project;
pub(crate) use write::write;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::io::{Cursor, Read};

use zcel_core::CellRange;

use controls::Control;
use drawings::{Art, Cells, Images, Kind, Made, Making, NoteBox, Words};

use super::filters::Filter;
use super::formula::{Formula, Refs, SheetRef, decode, error_name, external_name, number};
use super::model::{
    Border, CellFormula, Color, DECLARATION, Fill, Font, MAIN, Rich, RowLook, Rule, SheetXml,
    StylesXml, Validation, Value, Xf, attr, flag, icon_set_name, range_text, text_value,
    write_cell,
};
use super::older;
use super::reader::Bytes;
use super::xlsb::{
    IGNORED, Range, View, book_protection, column, data_table, dxf_xml, pane, range_of, ranges_of,
    rk, selection, sheet_end, sheet_format, sheet_properties, sheet_protection, table_style,
    table_style_element, top_left,
};
use super::{Converted, zip_parts};
use crate::Error;
use crate::package::escape;

/// A record: its kind, its bytes, and those of the records that continue
/// it.
pub(super) struct Record<'a> {
    pub kind: u16,
    pub data: &'a [u8],
    more: Vec<&'a [u8]>,
}

pub(super) const CONTINUE: u16 = 0x3C;

pub(super) struct Records<'a>(pub &'a [u8]);

impl<'a> Records<'a> {
    fn one(&mut self) -> Option<(u16, &'a [u8])> {
        let mut r = Bytes(self.0);
        let kind = r.u16()?;
        let size = usize::from(r.u16()?);
        let data = r.take(size)?;
        self.0 = r.0;
        Some((kind, data))
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (kind, data) = self.one()?;
        let mut more = Vec::new();
        while self.0.starts_with(&CONTINUE.to_le_bytes()) {
            let Some((_, data)) = self.one() else { break };
            more.push(data);
        }
        Some(Record { kind, data, more })
    }
}

pub(super) const BEGIN: u16 = 0x0809;
pub(super) const END: u16 = 0x000A;

/// The records of the substream that starts `stream`, without those of
/// the charts inside it.
pub(super) fn substream(stream: &[u8]) -> impl Iterator<Item = Record<'_>> {
    let mut depth = 0_u32;
    let mut ended = false;
    Records(stream).filter_map(move |record| {
        if ended {
            return None;
        }
        match record.kind {
            BEGIN => {
                depth += 1;
                None
            }
            END => {
                depth = depth.saturating_sub(1);
                ended = depth == 0;
                None
            }
            _ => (depth == 1).then_some(record),
        }
    })
}

/// The charts within a sheet's records: which of its objects each is, and
/// the records of it.
fn charts_in(stream: &[u8]) -> Vec<(usize, &[u8])> {
    let mut out = Vec::new();
    let mut records = Records(stream);
    let (mut depth, mut objects, mut start) = (0_u32, 0_usize, 0);
    loop {
        let at = stream.len() - records.0.len();
        let Some(record) = records.next() else { break };
        match record.kind {
            BEGIN => {
                depth += 1;
                if depth == 2 {
                    start = at;
                }
            }
            END => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
                let end = stream.len() - records.0.len();
                if depth == 1 && objects > 0 {
                    out.push((objects - 1, &stream[start..end]));
                }
            }
            0x005D if depth == 1 && record.data.len() >= 8 => objects += 1,
            _ => {}
        }
    }
    // An object is one chart.
    out.dedup_by_key(|(object, _)| *object);
    out
}

/// What the chart numbered `number` is called from a drawing.
fn chart_name(number: usize) -> String {
    format!("../charts/chart{number}.xml")
}

/// The part of `stream` that is each tab's: from where the workbook says
/// it starts to where the next tab's does. One that says it starts where
/// another does has none, so that no record is read for two: thousands of
/// tabs could name the same ones.
pub(super) fn spans<'a>(starts: &[usize], stream: &'a [u8]) -> Vec<&'a [u8]> {
    let mut starts: Vec<(usize, usize)> =
        starts.iter().enumerate().map(|(i, &at)| (at, i)).collect();
    starts.sort_unstable();
    let mut out: Vec<&[u8]> = vec![&[]; starts.len()];
    let mut end = stream.len();
    for (n, &(at, tab)) in starts.iter().enumerate().rev() {
        if n > 0 && starts[n - 1].0 == at {
            continue;
        }
        out[tab] = stream.get(at..end).unwrap_or_default();
        end = at.min(end);
    }
    out
}

/// A record of .xlsb's, being written.
#[derive(Default)]
pub(super) struct Wide(pub Vec<u8>);

impl Wide {
    pub(super) fn u8(mut self, value: u8) -> Self {
        self.0.push(value);
        self
    }

    pub(super) fn u16(mut self, value: u16) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub(super) fn u32(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub(super) fn f64(mut self, value: f64) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    fn text(mut self, text: &str) -> Self {
        self = self.u32(text.encode_utf16().count() as u32);
        for unit in text.encode_utf16() {
            self = self.u16(unit);
        }
        self
    }

    fn text_or_none(self, text: Option<&str>) -> Self {
        match text {
            Some(text) => self.text(text),
            None => self.u32(u32::MAX),
        }
    }

    fn color(self, color: Color) -> Self {
        match color {
            Color::None => self.u8(0).u8(0).u16(0).u32(0),
            Color::Auto => self.u8(0).u8(1).u16(0).u32(0),
            Color::Indexed(i) => self.u8(1 << 1).u8(i as u8).u16(0).u32(0),
            Color::Rgb([r, g, b]) => self.u8(2 << 1).u8(0).u16(0).u8(r).u8(g).u8(b).u8(255),
            Color::Theme(i, tint) => self
                .u8(3 << 1)
                .u8(i as u8)
                .u16((tint * 32767.).round() as i16 as u16)
                .u32(0),
        }
    }

    fn range(self, [r1, r2, c1, c2]: Range) -> Self {
        self.u32(r1).u32(r2).u32(c1).u32(c2)
    }

    fn bytes(&self) -> Bytes<'_> {
        Bytes(&self.0)
    }
}

/// Text that goes on in further records: characters cut off there start
/// again with the byte that says how wide they are.
struct Pieces<'a> {
    now: Bytes<'a>,
    more: std::vec::IntoIter<&'a [u8]>,
    /// A text had a phonetic guide, which is not read.
    phonetic: bool,
}

impl<'a> Pieces<'a> {
    fn new(record: Record<'a>) -> Self {
        Self {
            now: Bytes(record.data),
            more: record.more.into_iter(),
            phonetic: false,
        }
    }

    /// The record what is next is in.
    fn here(&mut self) -> Option<&mut Bytes<'a>> {
        while self.now.0.is_empty() {
            self.now = Bytes(self.more.next()?);
        }
        Some(&mut self.now)
    }

    fn skip(&mut self, mut count: usize) -> Option<()> {
        while count > 0 {
            let here = self.here()?;
            let some = count.min(here.0.len());
            here.take(some)?;
            count -= some;
        }
        Some(())
    }

    fn chars(&mut self, count: usize, mut wide: bool) -> Option<String> {
        let mut units: Vec<u16> = Vec::new();
        while units.len() < count {
            if self.now.0.is_empty() {
                wide = self.here()?.u8()? & 1 != 0;
            }
            let left = count - units.len();
            if wide {
                let some = left.min(self.now.0.len() / 2);
                if some == 0 {
                    return None;
                }
                for _ in 0..some {
                    units.push(self.now.u16()?);
                }
            } else {
                let some = left.min(self.now.0.len());
                units.extend(self.now.take(some)?.iter().map(|&b| u16::from(b)));
            }
        }
        Some(String::from_utf16_lossy(&units))
    }

    /// Passes over what follows a string, `size` bytes that hold its
    /// phonetic guide and how it looks, noting whether there is a guide.
    fn phonetic(&mut self, size: usize) -> Option<()> {
        // The guide's length in characters is after what says how it looks
        // and its number of runs.
        const LENGTH: usize = 10;
        if size < LENGTH + 2 {
            return self.skip(size);
        }
        self.skip(LENGTH)?;
        for _ in 0..2 {
            self.phonetic |= self.here()?.u8()? != 0;
        }
        self.skip(size - LENGTH - 2)
    }

    /// A string with its fonts, as the shared strings are.
    fn rich(&mut self) -> Option<Rich> {
        let here = self.here()?;
        let count = usize::from(here.u16()?);
        let flags = here.u8()?;
        let runs = if flags & 8 != 0 { here.u16()? } else { 0 };
        let extra = if flags & 4 != 0 { here.u32()? } else { 0 };
        let text = self.chars(count, flags & 1 != 0)?;
        let mut out = Rich {
            text,
            runs: Vec::new(),
        };
        for _ in 0..runs {
            let here = self.here()?;
            out.runs
                .push((usize::from(here.u16()?), Some(here.u16()?.into())));
        }
        self.phonetic(extra as usize)?;
        out.runs = font_runs(
            out.runs
                .into_iter()
                .map(|(at, font)| (at, font.unwrap_or(0))),
        );
        Some(out)
    }
}

/// Places and fonts, by the fonts' places in the list: the format counts
/// them without a number 4.
fn font_runs(runs: impl Iterator<Item = (usize, usize)>) -> Vec<(usize, Option<usize>)> {
    runs.map(|(at, font)| (at, Some(font_index(font))))
        .collect()
}

/// Where a font is in the list, at the end if it was not in it.
fn font_place(fonts: &mut Vec<Font>, font: Font) -> Option<u16> {
    if let Some(place) = fonts.iter().position(|f| *f == font) {
        return u16::try_from(place).ok();
    }
    let place = u16::try_from(fonts.len()).ok()?;
    fonts.push(font);
    Some(place)
}

/// The most formats a file can have: a cell's record says its format in
/// twelve bits.
const MAX_FORMATS: usize = 1 << 12;
/// The most charts of a workbook that are read.
const MOST_CHARTS: usize = 10_000;
/// The most fonts, which formats number in sixteen bits.
const MAX_FONTS: usize = 1 << 16;
/// The most bytes in a number format's code, a little more than Excel's
/// 255 characters. Each rule that has the format has the code again.
const MAX_CODE: usize = 1 << 10;

fn font_index(font: usize) -> usize {
    if font > 4 { font - 1 } else { font }
}

/// Text after its length in two bytes.
fn text(r: &mut Bytes) -> Option<String> {
    let count = usize::from(r.u16()?);
    r.chars(count)
}

/// Text after its length in one.
fn short_text(r: &mut Bytes) -> Option<String> {
    let count = usize::from(r.u8()?);
    r.chars(count)
}

/// First and last row, first and last column, two bytes each.
fn read_range(r: &mut Bytes) -> Option<Range> {
    let [r1, r2, c1, c2] = [r.u16()?, r.u16()?, r.u16()?, r.u16()?].map(u32::from);
    Some([r1, r2, c1, c2])
}

/// The same with one byte for each column.
fn read_narrow_range(r: &mut Bytes) -> Option<Range> {
    let (r1, r2) = (r.u16()?, r.u16()?);
    let (c1, c2) = (r.u8()?, r.u8()?);
    Some([r1.into(), r2.into(), c1.into(), c2.into()])
}

fn read_ranges(r: &mut Bytes) -> Option<Vec<Range>> {
    let count = r.u16()?;
    (0..count).map(|_| read_range(r)).collect()
}

/// A colour of 16 bytes: its kind, value and tint.
fn newer_color(r: &mut Bytes) -> Option<Color> {
    let (kind, value) = (r.u32()?, r.u32()?);
    Some(color_of(kind, value, r.f64()?))
}

fn color_of(kind: u32, value: u32, tint: f64) -> Color {
    let [red, green, blue, _] = value.to_le_bytes();
    match kind {
        0 => Color::Auto,
        1 => Color::Indexed(value),
        2 => Color::Rgb([red, green, blue]),
        3 => Color::Theme(value, tint),
        _ => Color::None,
    }
}

/// The colour of a newer property: its kind, tint and value.
fn full_color(r: &mut Bytes) -> Option<Color> {
    let kind = r.u16()?;
    let tint = r.i16()?;
    let value = r.u32()?;
    r.take(8);
    Some(color_of(kind.into(), value, f64::from(tint) / 32767.))
}

/// The properties a format has beyond the old record's, by their numbers.
#[derive(Default)]
struct Extra {
    front: Option<Color>,
    back: Option<Color>,
    gradient: Option<Fill>,
    /// Left, right, top, bottom and diagonal.
    sides: [Option<Color>; 5],
    text: Option<Color>,
    scheme: Option<u8>,
    indent: Option<u16>,
}

impl Extra {
    /// Reads the properties after their count.
    fn read(r: &mut Bytes) -> Option<Self> {
        let mut out = Self::default();
        for _ in 0..r.u16()? {
            let kind = r.u16()?;
            let size = usize::from(r.u16()?).checked_sub(4)?;
            let mut p = Bytes(r.take(size)?);
            let p = &mut p;
            match kind {
                4 => out.front = full_color(p),
                5 => out.back = full_color(p),
                6 => out.gradient = gradient(p),
                7 => out.sides[2] = full_color(p),
                8 => out.sides[3] = full_color(p),
                9 => out.sides[0] = full_color(p),
                10 => out.sides[1] = full_color(p),
                11 => out.sides[4] = full_color(p),
                13 => out.text = full_color(p),
                14 => out.scheme = p.u8(),
                15 => out.indent = p.u16(),
                _ => {}
            }
        }
        Some(out)
    }
}

fn gradient(r: &mut Bytes) -> Option<Fill> {
    let path = r.u32()? != 0;
    let degree = r.f64()?;
    let sides = [r.f64()?, r.f64()?, r.f64()?, r.f64()?];
    let mut stops = Vec::new();
    for _ in 0..r.u32()? {
        let kind = r.u16()?;
        let value = r.u32()?;
        let position = r.f64()?;
        let tint = r.f64()?;
        stops.push((color_of(kind.into(), value, tint), position));
    }
    Some(Fill::Gradient {
        path,
        degree,
        sides,
        stops,
    })
}

/// The .xls workbook `bytes`; `None` when they are not one. One older than
/// BIFF8 has its records rewritten as BIFF8's first.
pub(super) fn convert(bytes: &[u8]) -> Result<Option<Converted>, Error> {
    // Excel 4.0 and older wrote the records alone, without a file round
    // them.
    if let Some(version @ ..5) = older::version(bytes) {
        return read(bytes, version, bytes.len(), Beside::default()).map(Some);
    }
    if !bytes.starts_with(&crate::encryption::COMPOUND_FILE) {
        return Ok(None);
    }
    let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return Ok(None);
    };
    // Excel 5.0 and 95 called theirs `Book`. A file for them and for
    // Excel 97 has both.
    let found = ["/Workbook", "/Book"].into_iter().find_map(|name| {
        let stream = stream_of(&mut file, name)?;
        let version = older::version(&stream)?;
        Some((stream, version))
    });
    let Some((stream, version)) = found else {
        return Ok(None);
    };
    let [summary, more] = [
        "/\u{5}SummaryInformation",
        "/\u{5}DocumentSummaryInformation",
    ]
    .map(|name| stream_of(&mut file, name).unwrap_or_default());
    // Those of Excel 5 and 95 have modules of another kind.
    let project = (version == 8)
        .then(|| macros::project(&mut file, bytes.len()))
        .flatten();
    let has_project = project.is_some();
    let signature = super::summary::signature(&more);
    let signed = signature.and_then(macros::signature);
    let mut beside = Vec::new();
    if has_project && signature.is_some() && signed.is_none() {
        beside.push(SIGNATURE);
    }
    let caches = if version == 8 {
        cache_streams(&mut file, bytes.len())
    } else {
        HashMap::new()
    };
    let mut converted = read(
        &stream,
        version,
        bytes.len(),
        Beside {
            about: super::summary::parts(&summary, &more),
            signature: signed.filter(|_| has_project),
            project,
            caches,
        },
    )?;
    if super::summary::has_own(&more) {
        beside.push("custom document properties");
    }
    if let Ok(entries) = file.read_storage("/") {
        let entries = entries.filter(|entry| !has_project || entry.name() != &macros::STORAGE[1..]);
        beside.extend(entries.filter_map(|entry| beside_the_book(entry.name())));
    }
    for what in beside {
        if converted.lost.contains(&what) {
            continue;
        }
        // Macros are what matters most of a file that has them.
        let place = if what == "macros" {
            0
        } else {
            converted.lost.len()
        };
        converted.lost.insert(place, what);
    }
    Ok(Some(converted))
}

/// What the streams and storages of a file called `name` hold beside the
/// workbook, if it is a part of it that is not read. That it is signed is
/// said of a file of any kind (`package::signatures`).
fn beside_the_book(name: &str) -> Option<&'static str> {
    Some(match name {
        "_VBA_PROJECT_CUR" | "_VBA_PROJECT" => "macros",
        "Ctls" => "ActiveX controls",
        "MsoDataStore" => "custom XML data",
        "XML" => "XML maps",
        "Revision Log" => CHANGES,
        "XCB" => "toolbars",
        // One storage for each object, named by a number.
        _ if name.starts_with("MBD") || name.starts_with("LNK") => "embedded objects",
        _ => return None,
    })
}

/// What a package has that is not in the workbook's stream.
#[derive(Default)]
struct Beside {
    /// The properties of the document.
    about: [Option<String>; 2],
    /// The macros, and their signature.
    project: Option<Vec<u8>>,
    signature: Option<Vec<u8>>,
    /// The streams of the PivotTables' caches, by their numbers.
    caches: HashMap<u16, Vec<u8>>,
}

/// The workbook in the stream `stream` of a file of `size` bytes.
fn read(stream: &[u8], version: u8, size: usize, mut beside: Beside) -> Result<Converted, Error> {
    let rewritten;
    let (stream, lost) = if version == 8 {
        (stream, Vec::new())
    } else {
        rewritten = older::rewrite(stream, version)?;
        (&rewritten.stream[..], rewritten.lost)
    };
    let mut converter = Converter {
        refs: Refs {
            room: Refs::room_for(size),
            ..Refs::default()
        },
        lost,
        room_of_charts: charts::MOST_BYTES,
        ..Converter::default()
    };
    converter.pivots.streams = std::mem::take(&mut beside.caches);
    converter.workbook(stream);
    if converter.tabs.iter().all(|t| t.kept.is_none()) {
        return Err(Error::NoWorksheet);
    }
    converter.finish(stream, beside)
}

/// What follows a formula's tokens: arrays of any size, in as many records
/// as they need, each whole values.
fn joined<'a>(first: &'a [u8], more: &[&[u8]]) -> std::borrow::Cow<'a, [u8]> {
    if more.is_empty() {
        first.into()
    } else {
        [first, &more.concat()].concat().into()
    }
}

fn stream_of(file: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    file.open_stream(name).ok()?.read_to_end(&mut out).ok()?;
    Some(out)
}

/// The streams of the PivotTables' caches of a file of `size` bytes, each
/// named by its number: together they are no longer than it.
fn cache_streams(
    file: &mut cfb::CompoundFile<Cursor<&[u8]>>,
    size: usize,
) -> HashMap<u16, Vec<u8>> {
    let mut names = Vec::new();
    if let Ok(entries) = file.read_storage(pivots::STORAGE) {
        names.extend(entries.map(|entry| (entry.name().to_owned(), entry.len())));
    }
    let mut left = size as u64;
    let mut out = HashMap::new();
    for (name, length) in names {
        let Ok(number) = u16::from_str_radix(&name, 16) else {
            continue;
        };
        let Some(rest) = left.checked_sub(length) else {
            continue;
        };
        left = rest;
        if let Some(stream) = stream_of(file, &format!("{}/{name}", pivots::STORAGE)) {
            out.insert(number, stream);
        }
    }
    out
}

/// A sheet as the workbook lists it.
struct Tab {
    name: String,
    state: u8,
    /// Where its records are.
    at: usize,
    /// Its place among the sheets that are read; `None` for a module.
    kept: Option<usize>,
    /// It is a chart alone.
    is_chart: bool,
}

/// A format of the list styles' and cells' formats share.
struct Format {
    xf: Xf,
    /// It is a named style's.
    of_style: bool,
    /// A newer record says more of its font.
    newer_font: bool,
    fill: Fill,
    border: Border,
    /// The style a cell's format goes with, by its place in the list.
    parent: usize,
}

/// A name for a style, and whether it is one of Excel's own.
struct Style {
    format: usize,
    name: String,
    builtin: Option<(u8, u8)>,
    hidden: bool,
    custom: bool,
}

struct DefinedName {
    text: String,
    builtin: bool,
    /// The sheet it is of, by its place among the tabs.
    sheet: Option<usize>,
    hidden: bool,
    /// A function newer than the format, a parameter or a macro.
    special: bool,
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

/// Another workbook, or this one or the add-ins, as references name them.
#[derive(Default)]
struct Book {
    /// Its file, for another workbook.
    target: Option<String>,
    /// Nothing says where that is.
    missing: bool,
    /// Its functions are the add-ins'.
    add_in: bool,
    sheets: Vec<String>,
    /// Its names, each with the tokens of what it stands for.
    names: Vec<(String, Vec<u8>)>,
    /// The rows of values kept of each of its sheets, as XML.
    values: BTreeMap<u16, String>,
    /// The sheets whose values could not be read again.
    failed: HashSet<u16>,
}

#[derive(Default)]
struct Converter {
    refs: Refs,
    tabs: Vec<Tab>,
    /// The number each has for as long as it is in the workbook.
    numbers: Vec<u16>,
    /// How many of them are read.
    kept: usize,
    fonts: Vec<Font>,
    /// What the first font was before a format said more of it.
    old_font: Option<Font>,
    /// How formulas name the sheet being read, with its `!`.
    here: String,
    formats: Vec<Format>,
    /// The formats a newer record has said more of; each has one.
    extended: HashSet<usize>,
    /// Each format's place among the cells' formats written.
    places: Vec<u32>,
    styles: Vec<Style>,
    strings: Vec<Rich>,
    names: Vec<DefinedName>,
    /// What is said of the names, by them in lower case.
    comments: HashMap<String, String>,
    /// That the file is better opened to be read, and the password to
    /// write it, as attributes.
    sharing: String,
    /// The names of the cells each tab's filter is over, by the tab.
    filters: HashMap<usize, usize>,
    books: Vec<Book>,
    out: StylesXml,
    codes: HashMap<u16, String>,
    /// The first number each of the codes has.
    code_ids: HashMap<String, u16>,
    properties: String,
    protection: u16,
    password: u16,
    view: Option<[u16; 9]>,
    calculation: BTreeMap<u16, Vec<u8>>,
    /// The package the theme is in.
    theme: Option<Vec<u8>>,
    images: Images,
    /// The parts of the charts.
    charts: Vec<String>,
    /// The bytes left for more of them.
    room_of_charts: usize,
    tables: tables::Tables,
    pivots: pivots::Caches,
    /// The PivotTables that charts are of, by their sheets and names, each
    /// with how many series the chart has.
    pivot_charts: Vec<(String, usize)>,
    /// The places among the looks of those table styles and sorts name.
    looks: Vec<Option<u32>>,
    /// The table style whose parts come next still lacks its end.
    in_table_style: bool,
    lost: Vec<&'static str>,
}

/// The relationships' and content types' names.
const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const XML: &str = "application/vnd.openxmlformats-officedocument.";

/// The relationship of a page to its printer's settings.
const PRINTER: &str = "printer";

/// The kind of the object that is a note's box.
const NOTE: u16 = 0x19;

const OLD_MACROS: &str = "macros of Excel 4, whose sheets are plain ones now,";
const CHANGES: &str = "the history of changes";
/// The kind of link to a workbook of which nothing says where it is.
const PATH_MISSING: &str =
    "http://schemas.microsoft.com/office/2006/relationships/xlExternalLinkPath/xlPathMissing";
/// The one of the macros that zcel writes is the first kind Office had, which
/// all of them read; the others are said again beside it in a package.
const SIGNATURE: &str = "the signature of the macros";
const PUBLISHED: &str = "what is published as web pages";

impl Converter {
    fn lose(&mut self, what: &'static str) {
        if !self.lost.contains(&what) {
            self.lost.push(what);
        }
    }

    /// Adds an attribute of the workbook's, which the file may say again.
    fn property(&mut self, name: &str, value: &str) {
        if !self.properties.contains(&format!(" {name}=")) {
            let _ = write!(self.properties, r#" {name}="{value}""#);
        }
    }

    /// The text of a formula; counts one that cannot be said as lost.
    fn formula(&mut self, tokens: &[u8], extra: &[u8], at: (u32, u32)) -> Option<String> {
        match decode(&self.refs, tokens, extra, at) {
            Some(Formula::Text(text)) => Some(text),
            _ => {
                self.lose("some formulas");
                None
            }
        }
    }

    // The workbook.

    fn workbook(&mut self, stream: &[u8]) {
        let mut externs = Vec::new();
        for record in substream(stream) {
            let _ = self.global(record, &mut externs);
        }
        self.images.read();
        self.resolve(&externs);
    }

    fn global(&mut self, record: Record, externs: &mut Vec<(u16, i16, i16)>) -> Option<()> {
        let mut r = Bytes(record.data);
        let r = &mut r;
        match record.kind {
            0x0022 if r.u16()? != 0 => self.property("date1904", "1"),
            0x01BA => {
                let name = text(r)?;
                if !name.is_empty() {
                    self.property("codeName", &text_value(&name));
                }
            }
            0x0012 => self.protection |= u16::from(r.u16()? != 0),
            0x0019 => self.protection |= u16::from(r.u16()? != 0) << 1,
            0x0013 => self.password = r.u16()?,
            0x003D => {
                let mut out = [0; 9];
                for value in &mut out {
                    *value = r.u16()?;
                }
                self.view.get_or_insert(out);
            }
            0x005B => {
                let advised = r.u16()? != 0;
                let password = r.u16()?;
                let user = text(r).unwrap_or_default();
                let mut out = flag("readOnlyRecommended", advised);
                if password != 0 {
                    out += &attr("userName", text_value(&user));
                    out += &attr("reservationPassword", format!("{password:04X}"));
                }
                self.sharing = out;
            }
            0x0040 if r.u16()? != 0 => self.property("backupFile", "1"),
            0x008D => match r.u16()? {
                1 => self.property("showObjects", "placeholders"),
                2 => self.property("showObjects", "none"),
                _ => {}
            },
            0x01B7 if r.u16()? != 0 => self.property("refreshAllConnections", "1"),
            0x00DA => {
                let flags = r.u16()?;
                if flags & 1 != 0 {
                    self.property("saveExternalLinkValues", "0");
                }
                match flags >> 5 & 3 {
                    1 => self.property("updateLinks", "never"),
                    2 => self.property("updateLinks", "always"),
                    _ => {}
                }
            }
            0x000E => {
                self.calculation.insert(record.kind, record.data.to_vec());
            }
            0x0031 if self.fonts.len() < MAX_FONTS => {
                self.fonts.push(read_font(r).unwrap_or_default());
            }
            0x041E => {
                let id = r.u16()?;
                let code = text(r).filter(|c| c.len() <= MAX_CODE)?;
                let first = self.code_ids.entry(code.clone()).or_insert(id);
                *first = id.min(*first);
                self.codes.insert(id, code);
            }
            0x00E0 if self.formats.len() < MAX_FORMATS => {
                let format = read_format(r)?;
                self.formats.push(format);
            }
            0x087D => {
                r.take(14)?;
                let index = usize::from(r.u16()?);
                r.u16()?;
                let extra = Extra::read(r)?;
                if self.extended.insert(index) {
                    self.extend(index, extra)?;
                }
            }
            0x0293 => {
                let bits = r.u16()?;
                let builtin = bits & 0x8000 != 0;
                let builtin = if builtin {
                    Some((r.u8()?, r.u8()?))
                } else {
                    None
                };
                let name = match builtin {
                    Some((id, level)) => builtin_style(id, level),
                    None => text(r)?,
                };
                self.styles.push(Style {
                    format: usize::from(bits & 0xFFF),
                    name,
                    builtin,
                    hidden: false,
                    custom: false,
                });
            }
            // What is newer about the style before.
            0x0892 => {
                r.take(12)?;
                let flags = r.u8()?;
                r.u8()?;
                let (id, level) = (r.u8()?, r.u8()?);
                let count = usize::from(r.u16()?);
                let name = r.utf16(count)?;
                let style = self.styles.last_mut()?;
                style.name = name;
                if flags & 1 != 0 {
                    style.builtin = Some((id, level));
                }
                style.hidden = flags & 2 != 0;
                style.custom = flags & 4 != 0;
            }
            // What the sheets' drawings share: their images.
            0x00EB => self.images.add_art(&joined(record.data, &record.more)),
            0x0092 => {
                // The first eight colours are never changed.
                let first = [
                    "000000", "FFFFFF", "FF0000", "00FF00", "0000FF", "FFFF00", "FF00FF", "00FFFF",
                ];
                let mut palette: Vec<String> = first.map(str::to_owned).into();
                for _ in 0..r.u16()? {
                    let c = r.take(4)?;
                    palette.push(format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2]));
                }
                self.out.palette = palette;
            }
            0x013D => {
                self.numbers =
                    r.0.as_chunks()
                        .0
                        .iter()
                        .map(|n| u16::from_le_bytes(*n))
                        .collect()
            }
            0x0085 => {
                let at = r.u32()? as usize;
                let state = r.u8()? & 3;
                let kind = r.u8()?;
                let name = short_text(r)?;
                // Dialogs and old macros are in cells too.
                let kept = matches!(kind, 0..=2).then_some(self.kept);
                self.kept += usize::from(kept.is_some());
                match kind {
                    1 => self.lose(OLD_MACROS),
                    6 => self.lose("macros"),
                    _ => {}
                }
                self.tabs.push(Tab {
                    name,
                    state,
                    at,
                    kept,
                    is_chart: kind == 2,
                });
            }
            0x01AE => {
                let count = r.u16()?;
                let len = r.u16()?;
                let book = match len {
                    0x0401 => Book::default(),
                    0x3A01 => Book {
                        add_in: true,
                        ..Book::default()
                    },
                    _ => {
                        let target = r.chars(len.into())?;
                        // A program and what it is asked for, or an object.
                        if !target.starts_with('\u{1}') && target.contains('\u{3}') {
                            self.lose("links to other programs");
                        }
                        let sheets = (0..count).map_while(|_| text(r)).collect();
                        // One that says no path, as nobody saved it yet, is
                        // only a name.
                        let missing = !target.contains(['\u{1}', '\u{3}']);
                        Book {
                            target: Some(external_path(&target)),
                            missing,
                            sheets,
                            ..Book::default()
                        }
                    }
                };
                self.books.push(book);
            }
            0x0023 => {
                r.take(6)?;
                let name = short_text(r)?;
                let size = usize::from(r.u16().unwrap_or(0));
                let meaning = r.take(size).unwrap_or_default().to_vec();
                self.books.last_mut()?.names.push((name, meaning));
            }
            0x0059 => {
                let count = r.i16()?;
                let sheet = r.u16()?;
                let book = self.books.last_mut()?;
                book.values.entry(sheet).or_default();
                // Less than nothing: they could not be read again.
                if count < 0 {
                    book.failed.insert(sheet);
                }
            }
            0x005A => {
                let row = external_row(r)?;
                let book = self.books.last_mut()?;
                // Rows go to the sheet named last.
                book.values.values_mut().last()?.push_str(&row);
            }
            0x0017 => {
                for _ in 0..r.u16()? {
                    externs.push((r.u16()?, r.i16()?, r.i16()?));
                }
            }
            0x0018 => {
                let mut name = read_name(r)?;
                name.extra.extend(record.more.concat());
                self.names.push(name);
            }
            0x0894 => {
                r.take(12)?;
                let counts = [r.u16()?, r.u16()?];
                let name = r.chars(counts[0].into())?;
                let comment = r.chars(counts[1].into())?;
                self.comments.entry(name.to_lowercase()).or_insert(comment);
            }
            0x00FC => {
                r.u32()?;
                let count = r.u32()?;
                let mut pieces = Pieces::new(record);
                pieces.skip(8)?;
                for _ in 0..count {
                    let Some(text) = pieces.rich() else { break };
                    self.strings.push(text);
                }
                if pieces.phonetic {
                    self.lose("phonetic guides");
                }
            }
            0x0896 => {
                r.take(12)?;
                // Without a package after the version it is Office's own.
                r.u32()?;
                let mut package = r.0.to_vec();
                package.extend(record.more.concat());
                self.theme = Some(package);
            }
            0x0863 => {
                r.take(16)?;
                // Personal information is left out of each save.
                if r.u32()? & 4 != 0 {
                    self.property("filterPrivacy", "1");
                }
            }
            0x088E => {
                r.take(16)?;
                let counts = [r.u16()?, r.u16()?];
                let mut start = String::from("<tableStyles");
                for (count, name) in counts
                    .into_iter()
                    .zip(["defaultTableStyle", "defaultPivotStyle"])
                {
                    let style = text_value(&r.utf16(count.into())?);
                    let _ = write!(start, r#" {name}="{style}""#);
                }
                self.out.table_styles = start + ">";
                self.in_table_style = false;
            }
            0x088D => {
                r.take(12)?;
                let look = dxf_xml(*r).map(|look| {
                    self.out.conditional.push(look);
                    self.out.conditional.len() as u32 - 1
                });
                self.looks.push(look);
            }
            0x088F if !self.out.table_styles.is_empty() => {
                r.take(12)?;
                let flags = r.u16()?;
                let count = r.u32()?;
                let size = r.u16()?;
                let name = r.utf16(size.into())?;
                if std::mem::replace(&mut self.in_table_style, true) {
                    self.out.table_styles += "</tableStyle>";
                }
                self.out.table_styles += &table_style(&name, flags >> 1, count);
            }
            0x0890 if self.in_table_style => {
                r.take(12)?;
                let (element, size) = (r.u32()?, r.u32()?);
                let look = self.looks.get(r.u32()? as usize).copied().flatten()?;
                self.out.table_styles += &table_style_element(element, size, look)?;
            }
            0x00CD
            | 0x00D0..=0x00D2
            | 0x00D5
            | 0x00DC
            | 0x00E3
            | 0x0051
            | 0x0052
            | 0x01B5
            | 0x0864 => self.pivots.add(&record)?,
            0x01A9 => self.lose("custom views"),
            0x0801 => self.lose(PUBLISHED),
            _ => {}
        }
        Some(())
    }

    /// Gives a format what is newer than the format's record.
    fn extend(&mut self, index: usize, extra: Extra) -> Option<()> {
        let format = self.formats.get_mut(index)?;
        if let Fill::Pattern {
            pattern,
            front,
            back,
        } = &mut format.fill
            && *pattern != 0
        {
            *front = extra.front.unwrap_or(*front);
            *back = extra.back.unwrap_or(*back);
        }
        if let Some(gradient) = extra.gradient {
            format.fill = gradient;
        }
        for (side, color) in format.border.sides.iter_mut().zip(extra.sides) {
            if let Some(color) = color.filter(|_| side.0 != 0) {
                side.1 = color;
            }
        }
        if let Some(indent) = extra.indent {
            format.xf.indent = indent.min(250) as u8;
        }
        if extra.text.is_some() || extra.scheme.is_some() {
            let place = usize::from(format.xf.font);
            let mut font = self.fonts.get(place)?.clone();
            font.color = extra.text.unwrap_or(font.color);
            font.scheme = extra.scheme.unwrap_or(font.scheme);
            format.newer_font = true;
            // The first font is the workbook's own, and what is said of it
            // holds for the texts that use it too. The others are only
            // this format's.
            if place == 0 && self.old_font.is_none() {
                self.old_font = Some(std::mem::replace(&mut self.fonts[0], font));
            } else {
                format.xf.font = font_place(&mut self.fonts, font)?;
            }
        }
        Some(())
    }

    /// Finds what the formulas' numbers of sheets and names stand for.
    fn resolve(&mut self, externs: &[(u16, i16, i16)]) {
        let own: Vec<String> = self.tabs.iter().map(|t| t.name.clone()).collect();
        let mut numbers = Vec::new();
        let mut count = 0;
        for (i, book) in self.books.iter().enumerate() {
            let number = count + 1;
            count += usize::from(book.target.is_some());
            numbers.push(book.target.is_some().then_some(number));
            // The names of add-ins are found by a number no book has.
            let key = if book.target.is_some() {
                number
            } else {
                ADD_INS + i
            };
            for (n, (name, _)) in book.names.iter().enumerate() {
                self.refs.others.insert((key, n as u32 + 1), name.clone());
            }
        }
        self.refs.sheets = externs
            .iter()
            .map(|&(book, first, last)| {
                let index = usize::from(book);
                match self.books.get(index) {
                    Some(b) if b.add_in => SheetRef {
                        book: Some(ADD_INS + index),
                        prefix: Some(String::new()),
                    },
                    Some(b) if b.target.is_some() => {
                        SheetRef::new(numbers[index], &b.sheets, first.into(), last.into())
                    }
                    _ => SheetRef::new(None, &own, first.into(), last.into()),
                }
            })
            .collect();
        for (i, name) in self.names.iter().enumerate() {
            if let Some(tab) = name.sheet
                && name.builtin
                && name.text == "_FilterDatabase"
            {
                self.filters.entry(tab).or_insert(i);
            }
        }
        self.refs.names = self
            .names
            .iter()
            .map(|n| {
                let scope = n.sheet.and_then(|sheet| {
                    let sheet = i32::try_from(sheet).ok()?;
                    SheetRef::new(None, &own, sheet, sheet).prefix
                });
                (n.text.clone(), scope.unwrap_or_default())
            })
            .collect();
    }

    /// The records of each tab that is read.
    fn streams<'a>(&self, stream: &'a [u8]) -> Vec<&'a [u8]> {
        let starts: Vec<usize> = self.tabs.iter().map(|tab| tab.at).collect();
        spans(&starts, stream)
    }

    // Styles.

    /// Lists the formats as an .xlsx file does: the styles' by themselves,
    /// and first of the cells' the one a cell has without any.
    fn list_formats(&mut self) {
        let mut formats = std::mem::take(&mut self.formats);
        if let Some(old) = self.old_font.take() {
            for format in formats
                .iter_mut()
                .filter(|f| !f.newer_font && f.xf.font == 0)
            {
                format.xf.font = font_place(&mut self.fonts, old.clone()).unwrap_or(0);
            }
        }
        for id in [0, 17] {
            self.out.fills.push(
                Fill::Pattern {
                    pattern: id,
                    front: Color::None,
                    back: Color::None,
                }
                .xml(),
            );
        }
        self.places = vec![0; formats.len()];
        let mut of_styles = vec![0_u16; formats.len()];
        let usual = formats.iter().position(|f| !f.of_style);
        let mut used = vec![false; formats.len()];
        let parents = formats.iter().filter(|f| !f.of_style).map(|f| f.parent);
        for parent in parents.chain([0]) {
            if let Some(used) = used.get_mut(parent) {
                *used = true;
            }
        }
        let named: Vec<&Style> = self
            .styles
            .iter()
            .filter(|s| {
                s.custom || s.builtin.is_none() || used.get(s.format).copied().unwrap_or(false)
            })
            .collect();
        let of_names: HashSet<usize> = named.iter().map(|s| s.format).collect();
        let kept = |i: usize| used[i] || of_names.contains(&i);

        let mut order: Vec<usize> = (0..formats.len())
            .filter(|&i| formats[i].of_style && kept(i))
            .collect();
        order.extend(usual);
        order.extend((0..formats.len()).filter(|&i| !formats[i].of_style && Some(i) != usual));
        for i in order {
            let format = &formats[i];
            let place = |list: &mut Vec<String>, xml: String| {
                let same = list.iter().position(|x| *x == xml);
                same.unwrap_or_else(|| {
                    list.push(xml);
                    list.len() - 1
                }) as u16
            };
            let mut xf = format.xf.clone();
            xf.fill = place(&mut self.out.fills, format.fill.xml());
            xf.border = place(&mut self.out.borders, format.border.xml());
            if format.of_style {
                of_styles[i] = self.out.style_formats.len() as u16;
                self.out.style_formats.push(xf.xml());
            } else {
                xf.style = Some(of_styles.get(format.parent).copied().unwrap_or(0));
                self.places[i] = self.out.formats.len() as u32;
                self.out.formats.push(xf.xml());
            }
        }
        for style in named {
            let mut out = format!(r#"<cellStyle name="{}""#, text_value(&style.name));
            out += &attr("xfId", of_styles.get(style.format).copied().unwrap_or(0));
            if let Some((id, level)) = style.builtin {
                out += &attr("builtinId", id);
                if matches!(id, 1 | 2) {
                    out += &attr("iLevel", level);
                }
            }
            out += &flag("hidden", style.hidden);
            out += &flag("customBuiltin", style.custom && style.builtin.is_some());
            self.out.styles.push(out + "/>");
        }
        let mut codes: Vec<_> = self.codes.iter().collect();
        codes.sort();
        for (id, code) in codes {
            self.out.numbers.push(format!(
                r#"<numFmt numFmtId="{id}" formatCode="{}"/>"#,
                text_value(code)
            ));
        }
    }

    fn style_of(&self, format: u16) -> u32 {
        self.places
            .get(usize::from(format & 0xFFF))
            .copied()
            .unwrap_or(0)
    }

    /// The look of a conditional format as a `<dxf>`, in the list of them.
    fn look(&mut self, r: &mut Bytes, extra: Option<&mut Bytes>) -> Option<u32> {
        let look = self.read_look(r, extra)?;
        self.out.conditional.push(look);
        Some(self.out.conditional.len() as u32 - 1)
    }

    /// The look in a newer record, whose size comes first.
    fn newer_look(&mut self, r: &mut Bytes) -> Option<Option<u32>> {
        let size = r.u32()? as usize;
        if size == 0 {
            r.u16()?;
            return Some(None);
        }
        let mut look = Bytes(r.take(size)?);
        // What is newer about it comes after it, in the same bytes.
        let xml = self.read_look_and_more(&mut look)?;
        self.out.conditional.push(xml);
        Some(Some(self.out.conditional.len() as u32 - 1))
    }

    fn read_look_and_more(&mut self, r: &mut Bytes) -> Option<String> {
        let start = *r;
        self.skip_look(r)?;
        if r.u16().is_some() && r.u16().is_some() && r.u16().is_some() {
            let mut start = start;
            return self.read_look(&mut start, Some(r));
        }
        let mut start = start;
        self.read_look(&mut start, None)
    }

    fn skip_look(&self, r: &mut Bytes) -> Option<()> {
        let flags = r.u32()?;
        let more = r.u16()?;
        if flags >> 25 & 1 != 0 {
            if more & 1 != 0 {
                let size = usize::from(r.u16()?).checked_sub(2)?;
                r.take(size)?;
            } else {
                r.take(2)?;
            }
        }
        for (bit, size) in [(26, 118), (27, 8), (28, 8), (29, 4), (30, 2)] {
            if flags >> bit & 1 != 0 {
                r.take(size)?;
            }
        }
        Some(())
    }

    /// Reads a look by writing it as .xlsb does, a list of properties.
    fn read_look(&self, r: &mut Bytes, extra: Option<&mut Bytes>) -> Option<String> {
        let extra = extra.and_then(Extra::read).unwrap_or_default();
        let flags = r.u32()?;
        let more = r.u16()?;
        // Most bits say what is not set.
        let set = |bit: u32| flags >> bit & 1 == 0;
        let has = |bit: u32| flags >> bit & 1 != 0;
        let mut list: Vec<(u16, Vec<u8>)> = Vec::new();
        let new = Wide::default;
        if has(25) {
            let (id, code) = if more & 1 != 0 {
                r.u16()?;
                let code = text(r)?;
                let id = self.code_ids.get(&code).copied();
                (id.unwrap_or(164), code)
            } else {
                r.u8()?;
                let id = u16::from(r.u8()?);
                let code = self.codes.get(&id).cloned();
                let builtin = || builtin_code(id).to_owned();
                (id, code.unwrap_or_else(builtin))
            };
            let mut text = new().u16(code.encode_utf16().count() as u16);
            for unit in code.encode_utf16() {
                text = text.u16(unit);
            }
            list.push((38, text.0));
            list.push((41, new().u16(id).0));
        }
        let mut text_color = None;
        if has(26) {
            let mut f = Bytes(r.take(118)?);
            let count = usize::from(f.u8()?);
            let mut name = Bytes(f.take(63)?);
            if count > 0 {
                let name = name.chars(count)?;
                let mut text = new().u16(count as u16);
                for unit in name.encode_utf16() {
                    text = text.u16(unit);
                }
                list.push((24, text.0));
            }
            let size = f.u32()?;
            let style = f.u32()?;
            let weight = f.u16()?;
            let vertical = f.u16()?;
            let underline = f.u8()?;
            f.take(3)?;
            let color = f.u32()?;
            f.u32()?;
            let not_set = f.u32()?;
            let (no_vertical, no_underline, no_weight) = (f.u32()?, f.u32()?, f.u32()?);
            if size != u32::MAX {
                list.push((36, new().u32(size).0));
            }
            if no_weight == 0 && weight != 0xFFFF {
                list.push((25, new().u16(weight).0));
            }
            for (bit, kind) in [(1, 28), (7, 29)] {
                if not_set >> bit & 1 == 0 {
                    list.push((kind, vec![u8::from(style >> bit & 1 != 0)]));
                }
            }
            if no_vertical == 0 && vertical != 0xFFFF {
                list.push((27, new().u16(vertical).0));
            }
            if no_underline == 0 && underline != 0xFF {
                list.push((26, new().u16(underline.into()).0));
            }
            if color != u32::MAX {
                text_color = Some(Color::Indexed(color & 0x7FFF));
            }
        }
        if let Some(color) = extra.text.or(text_color) {
            list.push((5, new().color(color).0));
        }
        if has(27) {
            let (one, rotation, two) = (r.u8()?, r.u8()?, r.u8()?);
            r.u8()?;
            let indent = r.u32()?;
            for (bit, kind, value) in [
                (0, 15, one & 7),
                (1, 16, one >> 4 & 7),
                (3, 17, rotation),
                (2, 20, one >> 3 & 1),
                (6, 22, two >> 4 & 1),
            ] {
                if set(bit) {
                    list.push((kind, vec![value]));
                }
            }
            if set(5) {
                list.push((18, new().u16(indent as u16).0));
            }
        }
        if has(28) {
            let (lines, more_lines) = (r.u32()?, r.u32()?);
            let sides = [
                (10, 8, lines & 15, lines >> 16 & 127, 0),
                (11, 9, lines >> 4 & 15, lines >> 23 & 127, 1),
                (12, 6, lines >> 8 & 15, more_lines & 127, 2),
                (13, 7, lines >> 12 & 15, more_lines >> 7 & 127, 3),
            ];
            for (bit, kind, line, color, side) in sides {
                if set(bit) {
                    let color = extra.sides[side].unwrap_or(Color::Indexed(color));
                    list.push((kind, new().color(color).u16(line as u16).0));
                }
            }
        }
        if has(29) {
            let pattern = r.u16()? >> 10;
            let colors = r.u16()?;
            if set(16) {
                list.push((0, vec![pattern as u8]));
            }
            let places = [
                (17, 1, colors & 127, extra.front),
                (18, 2, colors >> 7 & 127, extra.back),
            ];
            for (bit, kind, color, newer) in places {
                if set(bit) {
                    let color = newer.unwrap_or(Color::Indexed(color.into()));
                    list.push((kind, new().color(color).0));
                }
            }
        }
        if has(30) {
            let bits = r.u16()?;
            for (bit, kind, value) in [(8, 43, bits & 1), (9, 44, bits >> 1 & 1)] {
                if set(bit) {
                    list.push((kind, vec![value as u8]));
                }
            }
        }
        let mut out = new().u16(0).u16(0).u16(list.len() as u16);
        for (kind, data) in list {
            out = out.u16(kind).u16(u16::try_from(data.len() + 4).ok()?);
            out.0.extend(data);
        }
        dxf_xml(out.bytes())
    }

    // The package.

    /// The package, with the parts of `about`, the document's properties.
    /// The colours the file numbers from 8 on.
    fn palette(&self) -> Vec<[u8; 3]> {
        let usual = write::PALETTE.map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        let mut out = usual.to_vec();
        for (color, own) in out.iter_mut().zip(self.out.palette.iter().skip(8)) {
            if let Ok(own) = u32::from_str_radix(own, 16) {
                *color = [(own >> 16) as u8, (own >> 8) as u8, own as u8];
            }
        }
        out
    }

    fn finish(mut self, stream: &[u8], beside: Beside) -> Result<Converted, Error> {
        self.list_formats();
        if !self.out.table_styles.is_empty() {
            if self.in_table_style {
                self.out.table_styles += "</tableStyle>";
            }
            self.out.table_styles += "</tableStyles>";
        }
        let mut parts: Vec<(String, String, String)> = Vec::new();
        let mut related = String::new();
        let mut sheet_list = String::new();
        let mut part = |name: String, kind: &str, data: String| {
            parts.push((name, format!("{XML}{kind}+xml"), data));
        };
        let mut notes = 0;
        let mut drawings = 0;
        // The legacy drawings, the blocks of numbers their shapes have
        // taken, and the parts of the controls.
        let mut legacy = 0;
        let mut blocks = 0;
        let mut control_parts = 0;
        let mut more: Vec<(String, Vec<u8>)> = Vec::new();
        let theme = match self.theme.take().and_then(|package| theme_in(&package)) {
            Some(theme) => String::from_utf8_lossy(&theme).into_owned(),
            None => crate::theme::office_2007(),
        };
        let looks = Looks {
            theme: crate::theme::read(&theme).colors.colors.to_vec(),
            palette: self.palette(),
        };
        let from = if self.properties.contains(" date1904=") {
            super::xlsb::DAYS_TO_1904
        } else {
            0.
        };
        self.pivots.read(from, &mut self.refs);
        let mut pivots = pivots::Parts::default();
        let streams = self.streams(stream);
        // A save finds a sheet's part by its number, wherever it was moved.
        let different: HashSet<u16> = self.numbers.iter().copied().filter(|n| *n > 0).collect();
        if self.numbers.len() != self.tabs.len() || different.len() != self.tabs.len() {
            self.numbers.clear();
        }
        for (i, data) in streams.into_iter().enumerate() {
            let tab = &self.tabs[i];
            let Some(place) = tab.kept else { continue };
            let n = place + 1;
            let number = self.numbers.get(i).map_or(n, |n| usize::from(*n));
            let state = match tab.state {
                1 => r#" state="hidden""#,
                2 => r#" state="veryHidden""#,
                _ => "",
            };
            let _ = write!(
                sheet_list,
                r#"<sheet name="{}" sheetId="{number}"{state} r:id="rId{n}"/>"#,
                text_value(&tab.name)
            );
            let kind = if tab.is_chart {
                "chartsheet"
            } else {
                "worksheet"
            };
            let _ = write!(
                related,
                r#"<Relationship Id="rId{n}" Type="{OFFICE}{kind}" Target="{kind}s/sheet{n}.xml"/>"#
            );
            let is_chart = tab.is_chart;
            let own = [tab.name.clone()];
            let here = SheetRef::new(None, &own, 0, 0).prefix;
            self.here = here.unwrap_or_default();
            let mut sheet = Sheet::default();
            if is_chart {
                let chart = sheet.chart(&mut self, i, data, &looks);
                drawings += 1;
                part(
                    format!("xl/drawings/drawing{drawings}.xml"),
                    "drawing",
                    drawings::of_chart_sheet(),
                );
                more.push((
                    format!("xl/drawings/_rels/drawing{drawings}.xml.rels"),
                    relationships(&format!(
                        r#"<Relationship Id="rId1" Type="{OFFICE}chart" Target="{chart}"/>"#
                    ))
                    .into_bytes(),
                ));
                more.push((
                    format!("xl/chartsheets/_rels/sheet{n}.xml.rels"),
                    relationships(&format!(
                        r#"<Relationship Id="drawing" Type="{OFFICE}drawing" Target="../drawings/drawing{drawings}.xml"/>"#
                    ))
                    .into_bytes(),
                ));
                let made = crate::package::chart_sheets::of_worksheet(&sheet.xml.xml());
                part(
                    format!("xl/chartsheets/sheet{n}.xml"),
                    "spreadsheetml.chartsheet",
                    made.unwrap_or_default(),
                );
                continue;
            }
            sheet.read(&mut self, i, data);
            let mut links = std::mem::take(&mut sheet.relations);
            // Each sheet's shapes are numbered in blocks of their own:
            // Excel takes one for another's where two sheets share them.
            let first = (blocks + 1) * SHAPES;
            let mut made = sheet.drawing(&mut self, &looks, data, first + 1);
            if let Some(drawing) = made.part {
                drawings += 1;
                part(
                    format!("xl/drawings/drawing{drawings}.xml"),
                    "drawing",
                    drawing,
                );
                if !made.relations.is_empty() {
                    more.push((
                        format!("xl/drawings/_rels/drawing{drawings}.xml.rels"),
                        relationships(&made.relations).into_bytes(),
                    ));
                }
                let _ = write!(
                    links,
                    r#"<Relationship Id="drawing" Type="{OFFICE}drawing" Target="../drawings/drawing{drawings}.xml"/>"#
                );
                sheet.xml.drawing = r#"<drawing r:id="drawing"/>"#.into();
            }
            let mut shapes = String::new();
            let mut list = String::new();
            let mut shape_count = 0;
            for (i, control) in std::mem::take(&mut made.controls).into_iter().enumerate() {
                control_parts += 1;
                shapes += &control.shape;
                list += &control.item;
                more.push((
                    format!("xl/ctrlProps/ctrlProp{control_parts}.xml"),
                    control.props.into_bytes(),
                ));
                let _ = write!(
                    links,
                    r#"<Relationship Id="{}" Type="{OFFICE}ctrlProp" Target="../ctrlProps/ctrlProp{control_parts}.xml"/>"#,
                    controls::relation(i)
                );
                shape_count += 1;
            }
            if !list.is_empty() {
                sheet.xml.controls = controls::list(&list);
            }
            let boxes = first + 1 + shape_count;
            if let Some((comments, drawing)) = sheet.comments(&self.fonts, &made.notes, boxes) {
                notes += 1;
                shape_count += sheet.notes.len() as u32;
                part(
                    format!("xl/comments{notes}.xml"),
                    "spreadsheetml.comments",
                    comments,
                );
                shapes.insert_str(0, &drawing);
                let _ = write!(
                    links,
                    r#"<Relationship Id="notes" Type="{OFFICE}comments" Target="../comments{notes}.xml"/>"#
                );
            }
            if !shapes.is_empty() {
                legacy += 1;
                let last = blocks + 1 + shape_count / SHAPES;
                let claimed: Vec<String> = (blocks + 1..=last).map(|b| b.to_string()).collect();
                blocks = last;
                let kind = if list.is_empty() {
                    ""
                } else {
                    controls::SHAPE_TYPE
                };
                more.push((
                    format!("xl/drawings/vmlDrawing{legacy}.vml"),
                    legacy_drawing(&claimed.join(","), &format!("{kind}{shapes}")).into_bytes(),
                ));
                let _ = write!(
                    links,
                    r#"<Relationship Id="boxes" Type="{OFFICE}vmlDrawing" Target="../drawings/vmlDrawing{legacy}.vml"/>"#
                );
                sheet.xml.legacy_drawing = r#"<legacyDrawing r:id="boxes"/>"#.into();
            }
            for n in &sheet.tables_made {
                let _ = write!(
                    links,
                    r#"<Relationship Id="table{n}" Type="{OFFICE}table" Target="../tables/table{n}.xml"/>"#
                );
                sheet
                    .xml
                    .tables
                    .push(format!(r#"<tablePart r:id="table{n}"/>"#));
            }
            pivots.add(
                &own[0],
                std::mem::take(&mut sheet.pivots),
                &mut self.pivots,
                &mut links,
            );
            if !sheet.printer.is_empty() && sheet.page.is_some() {
                let _ = write!(
                    links,
                    r#"<Relationship Id="{PRINTER}" Type="{OFFICE}printerSettings" Target="../printerSettings/printerSettings{n}.bin"/>"#
                );
                more.push((
                    format!("xl/printerSettings/printerSettings{n}.bin"),
                    std::mem::take(&mut sheet.printer),
                ));
            }
            if !links.is_empty() {
                more.push((
                    format!("xl/worksheets/_rels/sheet{n}.xml.rels"),
                    relationships(&links).into_bytes(),
                ));
            }
            part(
                format!("xl/worksheets/sheet{n}.xml"),
                "spreadsheetml.worksheet",
                sheet.xml.xml(),
            );
        }

        for (i, chart) in std::mem::take(&mut self.charts).into_iter().enumerate() {
            part(
                format!("xl/charts/chart{}.xml", i + 1),
                "drawingml.chart",
                chart,
            );
        }

        for (i, table) in std::mem::take(&mut self.tables.parts)
            .into_iter()
            .enumerate()
        {
            part(
                format!("xl/tables/table{}.xml", i + 1),
                "spreadsheetml.table",
                table,
            );
        }

        pivots.end(&mut self.pivots, &self.pivot_charts);
        related += &pivots.related;
        for (name, kind, data) in std::mem::take(&mut pivots.parts) {
            part(name, kind, data);
        }
        more.append(&mut pivots.more);

        let mut references = String::new();
        let mut number_of_book = 0;
        for book in &self.books {
            let Some(target) = &book.target else { continue };
            number_of_book += 1;
            let n = number_of_book;
            let _ = write!(references, r#"<externalReference r:id="book{n}"/>"#);
            let _ = write!(
                related,
                r#"<Relationship Id="book{n}" Type="{OFFICE}externalLink" Target="externalLinks/externalLink{n}.xml"/>"#
            );
            part(
                format!("xl/externalLinks/externalLink{n}.xml"),
                "spreadsheetml.externalLink",
                book.xml(),
            );
            let usual = format!("{OFFICE}externalLinkPath");
            let kind = if book.missing { PATH_MISSING } else { &usual };
            let link = format!(
                r#"<Relationship Id="rId1" Type="{kind}"{} TargetMode="External"/>"#,
                attr("Target", target)
            );
            more.push((
                format!("xl/externalLinks/_rels/externalLink{n}.xml.rels"),
                relationships(&link).into_bytes(),
            ));
        }

        let workbook = self.workbook_xml(&sheet_list, &references, &pivots.list);
        part(
            "xl/workbook.xml".into(),
            "spreadsheetml.sheet.main",
            workbook,
        );
        let mut strings = format!("{DECLARATION}<sst {MAIN}>");
        for text in &self.strings {
            let _ = write!(strings, "<si>{}</si>", text.xml(&self.fonts));
        }
        part(
            "xl/sharedStrings.xml".into(),
            "spreadsheetml.sharedStrings",
            strings + "</sst>",
        );
        self.out.fonts = std::mem::take(&mut self.fonts);
        part(
            "xl/styles.xml".into(),
            "spreadsheetml.styles",
            self.out.xml(),
        );
        for kind in ["styles", "sharedStrings"] {
            let _ = write!(
                related,
                r#"<Relationship Id="{kind}" Type="{OFFICE}{kind}" Target="{kind}.xml"/>"#
            );
        }
        let _ = write!(
            related,
            r#"<Relationship Id="theme" Type="{OFFICE}theme" Target="theme/theme1.xml"/>"#
        );
        part("xl/theme/theme1.xml".into(), "theme", theme);

        let mut kinds: String = parts
            .iter()
            .map(|(name, kind, _)| {
                format!(r#"<Override PartName="/{name}" ContentType="{kind}"/>"#)
            })
            .collect();
        kinds += &pivots.types();
        let mut top = format!(
            r#"<Relationship Id="rId1" Type="{OFFICE}officeDocument" Target="xl/workbook.xml"/>"#
        );
        for (part, relation, kind, data) in [
            (
                "docProps/core.xml",
                "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties",
                "application/vnd.openxmlformats-package.core-properties+xml",
                &beside.about[0],
            ),
            (
                "docProps/app.xml",
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties",
                "application/vnd.openxmlformats-officedocument.extended-properties+xml",
                &beside.about[1],
            ),
        ] {
            let Some(data) = data else { continue };
            let _ = write!(
                kinds,
                r#"<Override PartName="/{part}" ContentType="{kind}"/>"#
            );
            let _ = write!(
                top,
                r#"<Relationship Id="{}" Type="{relation}" Target="{part}"/>"#,
                &part[9..part.len() - 4]
            );
            more.push((part.into(), data.clone().into_bytes()));
        }
        for n in 1..=control_parts {
            let _ = write!(
                kinds,
                r#"<Override PartName="/xl/ctrlProps/ctrlProp{n}.xml" ContentType="application/vnd.ms-excel.controlproperties+xml"/>"#
            );
        }
        if let Some(project) = beside.project {
            const TO: &str = "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
            const KIND: &str = "application/vnd.ms-office.vbaProject";
            let _ = write!(
                kinds,
                r#"<Override PartName="/xl/vbaProject.bin" ContentType="{KIND}"/>"#
            );
            let _ = write!(
                related,
                r#"<Relationship Id="macros" Type="{TO}" Target="vbaProject.bin"/>"#
            );
            more.push(("xl/vbaProject.bin".into(), project));
            if let Some(signature) = beside.signature {
                let _ = write!(
                    kinds,
                    r#"<Override PartName="/xl/vbaProjectSignature.bin" ContentType="{KIND}Signature"/>"#
                );
                let link = format!(
                    r#"<Relationship Id="rId1" Type="{TO}Signature" Target="vbaProjectSignature.bin"/>"#
                );
                more.push((
                    "xl/_rels/vbaProject.bin.rels".into(),
                    relationships(&link).into_bytes(),
                ));
                more.push(("xl/vbaProjectSignature.bin".into(), signature));
            }
        }
        more.append(&mut self.images.files);
        let types = format!(
            r#"{DECLARATION}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="vml" ContentType="{XML}vmlDrawing"/><Default Extension="bin" ContentType="{XML}spreadsheetml.printerSettings"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Default Extension="jpg" ContentType="image/jpeg"/><Default Extension="gif" ContentType="image/gif"/><Default Extension="bmp" ContentType="image/bmp"/><Default Extension="tiff" ContentType="image/tiff"/><Default Extension="tif" ContentType="image/tiff"/><Default Extension="emf" ContentType="image/x-emf"/><Default Extension="wmf" ContentType="image/x-wmf"/><Default Extension="svg" ContentType="image/svg+xml"/><Default Extension="wdp" ContentType="image/vnd.ms-photo"/>{kinds}</Types>"#
        );
        let root = relationships(&top);
        let head = [
            ("[Content_Types].xml".to_owned(), types.into_bytes()),
            ("_rels/.rels".to_owned(), root.into_bytes()),
            (
                "xl/_rels/workbook.xml.rels".to_owned(),
                relationships(&related).into_bytes(),
            ),
        ];
        let rest = parts
            .into_iter()
            .map(|(name, _, data)| (name, data.into_bytes()))
            .chain(more);
        Ok(Converted {
            bytes: zip_parts(head.into_iter().chain(rest))?,
            lost: self.lost,
            damaged: Vec::new(),
            controls: 0,
        })
    }

    fn workbook_xml(&mut self, sheets: &str, references: &str, caches: &str) -> String {
        let mut protection = book_protection(self.protection);
        if !protection.is_empty() && self.password != 0 {
            protection += &attr("workbookPassword", format!("{:04X}", self.password));
        }
        let mut view = String::new();
        if let Some([x, y, width, height, flags, active, first, _, ratio]) = self.view {
            view += "<bookViews><workbookView";
            for (name, value) in [("xWindow", x), ("yWindow", y)] {
                view += &attr(name, value as i16);
            }
            view += &attr("windowWidth", width);
            view += &attr("windowHeight", height);
            if ratio != 600 {
                view += &attr("tabRatio", ratio);
            }
            for (name, tab) in [("firstSheet", first), ("activeTab", active)] {
                let place = self.tabs.get(usize::from(tab)).and_then(|t| t.kept);
                if let Some(place) = place.filter(|p| *p != 0) {
                    view += &attr(name, place);
                }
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
            view += &flag("minimized", flags & 2 != 0);
            if flags & 64 != 0 {
                view += &attr("autoFilterDateGrouping", 0);
            }
            match flags & 5 {
                0 | 4 => {}
                1 => view += &attr("visibility", "hidden"),
                _ => view += &attr("visibility", "veryHidden"),
            }
            view += "/></bookViews>";
        }
        let setting = |kind: u16| {
            let mut r = Bytes(self.calculation.get(&kind)?);
            r.u16()
        };
        let mut calculation = String::from("<calcPr");
        match setting(0x000D) {
            Some(0) => calculation += &attr("calcMode", "manual"),
            Some(2 | 0xFFFF) => calculation += &attr("calcMode", "autoNoTable"),
            _ => {}
        }
        if setting(0x000F) == Some(0) {
            calculation += &attr("refMode", "R1C1");
        }
        calculation += &flag("iterate", setting(0x0011).is_some_and(|v| v != 0));
        if let Some(count) = setting(0x000C) {
            calculation += &attr("iterateCount", count);
        }
        if let Some(delta) = self
            .calculation
            .get(&0x0010)
            .and_then(|d| Bytes(d).f64())
            .filter(|d| d.is_finite())
        {
            calculation += &attr("iterateDelta", number(delta));
        }
        if setting(0x000E) == Some(0) {
            calculation += &attr("fullPrecision", 0);
        }
        if setting(0x005F) == Some(0) {
            calculation += &attr("calcOnSave", 0);
        }

        let mut defined = String::new();
        for name in std::mem::take(&mut self.names) {
            if name.special || name.tokens.is_empty() {
                continue;
            }
            let Some(text) = self.formula(&name.tokens, &name.extra, (0, 0)) else {
                continue;
            };
            let builtin = if name.builtin { "_xlnm." } else { "" };
            let mut out = format!(r#"<definedName name="{builtin}{}""#, text_value(&name.text));
            if let Some(tab) = name.sheet {
                // A name of a sheet that is not read goes with it.
                let Some(place) = self.tabs.get(tab).and_then(|t| t.kept) else {
                    continue;
                };
                out += &attr("localSheetId", place);
            }
            out += &flag("hidden", name.hidden);
            if let Some(comment) = self.comments.get(&name.text.to_lowercase()) {
                out += &attr("comment", text_value(comment));
            }
            let _ = write!(defined, "{out}>{}</definedName>", text_value(&text));
        }
        let wrap = |tag: &str, inner: &str| {
            if inner.is_empty() {
                String::new()
            } else {
                format!("<{tag}>{inner}</{tag}>")
            }
        };
        let sharing = if self.sharing.is_empty() {
            String::new()
        } else {
            format!("<fileSharing{}/>", self.sharing)
        };
        let protection = if protection.is_empty() {
            protection
        } else {
            format!("<workbookProtection{protection}/>")
        };
        [
            DECLARATION,
            &format!("<workbook {MAIN}>"),
            &sharing,
            &format!("<workbookPr{}/>", self.properties),
            &protection,
            &view,
            &wrap("sheets", sheets),
            &wrap("externalReferences", references),
            &wrap("definedNames", &defined),
            &calculation,
            "/>",
            &wrap("pivotCaches", caches),
            "</workbook>",
        ]
        .concat()
    }
}

/// The add-ins' names are kept as those of books with these numbers.
const ADD_INS: usize = 1 << 20;

fn relationships(list: &str) -> String {
    format!(
        r#"{DECLARATION}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{list}</Relationships>"#
    )
}

/// The most bytes a theme may have. Excel's are of some thousands.
const MAX_THEME: u64 = 32 << 20;

/// The theme's part in the package a workbook keeps it in.
fn theme_in(package: &[u8]) -> Option<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).ok()?;
    crate::archive::check_declared(&zip).ok()?;
    let entry = zip.by_name("theme/theme/theme1.xml").ok()?;
    let mut out = Vec::new();
    entry.take(MAX_THEME + 1).read_to_end(&mut out).ok()?;
    (out.len() as u64 <= MAX_THEME).then_some(out)
}

/// The number format of an id every workbook has.
fn builtin_code(id: u16) -> &'static str {
    crate::layout::builtin_format(id.into()).unwrap_or("General")
}

/// The file another book's encoded path names.
fn external_path(encoded: &str) -> String {
    let mut chars = encoded.chars();
    if !encoded.starts_with('\u{1}') {
        return encoded.replace('\u{3}', "/");
    }
    chars.next();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\u{1}' => match chars.next() {
                // A server's name follows, not a drive's.
                Some('@') => out += "file:///\\\\",
                Some(drive) => {
                    let _ = write!(out, "file:///{drive}:\\");
                }
                None => {}
            },
            // The same drive, and the folder above.
            '\u{2}' => out.push('/'),
            '\u{4}' => out += "../",
            '\u{3}' => out.push(if out.starts_with("file:") { '\\' } else { '/' }),
            // An address, after how long it is.
            '\u{5}' => {
                chars.next();
                out.extend(chars);
                break;
            }
            '\u{6}'..='\u{8}' => {}
            c => out.push(c),
        }
    }
    out
}

/// A row of the values kept of another book's sheet.
fn external_row(r: &mut Bytes) -> Option<String> {
    let (last, first) = (r.u8()?, r.u8()?);
    let row = u32::from(r.u16()?) + 1;
    let mut out = format!(r#"<row r="{row}">"#);
    for col in first..=last {
        let (kind, text) = match r.u8()? {
            1 => ("", number(r.f64()?)),
            2 => (r#" t="str""#, text_value(&text(r)?)),
            4 => (r#" t="b""#, {
                let value = r.take(8)?[0];
                value.min(1).to_string()
            }),
            16 => {
                let value = r.take(8)?[0];
                (r#" t="e""#, error_name(value)?.to_owned())
            }
            _ => {
                r.take(8)?;
                continue;
            }
        };
        let col = zcel_core::column_name(col.into());
        let _ = write!(out, r#"<cell r="{col}{row}"{kind}><v>{text}</v></cell>"#);
    }
    Some(out + "</row>")
}

impl Book {
    fn xml(&self) -> String {
        let sheets: String = self
            .sheets
            .iter()
            .map(|name| format!(r#"<sheetName val="{}"/>"#, text_value(name)))
            .collect();
        let mut names: String = self
            .names
            .iter()
            .map(|(name, meaning)| external_name(name, meaning, &self.sheets))
            .collect();
        if !names.is_empty() {
            names = format!("<definedNames>{names}</definedNames>");
        }
        let values: String = self
            .values
            .iter()
            .map(|(sheet, rows)| {
                let failed = flag("refreshError", self.failed.contains(sheet));
                format!(r#"<sheetData sheetId="{sheet}"{failed}>{rows}</sheetData>"#)
            })
            .collect();
        // Excel refuses a file with a list of no sheets' values.
        let values = if values.is_empty() {
            values
        } else {
            format!("<sheetDataSet>{values}</sheetDataSet>")
        };
        format!(
            r#"{DECLARATION}<externalLink {MAIN}><externalBook r:id="rId1"><sheetNames>{sheets}</sheetNames>{names}{values}</externalBook></externalLink>"#
        )
    }
}

fn read_font(r: &mut Bytes) -> Option<Font> {
    let size = r.u16()?;
    let flags = r.u16()?;
    let color = r.u16()?;
    let weight = r.u16()?;
    let vertical = r.u16()?;
    let (underline, family, charset) = (r.u8()?, r.u8()?, r.u8()?);
    r.u8()?;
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
        color: if color == 0x7FFF {
            Color::None
        } else {
            Color::Indexed(color.into())
        },
        scheme: 0,
        name: short_text(r)?,
    })
}

fn read_format(r: &mut Bytes) -> Option<Format> {
    let font = font_index(r.u16()?.into()) as u16;
    let number = r.u16()?;
    let bits = r.u16()?;
    let (one, rotation, two, own) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
    let (lines, more_lines, colors) = (r.u32()?, r.u32()?, r.u16()?);
    let of_style = bits & 4 != 0;
    let own = own >> 2;
    let color = |i: u32| Color::Indexed(i & 127);
    let side = |line: u32, i: u32| {
        let line = (line & 15) as u8;
        (line, if line == 0 { Color::None } else { color(i) })
    };
    let pattern = more_lines >> 26;
    Some(Format {
        xf: Xf {
            style: None,
            number,
            font,
            rotation,
            indent: two & 15,
            horizontal: u16::from(one & 7),
            vertical: u16::from(one >> 4 & 7),
            wrap: one & 8 != 0,
            justify_last: one & 128 != 0,
            shrink: two & 16 != 0,
            reading: u16::from(two >> 6),
            locked: bits & 1 != 0,
            hidden: bits & 2 != 0,
            quote: bits & 8 != 0 && !of_style,
            pivot: colors & 0x4000 != 0,
            // For a style the bits say what it leaves alone.
            applied: if of_style { !own & 0x3F } else { own },
            ..Xf::default()
        },
        of_style,
        newer_font: false,
        fill: Fill::Pattern {
            pattern,
            front: color(colors.into()),
            back: color(u32::from(colors) >> 7),
        },
        border: Border {
            down: lines >> 30 & 1 != 0,
            up: lines >> 31 != 0,
            sides: [
                side(lines, lines >> 16),
                side(lines >> 4, lines >> 23),
                side(lines >> 8, more_lines),
                side(lines >> 12, more_lines >> 7),
                side(more_lines >> 21, more_lines >> 14),
            ],
        },
        parent: usize::from(bits >> 4),
    })
}

/// The name of one of the styles every workbook has.
fn builtin_style(id: u8, level: u8) -> String {
    match id {
        1 => format!("RowLevel_{}", u32::from(level) + 1),
        2 => format!("ColLevel_{}", u32::from(level) + 1),
        3 => "Comma".into(),
        4 => "Currency".into(),
        5 => "Percent".into(),
        6 => "Comma [0]".into(),
        7 => "Currency [0]".into(),
        8 => "Hyperlink".into(),
        9 => "Followed Hyperlink".into(),
        _ => "Normal".into(),
    }
}

/// The names Excel gives a meaning, by their numbers.
const BUILTIN: [&str; 14] = [
    "Consolidate_Area",
    "Auto_Open",
    "Auto_Close",
    "Extract",
    "Database",
    "Criteria",
    "Print_Area",
    "Print_Titles",
    "Recorder",
    "Data_Form",
    "Auto_Activate",
    "Auto_Deactivate",
    "Sheet_Title",
    "_FilterDatabase",
];

fn read_name(r: &mut Bytes) -> Option<DefinedName> {
    let flags = r.u16()?;
    r.u8()?;
    let count = usize::from(r.u8()?);
    let size = usize::from(r.u16()?);
    r.u16()?;
    let sheet = r.u16()?;
    r.u32()?;
    let mut text = r.chars(count)?;
    let builtin = flags & 0x20 != 0;
    if builtin {
        let id = text.chars().next()? as usize;
        text = BUILTIN.get(id)?.to_string();
    }
    let newer = ["_xlfn.", "_xlpm.", "_xlws.", "_xludf."]
        .iter()
        .any(|p| text.starts_with(p));
    Some(DefinedName {
        text,
        builtin,
        sheet: usize::from(sheet).checked_sub(1),
        hidden: flags & 1 != 0,
        special: newer || flags & 0xE != 0,
        tokens: r.take(size)?.to_vec(),
        extra: r.0.to_vec(),
    })
}

// Sheets.

/// A shared formula's tokens, and what follows them.
type Tokens = (Vec<u8>, Vec<u8>);

/// The cells one conditional format's rules are for.
struct Rules {
    ranges: Vec<Range>,
    rules: Vec<Rule>,
}

/// What the colours of drawings are, by their numbers.
struct Looks {
    theme: Vec<u32>,
    palette: Vec<[u8; 3]>,
}

struct Note {
    row: u16,
    col: u16,
    shown: bool,
    object: u16,
    author: String,
}

/// What is read of a sheet before it is written.
#[derive(Default)]
struct Sheet {
    xml: SheetXml,
    relations: String,
    cells: BTreeMap<(u32, u32), String>,
    rows: BTreeMap<u32, RowLook>,
    default_height: u16,
    height_flags: u16,
    characters: u16,
    wide: Option<u16>,
    levels: [u8; 2],
    properties: u16,
    filtered: bool,
    color: Color,
    code: Option<String>,
    window: Option<([u16; 3], u16, [u16; 2])>,
    zoom: Option<u16>,
    layout: Option<(u16, u16)>,
    pane: String,
    selections: String,
    margins: [f64; 6],
    printer: Vec<u8>,
    print: u16,
    page: Option<Vec<u8>>,
    texts: [Option<String>; 6],
    header_flags: Option<u16>,
    protected: [bool; 3],
    password: u16,
    allowed: Option<u32>,
    rules: Vec<Rules>,
    /// The last of the rules with each id.
    rule_ids: HashMap<u16, usize>,
    /// A newer rule follows, for the cells of the rules with this id.
    next_for: Option<u16>,
    /// Data bars read, and what newer versions say of them.
    bars: u32,
    newer_bars: String,
    notes: Vec<Note>,
    /// The object described last, and the text of each note's box.
    object: Kind,
    object_texts: HashMap<u16, Rich>,
    art: Art,
    /// The columns with a width of their own: the first, the last and it,
    /// in pixels.
    widths: Vec<(u32, u32, f64)>,
    links: Vec<(Range, String)>,
    filter: Option<Filter>,
    /// The columns of the filter written, by a record of either age.
    filter_columns: BTreeMap<u16, FilterColumn>,
    /// What the records that continue others say more of.
    continued: Continued,
    /// The records of its tables, and the numbers of their parts.
    tables: Vec<tables::Records>,
    tables_made: Vec<usize>,
    /// There are records of PivotTables, and the tables made of them.
    has_pivots: bool,
    pivots: Vec<pivots::Table>,
}

/// What the values and dates after a newer record are of.
#[derive(Default)]
enum Continued {
    #[default]
    Nothing,
    /// A column of the filter of the sheet, or of the table at the place.
    Column(Option<usize>, u16),
    /// The sort of the table at the place.
    Sorting(usize),
}

/// A column's filter: the records .xlsb would have for it.
#[derive(Default)]
struct FilterColumn {
    hidden: bool,
    records: Vec<(u16, Vec<u8>)>,
    /// How many criteria the list has that are still to come.
    listed: bool,
}

impl FilterColumn {
    /// The older record of a filter, and the column it is of.
    fn read(r: &mut Bytes) -> Option<(u16, Self)> {
        let index = r.u16()?;
        let flags = r.u16()?;
        let mut column = FilterColumn::default();
        let conditions = [Condition::read(r)?, Condition::read(r)?];
        let mut texts = Vec::new();
        for condition in &conditions {
            texts.push(match condition.kind {
                6 => Some(r.chars(usize::from(condition.data[4]))?),
                _ => None,
            });
        }
        let used: Vec<_> = conditions
            .iter()
            .zip(&texts)
            .filter(|(c, _)| c.kind != 0)
            .collect();
        let new = Wide::default;
        if flags & 0x10 != 0 {
            let least = conditions[0].number();
            let bits = (flags >> 5 & 1) | (flags >> 6 & 1) << 1 | u16::from(least.is_some()) << 2;
            let value = least.unwrap_or(0.);
            column.records.push((
                170,
                new().u8(bits as u8).f64(f64::from(flags >> 7)).f64(value).0,
            ));
        } else if !used.is_empty()
            && used
                .iter()
                .enumerate()
                .all(|(i, (c, _))| c.kind == 0xC || c.kind != 0xE && flags >> (2 + i) & 1 != 0)
        {
            // One or two values picked from the list.
            let blank = used.iter().any(|(c, _)| c.kind == 0xC);
            column.records.push((165, new().u32(blank.into()).0));
            for (condition, text) in used {
                if let Some(value) = condition.shown(text.as_deref()) {
                    column.records.push((167, new().text(&value).0));
                }
            }
            column.records.push((166, Vec::new()));
        } else if !used.is_empty() {
            let and = used.len() == 2 && flags & 3 == 0;
            column.records.push((172, new().u32(and.into()).0));
            for (condition, text) in used {
                column.records.push((174, condition.wide(text.as_deref())));
            }
            column.records.push((173, Vec::new()));
        }
        Some((index, column))
    }
}

/// Writes the columns of a filter.
fn put_filter(filter: &mut Filter, columns: BTreeMap<u16, FilterColumn>) {
    for (index, column) in columns {
        let start = Wide::default().u32(index.into()).u16(column.hidden.into());
        filter.record(163, start.bytes());
        for (kind, data) in &column.records {
            filter.record(*kind, Bytes(data));
        }
        if column.listed {
            filter.record(166, Bytes(&[]));
        }
        filter.record(164, Bytes(&[]));
    }
}

impl Sheet {
    fn read(&mut self, book: &mut Converter, tab: usize, stream: &[u8]) {
        self.default_height = 255;
        self.characters = 8;
        self.properties = 0x4C1;
        self.margins = [0.75, 0.75, 1., 1., 0.5, 0.5];
        self.cells(book, stream);
        for record in substream(stream) {
            let _ = self.record(book, tab, record);
        }
        let list = std::mem::take(&mut self.tables);
        let cells = &self.cells;
        let formula = |at: (u32, u32)| tables::formula_in(cells.get(&at)?);
        self.tables_made = tables::read(list, book, &formula);
        if self.has_pivots {
            self.pivots = pivots::tables(stream, book);
        }
        self.write();
    }

    /// Reads a sheet that is a chart alone: its tab, its view and its page.
    /// What its chart's part is called comes back.
    fn chart(&mut self, book: &mut Converter, tab: usize, stream: &[u8], looks: &Looks) -> String {
        self.properties = 0x4C1;
        self.margins = [0.75, 0.75, 1., 1., 0.5, 0.5];
        for record in substream(stream) {
            // The others are those of the chart.
            if matches!(
                record.kind,
                0x0014 | 0x0015 | 0x0026
                    ..=0x0029
                        | 0x004D
                        | 0x0012
                        | 0x0013
                        | 0x0063
                        | 0x0083
                        | 0x0084
                        | 0x00A1
                        | 0x0862
                        | 0x089C
                        | 0x01BA
                        | 0x023E
            ) {
                let _ = self.record(book, tab, record);
            }
        }
        // Where it is not said how the page lies, a chart's lies on its side.
        // One that never met a printer says nothing of the page.
        if let Some([size @ .., _, _, _, _, _, _, flags]) = self
            .page
            .as_mut()
            .and_then(|page| page.first_chunk_mut::<11>())
            && *flags & 0x44 != 0
        {
            if *flags & 4 != 0 {
                // The paper and the scale.
                *size = [1, 0, 100, 0];
            }
            *flags &= !0x46;
        }
        self.write();
        let mut lost = Vec::new();
        let target = self.charts(book, looks, &[stream], &mut lost);
        // A sheet that is a chart keeps its page, which is the sheet's.
        for what in lost.into_iter().filter(|what| *what != charts::PAGES) {
            book.lose(what);
        }
        target.into_iter().next().flatten().unwrap_or_else(|| {
            book.lose("charts");
            book.charts.push(charts::nothing());
            chart_name(book.charts.len())
        })
    }

    /// Makes the parts of the charts whose records `all` are: how each is
    /// called from a drawing, unless it could not be read.
    fn charts(
        &self,
        book: &mut Converter,
        looks: &Looks,
        all: &[&[u8]],
        lost: &mut Vec<&'static str>,
    ) -> Vec<Option<String>> {
        let mut out = Vec::new();
        let unread = std::cell::Cell::new(false);
        for stream in all {
            if book.charts.len() >= MOST_CHARTS {
                out.push(None);
                continue;
            }
            let made = charts::read(
                stream,
                &mut charts::Making {
                    with: &mut Making {
                        images: &mut book.images,
                        fonts: &book.fonts,
                        palette: &looks.palette,
                        theme: &looks.theme,
                        cells: Cells {
                            lefts: Vec::new(),
                            tops: Vec::new(),
                        },
                        first: 0,
                        lost: &mut |what| {
                            if !lost.contains(&what) {
                                lost.push(what);
                            }
                        },
                    },
                    codes: &book.codes,
                    formula: &mut |tokens| match decode(&book.refs, tokens, &[], (0, 0)) {
                        Some(Formula::Text(text)) => Some(text),
                        _ => {
                            unread.set(true);
                            None
                        }
                    },
                    from_1904: book.properties.contains(" date1904="),
                    room: &mut book.room_of_charts,
                    pivots: &mut book.pivot_charts,
                },
            );
            out.push(made.map(|xml| {
                book.charts.push(xml);
                chart_name(book.charts.len())
            }));
        }
        if unread.get() {
            lost.push("some cells that charts show");
        }
        out
    }

    /// Reads the cells, their rows and formulas.
    fn cells(&mut self, book: &mut Converter, stream: &[u8]) {
        let mut shared: HashMap<(u32, u32), Tokens> = HashMap::new();
        // A formula whose tokens or text come in the records after it.
        let mut open: Option<Open> = None;
        for record in substream(stream) {
            let mut r = Bytes(record.data);
            let r = &mut r;
            let _ = (|| -> Option<()> {
                match record.kind {
                    0x0207 => {
                        let count = usize::from(r.u16()?);
                        let wide = r.u8()? & 1 != 0;
                        let mut pieces = Pieces::new(record);
                        pieces.skip(3)?;
                        let text = pieces.chars(count, wide)?;
                        open.as_mut()?.value = Value::Text(text);
                        return Some(());
                    }
                    0x04BC => {
                        read_narrow_range(r)?;
                        r.u16()?;
                        let size = r.u16()?;
                        let tokens = r.take(size.into())?.to_vec();
                        let at = open.as_ref()?.at;
                        shared.insert(at, (tokens, joined(r.0, &record.more).into_owned()));
                        return Some(());
                    }
                    0x0221 => {
                        let range = read_narrow_range(r)?;
                        r.take(6)?;
                        let size = r.u16()?;
                        let tokens = r.take(size.into())?;
                        let extra = joined(r.0, &record.more);
                        let open = open.as_mut()?;
                        let text = book.formula(tokens, &extra, open.at);
                        open.formula = text.map(|t| CellFormula::Array(t, range_of(range)));
                        open.shared = None;
                        return Some(());
                    }
                    0x0236 => {
                        let range = read_narrow_range(r)?;
                        let flags = r.u16()?;
                        let places = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
                        // The bits are .xlsb's, two places up.
                        let mut wide = Wide::default().range(range);
                        for place in places {
                            wide = wide.u32(place.into());
                        }
                        let wide = wide.u8((flags >> 2) as u8);
                        let open = open.as_mut()?;
                        if open.at == (range[0], range[2]) {
                            open.formula = data_table(wide.bytes()).map(CellFormula::DataTable);
                        }
                        return Some(());
                    }
                    _ => {}
                }
                if let Some(open) = open.take() {
                    self.close(book, &shared, open);
                }
                let cell = |r: &mut Bytes| -> Option<((u32, u32), u16)> {
                    Some(((r.u16()?.into(), r.u16()?.into()), r.u16()?))
                };
                match record.kind {
                    0x0225 => {
                        self.height_flags = r.u16()?;
                        self.default_height = r.u16()?;
                    }
                    0x0208 => {
                        let row = u32::from(r.u16()?);
                        r.u32()?;
                        let height = r.u16()?;
                        r.u32()?;
                        let flags = r.u16()?;
                        let style = r.u16()?;
                        let look = RowLook {
                            row,
                            style: (flags & 0x80 != 0).then(|| book.style_of(style)),
                            height: height & 0x7FFF,
                            custom_height: flags & 0x40 != 0,
                            hidden: flags & 0x20 != 0,
                            level: (flags & 7) as u8,
                            collapsed: flags & 0x10 != 0,
                        };
                        self.rows.insert(row, look);
                    }
                    0x0201 => {
                        let (at, style) = cell(r)?;
                        self.put(at, book.style_of(style), &Value::None, None);
                    }
                    0x0203 => {
                        let (at, style) = cell(r)?;
                        self.put(at, book.style_of(style), &Value::Number(r.f64()?), None);
                    }
                    0x027E => {
                        let (at, style) = cell(r)?;
                        let value = Value::Number(rk(r.u32()?));
                        self.put(at, book.style_of(style), &value, None);
                    }
                    0x00BD | 0x00BE => {
                        let row = u32::from(r.u16()?);
                        let first = u32::from(r.u16()?);
                        let size = if record.kind == 0x00BD { 6 } else { 2 };
                        let count = r.0.len().checked_sub(2)? / size;
                        for col in (first..).take(count) {
                            let style = r.u16()?;
                            let value = if size == 6 {
                                Value::Number(rk(r.u32()?))
                            } else {
                                Value::None
                            };
                            self.put((row, col), book.style_of(style), &value, None);
                        }
                    }
                    0x00FD => {
                        let (at, style) = cell(r)?;
                        let value = Value::Shared(r.u32()?);
                        self.put(at, book.style_of(style), &value, None);
                    }
                    0x0204 | 0x00D6 => {
                        let (at, style) = cell(r)?;
                        let value = Value::Text(text(r)?);
                        self.put(at, book.style_of(style), &value, None);
                    }
                    0x0205 => {
                        let (at, style) = cell(r)?;
                        let value = r.u8()?;
                        let value = if r.u8()? != 0 {
                            Value::Error(error_name(value).unwrap_or("#VALUE!"))
                        } else {
                            Value::Bool(value != 0)
                        };
                        self.put(at, book.style_of(style), &value, None);
                    }
                    0x0006 => {
                        let (at, style) = cell(r)?;
                        let result = r.take(8)?;
                        r.take(6)?;
                        let value = match (result[6..] == [0xFF, 0xFF], result[0]) {
                            (true, 0 | 3) => Value::Text(String::new()),
                            (true, 1) => Value::Bool(result[2] != 0),
                            (true, _) => Value::Error(error_name(result[2]).unwrap_or("#VALUE!")),
                            _ => Value::Number(Bytes(result).f64()?),
                        };
                        let size = r.u16()?;
                        let tokens = r.take(size.into())?;
                        let mut found = Open {
                            at,
                            style: book.style_of(style),
                            value,
                            formula: None,
                            shared: None,
                        };
                        let extra = joined(r.0, &record.more);
                        match decode(&book.refs, tokens, &extra, at) {
                            Some(Formula::Text(text)) => {
                                found.formula = Some(CellFormula::Plain(text));
                            }
                            // Inside a data table or an array, whose first
                            // cell says it for all.
                            Some(Formula::DataTable(..)) => {}
                            Some(Formula::At(row, col)) => found.shared = Some((row, col)),
                            None => book.lose("some formulas"),
                        }
                        open = Some(found);
                    }
                    _ => {}
                }
                Some(())
            })();
        }
        if let Some(open) = open {
            self.close(book, &shared, open);
        }
    }

    /// Writes a formula's cell once all of it has been read.
    fn close(&mut self, book: &mut Converter, shared: &HashMap<(u32, u32), Tokens>, open: Open) {
        let mut formula = open.formula;
        if formula.is_none()
            && let Some((tokens, extra)) = open.shared.and_then(|at| shared.get(&at))
        {
            formula = book.formula(tokens, extra, open.at).map(CellFormula::Plain);
        }
        self.put(open.at, open.style, &open.value, formula.as_ref());
    }

    fn put(&mut self, at: (u32, u32), style: u32, value: &Value, formula: Option<&CellFormula>) {
        let mut out = String::new();
        write_cell(&mut out, at, style, value, formula, false);
        self.cells.insert(at, out);
    }

    /// Everything but the cells.
    fn record(&mut self, book: &mut Converter, tab: usize, record: Record) -> Option<()> {
        let kind = record.kind;
        let mut r = Bytes(record.data);
        let r = &mut r;
        match kind {
            // The workbook's settings, which each sheet has a copy of.
            0x000C | 0x000D | 0x000F | 0x0010 | 0x0011 | 0x005F => {
                let data = record.data.to_vec();
                book.calculation.entry(kind).or_insert(data);
            }
            0x0055 => self.characters = r.u16()?,
            0x0099 => self.wide = Some(r.u16()?),
            0x0080 => {
                r.u32()?;
                let (rows, columns) = (r.u16()?, r.u16()?);
                self.levels = [rows, columns].map(|l| l.saturating_sub(1).min(7) as u8);
            }
            0x0081 => {
                self.properties = r.u16()?;
                if self.properties & 0x10 != 0 {
                    book.lose("dialog sheets");
                }
            }
            0x009B => self.filtered = true,
            0x01BA => self.code = Some(text(r)?),
            0x0862 => {
                r.take(12)?;
                let size = r.u32()?;
                let index = r.u32()? & 127;
                self.color = if size >= 40 {
                    r.u32()?;
                    newer_color(r)?
                } else {
                    Color::Indexed(index)
                };
                // The number of no colour.
                if matches!(self.color, Color::Indexed(127) | Color::Auto) {
                    self.color = Color::None;
                }
            }
            0x007D => {
                let (first, last) = (r.u16()?, r.u16()?);
                let (width, style, flags) = (r.u16()?, r.u16()?, r.u16()?);
                // Past the last column means all that are left, of which a
                // newer sheet has more.
                let last = if last > 255 {
                    zcel_core::MAX_COLS - 1
                } else {
                    last.into()
                };
                let wide = Wide::default()
                    .u32(first.min(255).into())
                    .u32(last)
                    .u32(width.into())
                    .u32(book.style_of(style))
                    .u16(flags);
                self.xml.columns += &column(&mut wide.bytes())?;
                let pixels = if flags & 1 != 0 {
                    0.
                } else {
                    (f64::from(width) / 256. * 7.).round()
                };
                self.widths.push((first.into(), last, pixels));
            }
            0x023E => {
                let first = [r.u16()?, r.u16()?, r.u16()?];
                let color = r.u16()?;
                r.u16()?;
                self.window = Some((first, color, [r.u16()?, r.u16()?]));
            }
            0x00A0 => {
                let (over, under) = (r.u16()?, r.u16()?);
                let percent = f64::from(over) / f64::from(under.max(1)) * 100.;
                self.zoom = Some(percent.round() as u16);
            }
            0x088B => {
                r.take(12)?;
                self.layout = Some((r.u16()?, r.u16()?));
            }
            0x0041 => {
                let places = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
                let active = r.u8()?;
                let window = self.window?.0[0];
                // Frozen, and frozen at once rather than split first.
                let frozen = match (window & 8 != 0, window & 0x100 != 0) {
                    (true, true) => 3,
                    (true, false) => 1,
                    _ => 0,
                };
                let wide = Wide::default()
                    .f64(places[0].into())
                    .f64(places[1].into())
                    .u32(places[2].into())
                    .u32(places[3].into())
                    .u32(active.into())
                    .u8(frozen);
                self.pane = pane(&mut wide.bytes())?;
            }
            0x001D => {
                let pane = r.u8()?;
                let (row, col, active) = (r.u16()?, r.u16()?, r.u16()?);
                let count = r.u16()?;
                let mut wide = Wide::default()
                    .u32(pane.into())
                    .u32(row.into())
                    .u32(col.into())
                    .u32(active.into())
                    .u32(count.into());
                for _ in 0..count {
                    wide = wide.range(read_narrow_range(r)?);
                }
                self.selections += &selection(&mut wide.bytes())?;
            }
            0x00E5 => {
                for range in read_ranges(r)? {
                    let range = attr("ref", range_of(range));
                    self.xml.merges.push(format!("<mergeCell{range}/>"));
                }
            }
            0x01B8 => {
                let range = read_range(r)?;
                if self.link(range, r).is_none() {
                    book.lose("some hyperlinks");
                }
            }
            // The tip of the link before.
            0x0800 => {
                r.take(10)?;
                let tip = r.utf16(r.0.len() / 2)?;
                let tip = text_value(tip.trim_end_matches('\0')).replace('\n', "&#10;");
                let link = &mut self.links.last_mut()?.1;
                if !link.contains(" tooltip=") {
                    let _ = write!(link, r#" tooltip="{tip}""#);
                }
            }
            0x01B0 | 0x0879 => {
                if kind == 0x0879 {
                    r.take(12)?;
                }
                r.u16()?;
                let id = r.u16()? >> 1;
                read_range(r)?;
                self.rules.push(Rules {
                    ranges: read_ranges(r)?,
                    rules: Vec::new(),
                });
                self.rule_ids.insert(id, self.rules.len() - 1);
                self.next_for = Some(id);
            }
            0x01B1 => self.rule(book, r)?,
            0x087A => self.newer_rule(book, r)?,
            0x087B => {
                r.take(12)?;
                let newer = r.u32()? != 0;
                let id = r.u16()?;
                if newer {
                    self.next_for = Some(id);
                } else {
                    self.extend_rule(book, id, r)?;
                }
            }
            0x01BE => {
                let validation = self.validation(book, r)?;
                self.xml.validations.push(validation);
            }
            0x001C => {
                let (row, col, flags, object) = (r.u16()?, r.u16()?, r.u16()?, r.u16()?);
                self.notes.push(Note {
                    row,
                    col,
                    shown: flags & 2 != 0,
                    object,
                    author: text(r)?,
                });
            }
            0x005D => {
                r.u32()?;
                let (kind, number) = (r.u16()?, r.u16()?);
                let flags = r.u16().unwrap_or(0x11);
                // The arrow of a filter or a list, which says that it is
                // only the program's.
                let own = kind == 0x14 && flags & 0x100 != 0;
                self.object = Kind {
                    kind: if own { Kind::NOTHING } else { kind },
                    number,
                    linked: holds(record.data, 0x09).is_some(),
                    camera: holds(record.data, 0x08)
                        .is_some_and(|data| data.first().is_some_and(|f| f & 0x80 != 0)),
                    unlocked: flags & 1 == 0,
                    unprinted: flags & 0x10 == 0,
                };
                let place = self.art.objects.len();
                self.art.objects.push((self.art.bytes.len(), self.object));
                if let Some(name) = holds(record.data, 0x04)
                    && let Some(name) = controls::formula(book, name)
                {
                    self.art.macros.insert(place, name);
                }
                let mut its_own = false;
                if controls::is_one(self.object.kind) {
                    // Of a long list, some lines come in the records after
                    // it.
                    let long = controls::has_lines(kind) && !record.more.is_empty();
                    let (mut control, whole) = Control::read(book, kind, record.data);
                    if long && !whole {
                        let all = joined(record.data, &record.more);
                        control = Control::read(book, kind, &all).0;
                        its_own = true;
                    }
                    self.art.controls.insert(place, control);
                }
                // The drawing goes on after it.
                for more in record.more.iter().filter(|_| !its_own) {
                    self.art.bytes.extend(*more);
                }
            }
            0x01B6 => {
                let (flags, turned) = (r.u16()?, r.u16()?);
                r.take(6)?;
                let count = usize::from(r.u16()?);
                let size = if count > 0 { r.u16()? } else { 0 };
                let mut pieces = Pieces {
                    now: Bytes(&[]),
                    more: record.more.clone().into_iter(),
                    phonetic: false,
                };
                let mut rich = Rich {
                    // The first record of text starts with its width.
                    text: pieces.chars(count, false).unwrap_or_default(),
                    runs: Vec::new(),
                };
                let mut runs = Vec::new();
                while runs.len() < usize::from(size) {
                    let Some(here) = pieces.here() else { break };
                    let some = here.0.len().min(usize::from(size) - runs.len());
                    runs.extend(here.take(some)?);
                }
                let (runs, _) = runs.as_chunks::<8>();
                let runs = runs.iter().map(|run| {
                    let place = u16::from_le_bytes([run[0], run[1]]);
                    let font = u16::from_le_bytes([run[2], run[3]]);
                    (usize::from(place), usize::from(font))
                });
                // The last only says where the text ends.
                rich.runs = font_runs(runs.filter(|run| run.0 < count.max(1)));
                if self.object.kind == NOTE {
                    self.object_texts.insert(self.object.number, rich);
                } else {
                    let link = self.text_link(book, record.data);
                    let words = Words {
                        rich,
                        flags,
                        turned,
                        link,
                    };
                    self.art.words.push((self.art.bytes.len(), words));
                }
                // The drawing goes on after it.
                self.art.bytes.extend(pieces.now.0);
                for more in pieces.more {
                    self.art.bytes.extend(more);
                }
            }
            0x00EC => {
                self.art.bytes.extend(record.data);
                for more in &record.more {
                    self.art.bytes.extend(*more);
                }
            }
            0x0012 => self.protected[0] = r.u16()? != 0,
            0x0063 => self.protected[1] = r.u16()? != 0,
            0x00DD => self.protected[2] = r.u16()? != 0,
            0x0013 => self.password = r.u16()?,
            0x0867 => {
                r.take(12)?;
                let kind = r.u16()?;
                r.take(5)?;
                if kind == 2 {
                    self.allowed = Some(r.u32()?);
                }
            }
            // The printer's own settings, which only it can read.
            0x004D => {
                if r.u16()? == 0 {
                    self.printer = joined(r.0, &record.more).into_owned();
                }
            }
            0x086C => {
                r.take(4)?;
                let cell = attr("r", range_of(read_range(r)?));
                let _ = write!(self.xml.watches, "<cellWatch{cell}/>");
            }
            0x0868 => self.feature(r)?,
            // Tables.
            0x00AF => book.lose("scenarios"),
            0x0050 | 0x0051 | 0x0052 | 0x01B5 => book.lose("how sheets were consolidated"),
            0x00E9 => book.lose("the picture behind a sheet"),
            0x0866 => book.lose("pictures in headers and footers"),
            0x0801 => book.lose(PUBLISHED),
            0x0872 | 0x0878 => {
                let data = joined(record.data, &record.more).into_owned();
                self.tables.push(tables::Records::new(data));
            }
            0x0875 => {
                r.take(12)?;
                let data = joined(r.0, &record.more);
                self.tables.last_mut()?.go_on(&data);
            }
            0x0877 => {
                let data = joined(record.data, &record.more);
                self.tables.last_mut()?.more(&mut Bytes(&data))?;
            }
            0x01AD | 0x0876 => book.lose("connections to outside data"),
            0x0895 => {
                self.continued = Continued::Nothing;
                let data = joined(record.data, &record.more);
                let Some(sorting) = tables::sorting(&mut Bytes(&data), &self.tables) else {
                    book.lose(super::xlsb::SORTING);
                    return Some(());
                };
                let place = self.tables.len() - 1;
                self.tables[place].sorting = Some(sorting);
                self.continued = Continued::Sorting(place);
            }
            0x0090 => book.lose(super::xlsb::SORTING),
            0x00B0 => self.has_pivots = true,
            0x009D if self.filter.is_none() => {
                let name = &book.names[*book.filters.get(&tab)?];
                let text = match decode(&book.refs, &name.tokens, &name.extra, (0, 0))? {
                    Formula::Text(text) => text,
                    _ => return None,
                };
                let cells = text.rsplit('!').next()?.replace('$', "");
                let (first, last) = cells.split_once(':').unwrap_or((&cells, &cells));
                let range = CellRange::new(first.parse().ok()?, last.parse().ok()?);
                self.filter = Some(Filter::new(range.to_string()));
            }
            0x009E => {
                let (index, column) = FilterColumn::read(r)?;
                self.filter_columns.insert(index, column);
            }
            0x087E => self.newer_filter(book, r)?,
            0x087F => match self.continued {
                Continued::Sorting(place) => {
                    let sorting = self.tables[place].sorting.as_mut()?;
                    tables::sort_by(sorting, r, &book.looks);
                }
                _ => self.criterion(r)?,
            },
            0x0014 => self.texts[0] = text(r).filter(|t| !t.is_empty()),
            0x0015 => self.texts[1] = text(r).filter(|t| !t.is_empty()),
            0x089C => {
                r.take(28)?;
                self.header_flags = Some(r.u16()?);
                let counts = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
                for (text, count) in self.texts[2..].iter_mut().zip(counts) {
                    if count > 0 {
                        r.u16()?;
                        *text = Some(r.chars(count.into())?);
                    }
                }
            }
            0x0083 => self.print |= u16::from(r.u16()? != 0),
            0x0084 => self.print |= u16::from(r.u16()? != 0) << 1,
            0x002A => self.print |= u16::from(r.u16()? != 0) << 2,
            0x002B => self.print |= u16::from(r.u16()? != 0) << 3,
            0x0026..=0x0029 => self.margins[usize::from(kind) - 0x26] = r.f64()?,
            0x00A1 => {
                self.page = Some(record.data.to_vec());
                r.take(16)?;
                self.margins[4] = r.f64()?;
                self.margins[5] = r.f64()?;
            }
            0x001A | 0x001B => {
                self.xml.in_columns = kind == 0x001A;
                for _ in 0..r.u16()? {
                    let (at, first, last) = (r.u16()?, r.u16()?, r.u16()?);
                    // The last row or column of the newer sheets.
                    let last = match (kind, last) {
                        (0x001B, 255) => 16_383,
                        (0x001A, 65_535) => 1_048_575,
                        _ => last.into(),
                    };
                    let wide = Wide::default()
                        .u32(at.into())
                        .u32(first.into())
                        .u32(last)
                        .u32(1)
                        .u32(0);
                    sheet_end(&mut self.xml, 396, &mut wide.bytes())?;
                }
            }
            _ => {}
        }
        Some(())
    }

    fn link(&mut self, range: Range, r: &mut Bytes) -> Option<()> {
        let Address {
            target,
            location,
            display,
        } = Address::read(r)?;
        let mut out = attr("ref", range_of(range));
        if let Some(target) = target.filter(|t| !t.is_empty()) {
            let id = format!("link{}", self.links.len() + 1);
            let _ = write!(
                self.relations,
                r#"<Relationship Id="{id}" Type="{OFFICE}hyperlink" Target="{}" TargetMode="External"/>"#,
                escape(&target)
            );
            out += &attr("r:id", id);
        }
        for (name, text) in [("location", location), ("display", display)] {
            if let Some(text) = text {
                let text = text_value(&text).replace('\n', "&#10;");
                let _ = write!(out, r#" {name}="{text}""#);
            }
        }
        self.links.push((range, out));
        Some(())
    }

    // Conditional formats.

    /// The rules `id` names; the last of them without one.
    fn rules_of(&mut self, id: Option<u16>) -> Option<&mut Rules> {
        match id {
            Some(id) => self.rules.get_mut(*self.rule_ids.get(&id)?),
            None => self.rules.last_mut(),
        }
    }

    fn rule(&mut self, book: &mut Converter, r: &mut Bytes) -> Option<()> {
        let at = top_left(&self.rules.last()?.ranges);
        let kind = r.u8()?;
        let comparison = r.u8()?;
        let sizes = [r.u16()?, r.u16()?];
        let look = book.look(r, None)?;
        let mut formulas = Vec::new();
        for size in sizes.into_iter().filter(|s| *s != 0) {
            formulas.push(book.formula(r.take(size.into())?, &[], at)?);
        }
        self.rules.last_mut()?.rules.push(Rule {
            kind: kind.into(),
            template: u32::from(kind == 2),
            look: Some(look),
            param: comparison.into(),
            formulas,
            // Nothing before Excel 2007 went on after a rule that held.
            stop: true,
            ..Rule::default()
        });
        Some(())
    }

    /// What is newer about a rule: its order, its kind and its look.
    fn extend_rule(&mut self, book: &mut Converter, id: u16, r: &mut Bytes) -> Option<()> {
        let index = usize::from(r.u16()?);
        r.u8()?;
        let template = u32::from(r.u8()?);
        let priority = u32::from(r.u16()?);
        let flags = r.u8()?;
        let has_look = r.u8()? != 0;
        let look = if has_look { book.newer_look(r)? } else { None };
        r.u8()?;
        let mut params = Bytes(r.take(16)?);
        let rule = self.rules_of(Some(id))?.rules.get_mut(index)?;
        rule.priority = priority;
        rule.stop = flags & 2 != 0;
        rule.look = look.or(rule.look);
        if rule.kind == 2 {
            rule.template = template;
        }
        refine(rule, &mut params)
    }

    fn newer_rule(&mut self, book: &mut Converter, r: &mut Bytes) -> Option<()> {
        r.take(12)?;
        let owner = self.next_for;
        let at = top_left(&self.rules_of(owner)?.ranges);
        let kind = r.u8()?;
        let comparison = r.u8()?;
        let sizes = [r.u16()?, r.u16()?];
        let look = book.newer_look(r)?;
        let mut formulas = Vec::new();
        for size in sizes.into_iter().filter(|s| *s != 0) {
            formulas.push(book.formula(r.take(size.into())?, &[], at)?);
        }
        let size = r.u16()?;
        r.take(size.into())?;
        let flags = r.u8()?;
        let priority = r.u16()?;
        let template = r.u16()?;
        let size = r.u8()?;
        let mut params = Bytes(r.take(size.into())?);
        let mut rule = Rule {
            kind: kind.into(),
            template: template.into(),
            look,
            priority: priority.into(),
            param: comparison.into(),
            stop: flags & 2 != 0,
            formulas,
            ..Rule::default()
        };
        match kind {
            3 => {
                r.take(3)?;
                let count = r.u8()?;
                r.take(2)?;
                let mut places = String::new();
                for _ in 0..count {
                    places += &Place::read(book, r, at)?.xml();
                    r.f64()?;
                }
                let mut colors = String::new();
                for _ in 0..count {
                    r.f64()?;
                    colors += &newer_color(r)?.xml("color");
                }
                rule.inner = format!("<colorScale>{places}{colors}</colorScale>");
            }
            4 => {
                r.take(3)?;
                let flags = r.u8()?;
                let (min, max) = (r.u8()?, r.u8()?);
                let color = newer_color(r)?.xml("color");
                let places = [Place::read(book, r, at)?, Place::read(book, r, at)?];
                let hidden = if flags & 2 != 0 {
                    attr("showValue", 0)
                } else {
                    String::new()
                };
                let [from, to] = &places;
                rule.inner = format!(
                    "<dataBar{hidden}>{}{}{color}</dataBar>",
                    from.xml(),
                    to.xml()
                );
                // The lengths, and that a bar starts at the cell's edge
                // whatever its sign, are said where newer bars say it.
                // Each bar says again which cells it is for.
                let ranges = ranges_of(&self.rules_of(owner)?.ranges);
                book.refs.use_room(ranges.len())?;
                self.bars += 1;
                let id = format!("{{00000000-0000-0000-0000-{:012}}}", self.bars);
                let _ = write!(
                    self.newer_bars,
                    r#"<x14:conditionalFormatting xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><x14:cfRule type="dataBar" id="{id}"><x14:dataBar minLength="{min}" maxLength="{max}"{hidden} negativeBarColorSameAsPositive="1" axisPosition="none">{}{}</x14:dataBar></x14:cfRule><xm:sqref>{ranges}</xm:sqref></x14:conditionalFormatting>"#,
                    from.extended_xml(),
                    to.extended_xml(),
                );
                rule.id = Some(id);
            }
            5 => {
                r.take(3)?;
                refine(&mut rule, r)?;
            }
            6 => {
                r.take(3)?;
                let count = r.u8()?;
                let set = r.u8()?;
                let flags = r.u8()?;
                let mut out = String::from("<iconSet");
                if set != 3 {
                    out += &attr("iconSet", icon_set_name(set.into())?);
                }
                if flags & 1 != 0 {
                    out += &attr("showValue", 0);
                }
                out += &flag("reverse", flags & 4 != 0);
                out.push('>');
                for _ in 0..count {
                    let mut place = Place::read(book, r, at)?;
                    place.reached = r.u8()? != 0;
                    r.u32()?;
                    out += &place.xml();
                }
                rule.inner = out + "</iconSet>";
            }
            _ => refine(&mut rule, &mut params)?,
        }
        self.rules_of(owner)?.rules.push(rule);
        Some(())
    }

    fn validation(&mut self, book: &mut Converter, r: &mut Bytes) -> Option<String> {
        let flags = r.u32()?;
        // No text is one character of nothing.
        let mut said = || text(r).map(|t| Some(t).filter(|t| t != "\0" && !t.is_empty()));
        let texts = [said()?, said()?, said()?, said()?];
        let mut formulas = [Vec::new(), Vec::new()];
        for tokens in &mut formulas {
            let size = r.u16()?;
            r.u16()?;
            *tokens = r.take(size.into())?.to_vec();
        }
        let ranges = read_ranges(r)?;
        let at = top_left(&ranges);
        let formulas = formulas.map(|tokens| {
            let text = (!tokens.is_empty())
                .then(|| book.formula(&tokens, &[], at))
                .flatten()?;
            // The items of a list typed in have nothing between them.
            Some(if flags & 0x80 != 0 {
                text.replace('\0', ",")
            } else {
                text
            })
        });
        let [prompt_title, error_title, prompt, error] = texts;
        Some(
            Validation {
                flags,
                ranges: ranges_of(&ranges),
                error_title,
                error,
                prompt_title,
                prompt,
                formulas,
            }
            .xml(),
        )
    }

    /// A range a protected sheet lets edit, or cells spared a check.
    fn feature(&mut self, r: &mut Bytes) -> Option<()> {
        r.take(12)?;
        let kind = r.u16()?;
        r.take(5)?;
        let count = r.u16()?;
        r.take(6)?;
        let ranges: Option<Vec<Range>> = (0..count).map(|_| read_range(r)).collect();
        let mut out = attr("sqref", ranges_of(&ranges?));
        match kind {
            2 => {
                r.u32()?;
                let password = r.u32()?;
                let name = text(r)?;
                let _ = write!(out, r#" name="{}""#, text_value(&name));
                if password != 0 {
                    out += &attr("password", format!("{password:04X}"));
                }
                let _ = write!(self.xml.editable, "<protectedRange{out}/>");
            }
            3 => {
                let flags = r.u32()?;
                for (bit, name) in IGNORED.iter().enumerate() {
                    out += &flag(name, flags >> bit & 1 != 0);
                }
                let _ = write!(self.xml.ignored, "<ignoredError{out}/>");
            }
            _ => {}
        }
        Some(())
    }

    // Filters.

    /// The place of the table `id`, which is among the last ones: what is
    /// said of a table follows it.
    fn table(&self, id: u32) -> Option<usize> {
        let place = self.tables.len().checked_sub(1)?;
        (self.tables[place].id() == Some(id)).then_some(place)
    }

    fn newer_filter(&mut self, book: &mut Converter, r: &mut Bytes) -> Option<()> {
        r.take(12)?;
        let index = r.u16()?;
        let hidden = r.u32()? != 0;
        let (by, dynamic) = (r.u32()?, r.u32()?);
        let count = r.u32()?.saturating_add(r.u32()?);
        r.take(6)?;
        self.continued = Continued::Nothing;
        let table = match r.u32()? {
            u32::MAX => None,
            id => Some(self.table(id)?),
        };
        r.take(16)?;
        let mut column = FilterColumn {
            hidden,
            ..FilterColumn::default()
        };
        let new = Wide::default;
        match by {
            1 | 2 => {
                let look = book.read_look_and_more(r)?;
                book.out.conditional.push(look);
                let look = book.out.conditional.len() as u32 - 1;
                column
                    .records
                    .push((168, new().u32(look).u32(u32::from(by == 1)).0));
            }
            3 => {
                let (set, icon) = (r.u32()?, r.u32()?);
                column.records.push((169, new().u32(set).u32(icon).0));
            }
            _ if dynamic != 0 => {
                column
                    .records
                    .push((171, new().u32(dynamic).u8(0).f64(0.).f64(0.).0));
            }
            _ if count > 0 => {
                column.listed = true;
                column.records.push((165, new().u32(0).0));
            }
            _ => return None,
        }
        self.columns_of(table).insert(index, column);
        self.continued = Continued::Column(table, index);
        Some(())
    }

    /// What the columns of the sheet's filter or of a table's are filtered
    /// by.
    fn columns_of(&mut self, table: Option<usize>) -> &mut BTreeMap<u16, FilterColumn> {
        match table {
            Some(place) => &mut self.tables[place].filters,
            None => &mut self.filter_columns,
        }
    }

    /// One more value of the newer filter before.
    fn criterion(&mut self, r: &mut Bytes) -> Option<()> {
        r.take(12)?;
        let Continued::Column(table, index) = self.continued else {
            return None;
        };
        let column = self.columns_of(table).get_mut(&index)?;
        if r.0.len() == 24 && column.listed && r.0[0] != 6 {
            // A date and how much of it counts.
            column.records.push((175, r.0.to_vec()));
            return Some(());
        }
        let condition = Condition::read(r)?;
        if let Some((171, data)) = column.records.last_mut() {
            // What the average is, or the first day.
            let from = if data[5..13] == [0; 8] { 5 } else { 13 };
            data[from..from + 8].copy_from_slice(&condition.number()?.to_le_bytes());
        } else if column.listed {
            if condition.kind == 0xC {
                column.records.first_mut()?.1 = Wide::default().u32(1).0;
                return Some(());
            }
            let text = match condition.kind {
                6 => Some(r.chars(usize::from(condition.data[0]))?),
                _ => None,
            };
            let value = condition.shown(text.as_deref())?;
            column.records.push((167, Wide::default().text(&value).0));
        }
        Some(())
    }

    // Notes.

    /// The cell a box shows the text of, by the record of its text.
    fn text_link(&self, book: &mut Converter, data: &[u8]) -> Option<String> {
        let mut r = Bytes(data);
        r.take(16)?;
        if r.u16()? == 0 {
            return None;
        }
        let size = usize::from(r.u16()?);
        r.take(4)?;
        book.formula(r.take(size)?, &[], (0, 0))
    }

    /// Its pictures and shapes, and the boxes of its notes.
    /// The shapes of the legacy drawing are numbered from `first` on.
    fn drawing(&mut self, book: &mut Converter, looks: &Looks, stream: &[u8], first: u32) -> Made {
        let mut art = std::mem::take(&mut self.art);
        if art.objects.is_empty() {
            return Made::default();
        }
        let characters = f64::from(self.characters.min(255)) * 7. + 5.;
        let usual = match self.wide {
            Some(wide) => (f64::from(wide) / 256. * 7.).round(),
            None => (characters / 8.).ceil() * 8.,
        };
        let mut widths = vec![usual; 256];
        for &(first, last, width) in &self.widths {
            for column in first..=last.min(255) {
                widths[column as usize] = width;
            }
        }
        let pixels = |twips: u16| (f64::from(twips) / 15.).round();
        let mut heights = vec![pixels(self.default_height); 65_536];
        for (row, look) in &self.rows {
            if let Some(height) = heights.get_mut(*row as usize) {
                *height = if look.hidden { 0. } else { pixels(look.height) };
            }
        }
        let starts = |sizes: Vec<f64>| {
            let mut at = 0.;
            let ends = sizes.into_iter().map(|size| {
                at += size;
                at
            });
            [0.].into_iter().chain(ends).collect()
        };
        let cells = Cells {
            lefts: starts(widths),
            tops: starts(heights),
        };
        let mut lost = Vec::new();
        let (places, streams): (Vec<usize>, Vec<&[u8]>) = charts_in(stream).into_iter().unzip();
        let charts = self.charts(book, looks, &streams, &mut lost);
        for (place, chart) in places.into_iter().zip(charts) {
            if let Some(chart) = chart {
                art.charts.insert(place, chart);
            }
        }
        let made = art.make(&mut Making {
            images: &mut book.images,
            fonts: &book.fonts,
            palette: &looks.palette,
            theme: &looks.theme,
            cells,
            first,
            lost: &mut |what| {
                if !lost.contains(&what) {
                    lost.push(what);
                }
            },
        });
        for what in lost {
            book.lose(what);
        }
        made
    }

    /// The notes' part and the shapes of their boxes, which are numbered
    /// from `first` on; `None` without any.
    fn comments(
        &self,
        fonts: &[Font],
        boxes: &HashMap<u16, NoteBox>,
        first: u32,
    ) -> Option<(String, String)> {
        if self.notes.is_empty() {
            return None;
        }
        let mut notes: Vec<&Note> = self.notes.iter().collect();
        notes.sort_by_key(|n| (n.row, n.col));
        let mut authors: Vec<&str> = Vec::new();
        let mut places: HashMap<&str, usize> = HashMap::new();
        let mut list = String::new();
        let mut shapes = String::new();
        // A text is one note's: many could name the same.
        let mut read = HashSet::new();
        for (i, note) in notes.into_iter().enumerate() {
            let author = *places.entry(&note.author).or_insert_with(|| {
                authors.push(&note.author);
                authors.len() - 1
            });
            let (row, col) = (u32::from(note.row), u32::from(note.col));
            let text = self
                .object_texts
                .get(&note.object)
                .filter(|_| read.insert(note.object));
            let _ = write!(
                list,
                r#"<comment ref="{}" authorId="{author}"><text>{}</text></comment>"#,
                range_text(row, row, col, col),
                text.map(|t| t.xml(fonts)).unwrap_or_default()
            );
            let place = boxes.get(&note.object);
            let anchor = place.map(|(corners, _)| self.anchor(*corners));
            let color = place.and_then(|(_, color)| color.as_deref());
            let color = color.map_or_else(|| "#ffffe1".to_owned(), |c| format!("#{c}"));
            let _ = write!(
                shapes,
                r##"<v:shape id="_x0000_s{}" type="#_x0000_t202" style="position:absolute;visibility:{}" fillcolor="{color}" o:insetmode="auto"><v:fill color2="{color}"/><v:shadow color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"/><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{col}</x:Column>{}</x:ClientData></v:shape>"##,
                first as usize + i,
                if note.shown { "visible" } else { "hidden" },
                anchor.unwrap_or_else(|| format!(
                    "{}, 15, {}, 10, {}, 15, {}, 4",
                    col + 1,
                    row.saturating_sub(1),
                    col + 3,
                    row.saturating_sub(1) + 4
                )),
                if note.shown { "<x:Visible/>" } else { "" },
            );
        }
        let authors: String = authors
            .iter()
            .map(|a| format!("<author>{}</author>", text_value(a)))
            .collect();
        Some((
            format!(
                "{DECLARATION}<comments {MAIN}><authors>{authors}</authors><commentList>{list}</commentList></comments>"
            ),
            format!(
                r#"<v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>{shapes}"#
            ),
        ))
    }

    /// A box's corners in columns, rows and pixels. The record has parts
    /// of a column's width and of a row's height.
    fn anchor(&self, corners: [u16; 8]) -> String {
        let width = f64::from(self.wide.unwrap_or(8 * 256 + 182)) / 256. * 7.;
        let height = f64::from(self.default_height) / 15.;
        let out: Vec<String> = corners
            .iter()
            .enumerate()
            .map(|(i, &v)| match i % 4 {
                1 => (f64::from(v) / 1024. * width).round().to_string(),
                3 => (f64::from(v) / 256. * height).round().to_string(),
                _ => v.to_string(),
            })
            .collect();
        out.join(", ")
    }

    // Writing.

    fn write(&mut self) {
        let new = Wide::default;
        let xml = &mut self.xml;
        let wide = new()
            .u16(self.properties)
            .u8(self.filtered.into())
            .color(self.color)
            .u32(0)
            .u32(0)
            .text_or_none(self.code.as_deref());
        xml.properties = sheet_properties(&mut wide.bytes()).unwrap_or_default();

        let (window, color, [breaks, normal]) = self.window.unwrap_or(([0x6B6, 0, 0], 64, [0, 0]));
        let bit = |n: u16| window[0] >> n & 1;
        let (layout, layout_flags) = self.layout.unwrap_or((0, 0));
        let in_layout = layout_flags & 1 != 0;
        // The settings in .xlsb's order.
        let flags = bit(0) << 1
            | bit(1) << 2
            | bit(2) << 3
            | bit(4) << 4
            | bit(6) << 5
            | bit(9) << 6
            | (layout_flags >> 1 & 1) << 7
            | bit(7) << 8
            | bit(5) << 9
            | (layout_flags >> 2 & 1) << 10;
        let flags = if self.layout.is_none() {
            flags | 0x80
        } else {
            flags
        };
        let in_breaks = bit(11) != 0;
        let kind = if in_layout { 2 } else { u32::from(in_breaks) };
        let wide = new()
            .u16(flags)
            .u32(kind)
            .u32(window[1].into())
            .u32(window[2].into())
            .u8(color as u8)
            .u8(0)
            .u16(0)
            .u16(self.zoom.unwrap_or(100))
            .u16(normal)
            .u16(breaks)
            .u16(layout)
            .u32(0);
        if let Some(mut view) = View::read(&mut wide.bytes()) {
            view.pane = std::mem::take(&mut self.pane);
            view.selections = std::mem::take(&mut self.selections);
            xml.views = view.xml();
        }

        let wide = new()
            .u32(self.wide.map_or(u32::MAX, u32::from))
            .u16(self.characters)
            .u16(self.default_height)
            .u16(self.height_flags)
            .u8(self.levels[0])
            .u8(self.levels[1]);
        xml.format = sheet_format(&mut wide.bytes()).unwrap_or_default();

        // The rows with their cells; a cell's row may have no record.
        let cells = std::mem::take(&mut self.cells);
        for &(row, _) in cells.keys() {
            self.rows.entry(row).or_insert(RowLook {
                row,
                height: self.default_height,
                ..RowLook::default()
            });
        }
        let mut cells = cells.into_iter().peekable();
        for (row, look) in &self.rows {
            xml.rows += &look.open(self.default_height);
            while let Some((_, cell)) = cells.next_if(|((r, _), _)| r == row) {
                xml.rows += &cell;
            }
            xml.rows += "</row>";
        }

        if self.protected[0] {
            let allowed = self.allowed.unwrap_or(0x4400);
            let mut wide = new()
                .u32(1)
                .u32((!self.protected[1]).into())
                .u32((!self.protected[2]).into());
            for bit in 2..15 {
                wide = wide.u32(allowed >> bit & 1);
            }
            if let Some(Some(mut out)) = sheet_protection(&mut wide.bytes()) {
                if self.password != 0 {
                    out += &attr("password", format!("{:04X}", self.password));
                }
                xml.protection = format!("<sheetProtection{out}/>");
            }
        }

        for (_, link) in &self.links {
            let _ = write!(xml.links, "<hyperlink{link}/>");
        }

        if let Some(mut filter) = self.filter.take() {
            put_filter(&mut filter, std::mem::take(&mut self.filter_columns));
            xml.filter = filter.xml();
        }

        // Rules without an order of their own go by their places.
        let mut last = self
            .rules
            .iter()
            .flat_map(|r| &r.rules)
            .map(|r| r.priority)
            .max();
        let last = last.get_or_insert(0);
        let of_pivots: HashSet<u32> = (self.pivots.iter())
            .flat_map(|table| table.rules.iter().copied())
            .collect();
        for group in &mut self.rules {
            let of_pivot = group.rules.iter().any(|r| of_pivots.contains(&r.priority));
            let pivot = flag("pivot", of_pivot);
            let mut rules = String::new();
            for rule in &mut group.rules {
                if rule.priority == 0 {
                    *last += 1;
                    rule.priority = *last;
                }
                rules += &rule.xml().unwrap_or_default();
            }
            if !rules.is_empty() {
                let ranges = attr("sqref", ranges_of(&group.ranges));
                let _ = write!(
                    xml.conditional,
                    "<conditionalFormatting{pivot}{ranges}>{rules}</conditionalFormatting>"
                );
            }
        }

        if !self.newer_bars.is_empty() {
            xml.extensions = format!(
                r#"<ext uri="{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:conditionalFormattings>{}</x14:conditionalFormattings></ext>"#,
                self.newer_bars
            );
        }

        // The page.
        let mut wide = new();
        for margin in self.margins {
            wide = wide.f64(margin);
        }
        let _ = sheet_end(xml, 476, &mut wide.bytes());
        let _ = sheet_end(xml, 477, &mut new().u16(self.print).bytes());
        if let Some(wide) = self
            .page
            .as_deref()
            .and_then(|data| page(data, !self.printer.is_empty()))
        {
            let _ = sheet_end(xml, 478, &mut wide.bytes());
        }
        if self.texts.iter().any(Option::is_some) || self.header_flags.is_some_and(|f| f != 12) {
            let mut wide = new().u16(self.header_flags.unwrap_or(12));
            for text in &self.texts {
                wide = wide.text_or_none(text.as_deref());
            }
            let _ = sheet_end(xml, 479, &mut wide.bytes());
        }
    }
}

/// A formula's cell whose further records may still come.
struct Open {
    at: (u32, u32),
    style: u32,
    value: Value,
    formula: Option<CellFormula>,
    /// The cell that holds the formula.
    shared: Option<(u32, u32)>,
}

/// The page's settings as .xlsb has them; `printer` when the file has the
/// printer's own too.
fn page(data: &[u8], printer: bool) -> Option<Wide> {
    let mut r = Bytes(data);
    let (paper, scale, first) = (r.u16()?, r.u16()?, r.i16()?);
    let (wide, tall) = (r.u16()?, r.u16()?);
    let flags = r.u16()?;
    r.take(20)?;
    let copies = r.u16()?;
    // Set when the paper, scale, copies and direction are the printer's.
    let known = flags & 4 == 0;
    let bit = |n: u16| flags >> n & 1;
    let bits = bit(0)
        | (1 - bit(1)) << 1
        | bit(3) << 3
        | bit(4) << 4
        | bit(5) << 5
        | (bit(6) | u16::from(!known)) << 6
        | bit(7) << 7
        | bit(9) << 8
        | (flags >> 10 & 3) << 9;
    let usual = |value: u16, usual: u32| if known { value.into() } else { usual };
    Some(
        Wide::default()
            .u32(usual(paper, 1))
            .u32(usual(scale, 100))
            .u32(0)
            .u32(0)
            .u32(usual(copies, 1))
            .u32(i32::from(first) as u32)
            .u32(wide.into())
            .u32(tall.into())
            .u16(bits)
            .text_or_none(printer.then_some(PRINTER)),
    )
}

/// Reads what the kind of a rule needs to know, and leaves out the
/// formulas that say the same to an older Excel.
fn refine(rule: &mut Rule, params: &mut Bytes) -> Option<()> {
    match rule.template {
        5 => {
            let flags = params.u8()?;
            rule.kind = 5;
            rule.bottom = flags & 1 == 0;
            rule.percent = flags & 2 != 0;
            rule.param = params.u16()?.into();
            rule.formulas.clear();
        }
        7 | 27 => rule.formulas.clear(),
        8 => {
            rule.param = params.u16()?.into();
            // The text is only in the formula.
            let formula = rule.formulas.first()?;
            match formula.split('"').nth(1) {
                Some(text) => rule.text = Some(text.to_owned()),
                None => rule.template = 1,
            }
        }
        25 | 26 | 29 | 30 => {
            rule.param = params.u16()?.into();
            rule.formulas.clear();
        }
        _ => {}
    }
    Some(())
}

/// A place on a scale, a bar or among icons.
struct Place {
    kind: &'static str,
    value: Option<String>,
    /// A value as large as it is there.
    reached: bool,
}

impl Place {
    fn read(book: &mut Converter, r: &mut Bytes, at: (u32, u32)) -> Option<Self> {
        let number_of_kind = r.u8()?;
        let size = r.u16()?;
        let tokens = r.take(size.into())?;
        let kind = match number_of_kind {
            1 => "num",
            2 => "min",
            3 => "max",
            4 => "percent",
            5 => "percentile",
            _ => "formula",
        };
        let value = if size > 0 {
            // References to the sheet itself name it, as nowhere else.
            let text = book.formula(tokens, &[], at)?;
            Some(text.replace(&book.here, ""))
        } else if matches!(number_of_kind, 2 | 3) {
            None
        } else {
            Some(number(r.f64()?))
        };
        Some(Self {
            kind,
            value,
            reached: true,
        })
    }

    fn xml(&self) -> String {
        let mut out = format!(r#"<cfvo type="{}""#, self.kind);
        if let Some(value) = &self.value {
            let _ = write!(out, r#" val="{}""#, text_value(value));
        }
        if !self.reached {
            out += &attr("gte", 0);
        }
        out + "/>"
    }

    fn extended_xml(&self) -> String {
        let value = self.value.as_deref().map_or(String::new(), |value| {
            format!("<xm:f>{}</xm:f>", text_value(value))
        });
        format!(r#"<x14:cfvo type="{}">{value}</x14:cfvo>"#, self.kind)
    }
}

/// What a filter compares with.
struct Condition {
    kind: u8,
    sign: u8,
    data: [u8; 8],
}

impl Condition {
    fn read(r: &mut Bytes) -> Option<Self> {
        Some(Self {
            kind: r.u8()?,
            sign: r.u8()?,
            data: r.take(8)?.try_into().ok()?,
        })
    }

    fn number(&self) -> Option<f64> {
        match self.kind {
            2 => Some(rk(Bytes(&self.data).u32()?)),
            4 => Some(f64::from_le_bytes(self.data)),
            _ => None,
        }
    }

    /// The value as a list of values to show has it.
    fn shown(&self, text: Option<&str>) -> Option<String> {
        match self.kind {
            2 | 4 => self.number().map(number),
            6 => text.map(str::to_owned),
            8 if self.data[1] != 0 => error_name(self.data[0]).map(str::to_owned),
            8 => Some(if self.data[0] != 0 { "TRUE" } else { "FALSE" }.into()),
            _ => None,
        }
    }

    /// The condition as .xlsb's record.
    fn wide(&self, text: Option<&str>) -> Vec<u8> {
        let (kind, sign) = match self.kind {
            2 => (4, self.sign),
            // Cells that are blank, and those that are not.
            0xC => (0xC, 2),
            0xE => (0xE, 5),
            kind => (kind, self.sign),
        };
        let mut out = Wide::default().u8(kind).u8(sign);
        out = match self.number() {
            Some(value) => out.f64(value),
            None => {
                out.0.extend(self.data);
                out
            }
        };
        match text {
            Some(text) => out.text(text).0,
            None => out.0,
        }
    }
}

/// Where a hyperlink leads.
#[derive(Default)]
struct Address {
    target: Option<String>,
    /// The place in it.
    location: Option<String>,
    /// The text that stands for it.
    display: Option<String>,
}

impl Address {
    fn read(r: &mut Bytes) -> Option<Self> {
        const URL: [u8; 16] = [
            0xE0, 0xC9, 0xEA, 0x79, 0xF9, 0xBA, 0xCE, 0x11, 0x8C, 0x82, 0, 0xAA, 0, 0x4B, 0xA9,
            0x0B,
        ];
        const FILE: [u8; 16] = [3, 3, 0, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
        r.take(20)?;
        let flags = r.u32()?;
        let text = |r: &mut Bytes| -> Option<String> {
            let count = r.u32()? as usize;
            Some(r.utf16(count)?.trim_end_matches('\0').to_owned())
        };
        let display = if flags & 0x10 != 0 {
            Some(text(r)?)
        } else {
            None
        };
        if flags & 0x80 != 0 {
            text(r)?;
        }
        let mut target = None;
        if flags & 0x101 == 0x101 {
            target = Some(text(r)?);
        } else if flags & 1 != 0 {
            let kind = r.take(16)?;
            if kind == URL {
                let size = r.u32()? as usize;
                let bytes = r.take(size)?;
                let url = Bytes(bytes).utf16(size / 2)?;
                target = url.split('\0').next().map(str::to_owned);
            } else if kind == FILE {
                // More folders up than a path can have go nowhere.
                let up = r.u16().filter(|up| *up <= 255)?;
                let size = r.u32()? as usize;
                let short = r.take(size)?;
                r.take(24)?;
                let mut path = if r.u32()? > 0 {
                    let size = r.u32()? as usize;
                    r.u16()?;
                    r.utf16(size / 2)?
                } else {
                    short.iter().map(|&b| char::from(b)).collect()
                };
                path = path.trim_end_matches('\0').to_owned();
                // A path from the root is one of a file; the others count
                // from the workbook's folder.
                let rooted = path.starts_with("\\\\") || path.get(1..2) == Some(":");
                target = Some(if rooted {
                    format!("file:///{path}")
                } else {
                    "../".repeat(up.into()) + &path.replace('\\', "/")
                });
            }
        }
        let location = if flags & 8 != 0 { Some(text(r)?) } else { None };
        Some(Self {
            target,
            location,
            display,
        })
    }
}

/// How many numbers of shapes are in a block.
const SHAPES: u32 = 1024;

/// A sheet's legacy drawing of `shapes`, which claims the blocks of numbers
/// `blocks`.
fn legacy_drawing(blocks: &str, shapes: &str) -> String {
    format!(
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="{blocks}"/></o:shapelayout>{shapes}</xml>"#
    )
}

/// The part `kind` of an object's record, if it has one.
fn holds(record: &[u8], kind: u16) -> Option<&[u8]> {
    let mut r = Bytes(record);
    while let (Some(found), Some(size)) = (r.u16(), r.u16()) {
        let data = r.take(size.into());
        if found == kind {
            return Some(data.unwrap_or_default());
        }
        if found == 0 || data.is_none() {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut out = Wide::default().u16(kind).u16(data.len() as u16).0;
        out.extend(data);
        out
    }

    /// Characters of one byte after what says so.
    fn narrow(s: &str) -> Vec<u8> {
        [&[0], s.as_bytes()].concat()
    }

    /// A stream with the records `globals`, a tab for each of `starts`,
    /// and `sheet` after it; a start counts from the sheet's.
    fn stream(globals: &[u8], starts: &[u32], sheet: &[u8]) -> Vec<u8> {
        let begin = record(BEGIN, &[0, 6, 5, 0]);
        let end = record(END, &[]);
        let tab = |at: u32| {
            let head = Wide::default().u32(at).u8(0).u8(0).u8(1).0;
            record(0x0085, &[head, narrow("S")].concat())
        };
        let size = begin.len() + globals.len() + tab(0).len() * starts.len() + end.len();
        let tabs: Vec<u8> = starts
            .iter()
            .flat_map(|at| tab(at.saturating_add(size as u32)))
            .collect();
        [&begin[..], globals, &tabs, &end, sheet].concat()
    }

    fn parts(stream: &[u8]) -> HashMap<String, String> {
        let mut converter = Converter::default();
        converter.workbook(stream);
        let package = converter.finish(stream, Beside::default()).unwrap().bytes;
        let mut zip = zip::ZipArchive::new(Cursor::new(package)).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index(i).unwrap();
                let mut xml = String::new();
                entry.read_to_string(&mut xml).unwrap();
                (entry.name().unwrap().into_owned(), xml)
            })
            .collect()
    }

    /// A sheet with a number in A1.
    fn sheet(number: f64) -> Vec<u8> {
        let cell = Wide::default().u16(0).u16(0).u16(0).f64(number).0;
        [
            record(BEGIN, &[0, 6, 16, 0]),
            record(0x0203, &cell),
            record(END, &[]),
        ]
        .concat()
    }

    /// The record that starts the table styles, cut short or there twice,
    /// leaves whole XML.
    #[test]
    fn a_damaged_start_of_table_styles_leaves_whole_xml() {
        let start = Wide::default().0;
        let head = [&start[..], &[0; 12], &[144, 0, 0, 0]].concat();
        let short = record(0x088E, &[&head[..], &[200, 0, 200, 0, 1, 0]].concat());
        let whole = record(0x088E, &[&head[..], &[0; 4]].concat());
        let style = record(
            0x088F,
            &[&[0; 12][..], &[6, 0, 0, 0, 0, 0, 1, 0, b'S', 0]].concat(),
        );
        for (globals, styles) in [
            ([&short[..], &style].concat(), 0),
            ([&whole[..], &style, &whole, &style].concat(), 1),
        ] {
            let parts = parts(&stream(&globals, &[0], &sheet(1.)));
            let xml = &parts["xl/styles.xml"];
            assert_eq!(xml.matches("</tableStyle>").count(), styles, "{xml}");
            assert_eq!(xml.matches("<tableStyle ").count(), styles, "{xml}");
            assert_eq!(
                xml.matches("<tableStyles").count(),
                xml.matches("<tableStyles>").count() + xml.matches("<tableStyles ").count(),
                "{xml}"
            );
        }
    }

    /// Excel refuses a file with an empty list of sheets' values.
    #[test]
    fn a_book_without_values_has_no_list_of_them() {
        let mut book = Book {
            sheets: vec!["A".to_owned()],
            ..Book::default()
        };
        assert!(!book.xml().contains("sheetDataSet"));
        book.values.insert(0, String::new());
        assert!(
            book.xml()
                .contains(r#"<sheetDataSet><sheetData sheetId="0"></sheetData></sheetDataSet>"#)
        );
    }

    #[test]
    fn what_a_sheet_loses_is_said() {
        for (kind, what) in [
            (0x01AD, "connections to outside data"),
            (0x0090, "the sorting a table or a sheet remembers"),
            (0x00AF, "scenarios"),
            (0x0050, "how sheets were consolidated"),
            (0x00E9, "the picture behind a sheet"),
            (0x0866, "pictures in headers and footers"),
            (0x0801, "what is published as web pages"),
            // A list to choose from, which is no arrow of a filter.
            (0x005D, "form controls"),
            // A link whose address is cut off.
            (0x01B8, "some hyperlinks"),
        ] {
            let sheet = [
                record(BEGIN, &[0, 6, 16, 0]),
                record(kind, &[0, 0, 0, 0, 0x14, 0, 0, 0, 0, 0]),
                record(END, &[]),
            ];
            let stream = stream(&[], &[0], &sheet.concat());
            let mut converter = Converter::default();
            converter.workbook(&stream);
            let lost = converter.finish(&stream, Beside::default()).unwrap().lost;
            assert_eq!(lost, [what]);
        }
    }

    #[test]
    fn what_a_workbook_loses_is_said() {
        let tab = |kind: u8| {
            let head = Wide::default().u32(9).u8(0).u8(kind).u8(1).0;
            (0x0085, [head, narrow("M")].concat())
        };
        let link = |target: &str| {
            let head = Wide::default().u16(0).u16(target.len() as u16).0;
            (0x01AE, [head, narrow(target)].concat())
        };
        for ((kind, data), what) in [
            (
                tab(1),
                &["macros of Excel 4, whose sheets are plain ones now,"][..],
            ),
            (tab(2), &["charts"]),
            (tab(6), &["macros"]),
            (link("Word\u{3}a.doc"), &["links to other programs"]),
            (link("\u{1}folder\u{3}a.xls"), &[]),
        ] {
            let stream = stream(&record(kind, &data), &[0], &sheet(1.));
            let mut converter = Converter::default();
            converter.workbook(&stream);
            let lost = converter.finish(&stream, Beside::default()).unwrap().lost;
            assert_eq!(lost, what);
        }
    }

    /// Thousands of tabs could name one sheet's records, and the book be
    /// thousands of times the file.
    #[test]
    fn no_record_is_read_for_two_tabs() {
        let sheets = [sheet(7.), sheet(8.)].concat();
        let second = sheet(7.).len() as u32;
        // In the file's order or not, twice the same, and past its end.
        let starts = [second, 0, 0, u32::MAX, second, 9];
        let parts = parts(&stream(&[], &starts, &sheets));
        let sheet = |n: usize| &parts[&format!("xl/worksheets/sheet{n}.xml")];
        assert!(sheet(1).contains(">8</v>"));
        // The sixth starts inside the second, which then ends there.
        for (n, cells) in [(2, 0), (3, 0), (4, 0), (5, 0)] {
            assert_eq!(sheet(n).matches("<c ").count(), cells, "{n}");
        }
        assert_eq!(
            parts
                .values()
                .map(|x| x.matches(">8</v>").count())
                .sum::<usize>(),
            1
        );
        let apart = super::tests::parts(&stream(&[], &[0, second], &sheets));
        assert!(apart["xl/worksheets/sheet1.xml"].contains(">7</v>"));
        assert!(apart["xl/worksheets/sheet2.xml"].contains(">8</v>"));
    }

    #[test]
    fn the_counts_of_a_newer_filter_may_be_any_numbers() {
        let data = Wide::default()
            .range([0; 4])
            .0
            .into_iter()
            .take(12)
            .chain(
                Wide::default()
                    .u16(3)
                    .u32(0)
                    .u32(0)
                    .u32(0)
                    .u32(u32::MAX)
                    .u32(u32::MAX)
                    .u32(0)
                    .u16(0)
                    .u32(u32::MAX)
                    .0,
            )
            .chain([0; 16])
            .collect::<Vec<u8>>();
        let mut sheet = Sheet::default();
        sheet
            .newer_filter(&mut Converter::default(), &mut Bytes(&data))
            .unwrap();
        assert!(sheet.filter_columns[&3].listed);
    }

    /// What the file may say again is written once.
    #[test]
    fn a_setting_said_again_is_one_attribute() {
        let name = [&[1, 0][..], &narrow("A")].concat();
        let globals = [
            record(0x0022, &[1, 0]),
            record(0x01BA, &name),
            record(0x0022, &[1, 0]),
            record(0x01BA, &name),
        ]
        .concat();
        let parts = parts(&stream(&globals, &[0], &sheet(1.)));
        let workbook = &parts["xl/workbook.xml"];
        assert_eq!(workbook.matches("date1904=").count(), 1);
        assert_eq!(workbook.matches("codeName=").count(), 1);
    }

    #[test]
    fn a_format_is_extended_once_and_a_code_out_of_all_proportion_is_left_out() {
        let font = [
            &[200, 0, 0, 0, 0xFF, 0x7F, 0x90, 1][..],
            &[0; 6],
            &[1],
            &narrow("F"),
        ]
        .concat();
        let mut format = vec![0; 20];
        // The second font, by the number it has.
        format[0] = 1;
        let extended = |red: u8| {
            let color = Wide::default().u16(2).u16(0).u8(red).u8(0).u8(0).u8(255).0;
            let property = [Wide::default().u16(13).u16(20).0, color, vec![0; 8]].concat();
            let head = [vec![0; 14], vec![0, 0, 0, 0, 1, 0]].concat();
            record(0x087D, &[head, property].concat())
        };
        let code = |id: u16, code: &str| {
            let head = Wide::default().u16(id).u16(code.len() as u16).0;
            record(0x041E, &[head, narrow(code)].concat())
        };
        let globals = [
            record(0x0031, &font),
            record(0x0031, &font),
            record(0x00E0, &format),
            extended(1),
            extended(2),
            extended(3),
            code(170, "0.0"),
            code(166, "0.0"),
            code(180, &"0".repeat(5000)),
        ]
        .concat();
        let stream = stream(&globals, &[0], &sheet(1.));
        let mut converter = Converter::default();
        converter.workbook(&stream);
        // The two in the file and one for the format.
        assert_eq!(converter.fonts.len(), 3);
        assert_eq!(converter.fonts[2].color, Color::Rgb([1, 0, 0]));
        assert_eq!(converter.code_ids["0.0"], 166);
        assert!(!converter.codes.contains_key(&180));
    }

    #[test]
    fn a_text_is_one_notes_and_a_tip_is_one() {
        let mut sheet = Sheet::default();
        let text = Rich {
            text: "said once".into(),
            runs: Vec::new(),
        };
        sheet.object_texts.insert(4, text);
        for row in 0..50 {
            sheet.notes.push(Note {
                row,
                col: 0,
                shown: false,
                object: 4,
                author: format!("A{}", row % 2),
            });
        }
        let (comments, _) = sheet.comments(&[], &HashMap::new(), 1025).unwrap();
        assert_eq!(comments.matches("said once").count(), 1);
        assert_eq!(comments.matches("<comment ").count(), 50);
        assert_eq!(comments.matches("<author>").count(), 2);

        sheet.links.push(([0; 4], String::new()));
        let tip = [vec![0; 10], vec![b'a', 0, 0, 0]].concat();
        for _ in 0..2 {
            let data = record(0x0800, &tip);
            let record = Records(&data).next().unwrap();
            sheet.record(&mut Converter::default(), 0, record).unwrap();
        }
        assert_eq!(sheet.links[0].1, r#" tooltip="a""#);
    }

    /// What Excel writes after every string that had a guide once is not
    /// one; characters in it are.
    #[test]
    fn a_string_with_a_phonetic_guide_is_noticed() {
        let string = |length: u16, guide: &[u8]| {
            let extra = [
                Wide::default().u16(1).u16(10).u32(0).u16(0).u16(length).0,
                guide.to_vec(),
            ]
            .concat();
            [
                Wide::default().u16(1).u8(4).u32(extra.len() as u32).0,
                b"a".to_vec(),
                extra,
            ]
            .concat()
        };
        for (length, guide, noticed) in [(0, &[][..], false), (2, &[1, 2, 3, 4], true)] {
            let data = string(length, guide);
            let mut pieces = Pieces::new(Record {
                kind: 0x00FC,
                data: &data[..13],
                more: vec![&data[13..]],
            });
            assert_eq!(pieces.rich().unwrap().text, "a");
            assert_eq!(pieces.phonetic, noticed);
            assert!(pieces.here().is_none(), "all of it was passed over");
        }
    }
}
