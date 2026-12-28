//! Worksheet cells read straight from the package, in one pass over each
//! sheet's XML as it inflates, with no grid or list of every cell built on
//! the way. Shared strings have their runs joined, phonetic guides left
//! out and `_xHHHH_` escapes decoded, with the runs and guides kept beside
//! the text for the book; shared formulas are expanded, and cells without
//! an `r` have the position they imply. In what the format leaves open
//! this follows the calamine crate, which read these cells before.
//!
//! The pass also notes what other readers need from `<sheetData>`: each
//! cell's style, the rows' heights and flags, and the worksheet as it is
//! without its cells, which is all the rest of loading reads.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::io::BufRead;

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, Writer};
use zcel_core::{
    CellError, CellInput, CellRange, CellRef, CellValue, RichText, RunFont, TextRun, VertAlign,
};

use crate::archive::Archive;
use crate::line_sizes::MAX_ROW_POINTS;
use crate::{cell_at, text_input};

/// The shared strings of a workbook.
#[derive(Debug, Default)]
pub(crate) struct SharedStrings {
    texts: Vec<String>,
    /// The typed input of each, made when first needed: most strings are
    /// shared by many cells.
    inputs: Vec<OnceCell<String>>,
    /// The runs of those written in runs, or with phonetic guides.
    rich: HashMap<usize, RichText>,
    /// Resolves the colours of runs, inline strings' included.
    palette: crate::styles::Palette,
    /// The part ends before the table does.
    pub cut: bool,
}

impl SharedStrings {
    fn new(texts: Vec<String>, rich: HashMap<usize, RichText>) -> Self {
        let inputs = texts.iter().map(|_| OnceCell::new()).collect();
        Self {
            texts,
            inputs,
            rich,
            cut: false,
            palette: crate::styles::Palette::default(),
        }
    }

    pub(crate) fn get(&self, index: usize) -> Option<&str> {
        self.texts.get(index).map(String::as_str)
    }

    /// The runs of string `index`, if it has any.
    pub(crate) fn rich(&self, index: usize) -> Option<&RichText> {
        self.rich.get(&index)
    }

    /// The input that types string `index` as text.
    fn input(&self, index: usize) -> Option<&str> {
        let text = self.texts.get(index)?;
        Some(self.inputs[index].get_or_init(|| text_input(text)))
    }
}

/// Reads the shared strings part, if there is one, with the colours of
/// their runs taken from the package's styles and theme.
pub(crate) fn read_shared_strings(archive: &Archive, part: &str) -> SharedStrings {
    let styles = archive.read_entry("xl/styles.xml").unwrap_or_default();
    let theme = archive.read_entry("xl/theme/theme1.xml");
    let palette = crate::styles::Palette::new(&styles, theme.as_deref());
    let mut strings = archive
        .stream(part, |source| read_strings(xml_reader(source), &palette))
        .unwrap_or_default();
    strings.palette = palette;
    strings
}

fn read_strings<R: BufRead>(
    mut reader: Reader<R>,
    palette: &crate::styles::Palette,
) -> SharedStrings {
    let mut buf = Vec::new();
    let mut texts = Vec::new();
    let mut rich = HashMap::new();
    // Whether an item ends before its end, and whether the table does.
    let (mut cut, mut ended) = (false, false);
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "si" => {
                let closing = e.name().as_ref().to_owned();
                let (text, runs) = read_string(&mut reader, &closing, palette, &mut cut);
                if cut {
                    break;
                }
                if let Some(runs) = runs {
                    rich.insert(texts.len(), runs);
                }
                texts.push(text);
            }
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "si" => {
                texts.push(String::new());
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "sst" => ended = true,
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "sst" => ended = true,
            Ok(Event::Eof) => break,
            Err(_) => {
                cut = true;
                break;
            }
            _ => {}
        }
    }
    SharedStrings {
        cut: cut || !ended,
        ..SharedStrings::new(texts, rich)
    }
}

fn xml_reader<R: BufRead>(source: R) -> Reader<R> {
    let mut reader = Reader::from_reader(source);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.check_comments = false;
    config.trim_text(false);
    reader
}

/// The text of a string item (`<si>` or `<is>`) whose start tag is named
/// `closing`, and its runs when it is written in runs or has phonetic
/// guides. Every `<t>` outside a phonetic guide counts, trimmed of ASCII
/// whitespace unless it keeps it with `xml:space="preserve"`.
fn read_string<R: BufRead>(
    reader: &mut Reader<R>,
    closing: &str,
    palette: &crate::styles::Palette,
    cut: &mut bool,
) -> (String, Option<RichText>) {
    let mut buf = Vec::new();
    let mut text: Option<String> = None;
    let mut rich = RichText::default();
    let mut any_runs = false;
    // The run being read, and whether its font is being read.
    let mut run: Option<TextRun> = None;
    let mut in_font = false;
    let finish = |text: Option<String>, rich: RichText, any_runs: bool| {
        let text = text.unwrap_or_default();
        let rich = (any_runs || !rich.phonetic.is_empty()).then(|| {
            let mut rich = rich;
            if rich.runs.is_empty() {
                rich.runs.push(TextRun {
                    text: text.clone(),
                    font: None,
                });
            }
            rich
        });
        (text, rich)
    };
    loop {
        buf.clear();
        let (start, empty) = match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => (e.into_owned(), false),
            Ok(Event::Empty(e)) => (e.into_owned(), true),
            Ok(Event::End(e)) => {
                if e.name().as_ref() == closing {
                    return finish(text, rich, any_runs);
                }
                match e.local_name().as_ref() {
                    "r" => rich.runs.extend(run.take()),
                    "rPr" => {
                        in_font = false;
                        // The scheme is in the family now, not in the text
                        // kept of the file.
                        if let Some(font) = run.as_mut().and_then(|r| r.font.as_mut()) {
                            font.file_extras = crate::rich::without_scheme(&font.file_extras);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            Ok(Event::Eof) | Err(_) => {
                *cut = true;
                return finish(text, rich, any_runs);
            }
            _ => continue,
        };
        let name = start.local_name().as_ref().to_owned();
        if in_font {
            if let Some(font) = run.as_mut().and_then(|r| r.font.as_mut()) {
                run_font_part(font, &name, &start, palette);
            }
            if !empty {
                skip(reader, &name, &mut Vec::new());
            }
            continue;
        }
        match name.as_str() {
            "r" => {
                any_runs = true;
                text.get_or_insert_with(String::new);
                if !empty {
                    run = Some(TextRun::default());
                }
            }
            "rPr" => {
                if let Some(r) = &mut run {
                    r.font = Some(RunFont::default());
                }
                in_font = !empty;
            }
            "rPh" | "phoneticPr" => {
                // Kept as written; the guide's text is not the cell's.
                let mut writer = Writer::new(Vec::new());
                let event = if empty {
                    Event::Empty(start.borrow())
                } else {
                    Event::Start(start.borrow())
                };
                let _ = writer.write_event(event);
                if !empty {
                    copy_until(reader, &name, &mut writer);
                }
                rich.phonetic
                    .push_str(&String::from_utf8(writer.into_inner()).unwrap_or_default());
            }
            "t" => {
                let preserve = attribute(&start, "xml:space").as_deref() == Some("preserve");
                let raw = if empty {
                    String::new()
                } else {
                    element_text(reader, "t", &mut Vec::new())
                };
                let value = if preserve {
                    unescape_excel(&raw).into_owned()
                } else {
                    unescape_excel(raw.trim_matches([' ', '\t', '\r', '\n'])).into_owned()
                };
                if let Some(r) = &mut run {
                    r.text.push_str(&value);
                }
                match &mut text {
                    Some(s) => s.push_str(&value),
                    None => text = Some(value),
                }
            }
            _ => {}
        }
    }
}

/// Takes in one element of a run's `<rPr>`.
fn run_font_part(
    font: &mut RunFont,
    name: &str,
    e: &BytesStart<'_>,
    palette: &crate::styles::Palette,
) {
    let a = crate::layout::attributes(e);
    let on = || a.get("val").is_none_or(|v| v != "0" && v != "false");
    match name {
        "b" => font.bold = on(),
        "i" => font.italic = on(),
        "strike" => font.strikethrough = on(),
        "u" => {
            // The accounting kinds are the run's underline, not something
            // kept as written: an underline changed here must not come
            // back as the file's.
            font.underline = match a.get("val").map(String::as_str) {
                None | Some("single") => zcel_core::Underline::Single,
                Some("double") => zcel_core::Underline::Double,
                Some("singleAccounting") => zcel_core::Underline::SingleAccounting,
                Some("doubleAccounting") => zcel_core::Underline::DoubleAccounting,
                _ => zcel_core::Underline::None,
            };
        }
        "vertAlign" => {
            font.vert_align = a
                .get("val")
                .and_then(|v| VertAlign::from_name(v))
                .unwrap_or_default();
        }
        "sz" => {
            font.size = a
                .get("val")
                .and_then(|v| v.parse::<f32>().ok())
                .map(zcel_core::FontSize::from_points);
        }
        "rFont" => {
            font.family = a.get("val").map(|v| zcel_core::FontFamily::named(v));
            name_by_scheme(font);
        }
        // Kept as written, and the family is the theme's font it names.
        "scheme" => {
            push_raw(font, e);
            name_by_scheme(font);
        }
        "color" => match palette.color(&a) {
            Some(c) if !a.contains_key("indexed") || a.len() == 1 => font.color = Some(c),
            _ => push_raw(font, e),
        },
        _ => push_raw(font, e),
    }
}

/// Makes a run's family the theme font its `<scheme>` names, once both
/// are read.
fn name_by_scheme(font: &mut RunFont) {
    let which = if font.file_extras.contains(r#"<scheme val="minor"/>"#) {
        zcel_core::ThemeFont::Minor
    } else if font.file_extras.contains(r#"<scheme val="major"/>"#) {
        zcel_core::ThemeFont::Major
    } else {
        return;
    };
    if let Some(family) = font.family {
        font.family = Some(zcel_core::FontFamily::themed(which, family.name()));
    }
}

/// Keeps an empty element of a run's font as written.
fn push_raw(font: &mut RunFont, e: &BytesStart<'_>) {
    let mut writer = Writer::new(Vec::new());
    let _ = writer.write_event(Event::Empty(e.borrow()));
    font.file_extras
        .push_str(&String::from_utf8(writer.into_inner()).unwrap_or_default());
}

/// Copies events up to the end of the element named `local` into `writer`.
fn copy_until<R: BufRead>(reader: &mut Reader<R>, local: &str, writer: &mut Writer<Vec<u8>>) {
    let mut buf = Vec::new();
    let mut depth = 0usize;
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => return,
            Ok(event) => {
                let done = match &event {
                    Event::Start(e) if e.local_name().as_ref() == local => {
                        depth += 1;
                        false
                    }
                    Event::End(e) if e.local_name().as_ref() == local => {
                        if depth == 0 {
                            true
                        } else {
                            depth -= 1;
                            false
                        }
                    }
                    _ => false,
                };
                let _ = writer.write_event(event);
                if done {
                    return;
                }
            }
        }
    }
}

/// The text inside the element whose start tag, with local name `local`,
/// was just read, with entities resolved and line ends normalized.
fn element_text<R: BufRead>(reader: &mut Reader<R>, local: &str, buf: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        buf.clear();
        match reader.read_event_into(buf) {
            Ok(Event::Text(t)) => out.push_str(&t.xml10_content()),
            Ok(Event::CData(t)) => out.push_str(&t.xml10_content()),
            Ok(Event::GeneralRef(r)) => push_reference(&mut out, &r),
            Ok(Event::End(e)) if e.local_name().as_ref() == local => return out,
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

pub(crate) fn push_reference(s: &mut String, r: &BytesRef<'_>) {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        s.push(c);
    } else if let Some(text) = quick_xml::escape::resolve_predefined_entity(&r.xml10_content()) {
        s.push_str(text);
    }
}

/// The raw value of the attribute named `key`.
fn attribute<'a>(e: &'a BytesStart<'_>, key: &str) -> Option<Cow<'a, str>> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.as_ref() == key)
        .map(|a| a.value)
}

/// Text with Excel's escapes decoded: `_x000D_` is a carriage return, the
/// four hex digits a UTF-16 unit (so a character outside the BMP is a
/// pair of them), and `_x005F_` escapes a literal underscore.
pub(crate) fn unescape_excel(text: &str) -> Cow<'_, str> {
    const LEN: usize = 7;
    let escape_at = |at: usize| -> Option<u16> {
        let bytes = text.as_bytes().get(at..at + LEN)?;
        if bytes[0] != b'_' || bytes[1] != b'x' || bytes[6] != b'_' {
            return None;
        }
        let hex = std::str::from_utf8(&bytes[2..6]).ok()?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u16::from_str_radix(hex, 16).ok()
    };
    let next_escape = |mut from: usize| -> Option<(usize, u16)> {
        while let Some(offset) = text[from..].find('_') {
            let at = from + offset;
            if let Some(unit) = escape_at(at) {
                return Some((at, unit));
            }
            from = at + 1;
        }
        None
    };
    let Some((mut at, mut unit)) = next_escape(0) else {
        return Cow::Borrowed(text);
    };
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    loop {
        out.push_str(&text[copied..at]);
        at += LEN;
        match unit {
            0xD800..=0xDBFF => match escape_at(at) {
                Some(low @ 0xDC00..=0xDFFF) => {
                    let c =
                        0x10000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
                    out.push(char::from_u32(c).unwrap_or(char::REPLACEMENT_CHARACTER));
                    at += LEN;
                }
                _ => out.push(char::REPLACEMENT_CHARACTER),
            },
            0xDC00..=0xDFFF => out.push(char::REPLACEMENT_CHARACTER),
            _ => out.push(char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER)),
        }
        copied = at;
        match next_escape(at) {
            Some(next) => (at, unit) = next,
            None => break,
        }
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// A cell's stored value.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Value<'a> {
    /// A number and the text it was written as.
    Number(f64, &'a str),
    /// Shared string `index`.
    Shared(usize),
    /// Text: an inline string, a formula's string result, or a date in
    /// ISO form (`t="d"`), which loads as the text it is.
    Text(String),
    Bool(bool),
    Error(CellError),
}

/// One `<c>` of a worksheet.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CellRecord<'a> {
    /// Zero-based, and not yet checked against the sheet's size.
    pub row: u32,
    pub col: u32,
    pub value: Option<Value<'a>>,
    /// The formula text as the file has it, a shared formula's follower
    /// shifted from its master.
    pub formula: Option<String>,
    /// The range of the array formula the cell holds (`<f t="array">`).
    pub array: Option<CellRange>,
    /// The cell carries cell metadata (`cm`), which marks its array
    /// formula as a dynamic one.
    pub dynamic: bool,
    /// The value metadata (`vm`) of an error cell, which says which of
    /// the newer errors it really holds.
    pub error_metadata: Option<u32>,
    /// The cell's style (`s`), as the file numbers cell formats.
    pub style: Option<usize>,
    /// The runs of an inline string written in runs.
    pub rich: Option<RichText>,
    /// The part ends within the cell.
    pub cut: bool,
}

impl CellRecord<'_> {
    /// The cell's position, if it is on the sheet.
    pub(crate) fn at(&self) -> Option<CellRef> {
        cell_at(self.row as usize, self.col as usize)
    }
}

/// A `<row>` with something the layout keeps: whether it is hidden, its
/// style, its height and its place in the outline.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct RowRecord {
    /// One-based, as the file numbers rows.
    pub row: u32,
    pub hidden: bool,
    pub custom_format: bool,
    pub style: Option<usize>,
    pub height: Option<f32>,
    pub custom_height: bool,
    /// How many groups the row is in (`outlineLevel`).
    pub outline_level: u8,
    /// The row is marked collapsed (`collapsed`).
    pub collapsed: bool,
}

impl RowRecord {
    /// The row's attributes. `row` is where it is when it does not say.
    fn read(e: &BytesStart<'_>, row: Option<u32>) -> Option<Self> {
        let mut number = row;
        let mut row = Self::default();
        let on = |v: &str| matches!(v, "1" | "true");
        for a in e.attributes().with_checks(false).flatten() {
            let value = &*a.value;
            match a.key.as_ref() {
                "r" => number = value.parse::<u32>().ok().filter(|r| *r >= 1),
                "hidden" => row.hidden = on(value),
                "customFormat" => row.custom_format = on(value),
                "s" => row.style = value.parse().ok(),
                "ht" => {
                    row.height = value.parse::<f32>().ok().filter(|h| *h >= 0.);
                    row.height = row.height.map(|h| h.min(MAX_ROW_POINTS));
                }
                "customHeight" => row.custom_height = on(value),
                "outlineLevel" => row.outline_level = value.parse().unwrap_or(0),
                "collapsed" => row.collapsed = on(value),
                _ => {}
            }
        }
        row.row = number?;
        Some(row)
    }

    /// The row's attributes, or `None` when it has no number or nothing
    /// the layout keeps.
    pub(crate) fn of(e: &BytesStart<'_>) -> Option<Self> {
        Self::read(e, None).filter(Self::says_something)
    }

    fn says_something(&self) -> bool {
        self.hidden
            || self.custom_format
            || self.height.is_some()
            || self.outline_level > 0
            || self.collapsed
    }
}

/// What reading a worksheet's cells leaves for the other readers.
#[derive(Debug, Default)]
pub(crate) struct SheetRead {
    /// The worksheet without the rows of its `<sheetData>`.
    pub skeleton: String,
    /// The rows with something to keep; all the file has where those it
    /// does not have are hidden.
    pub rows: Vec<RowRecord>,
    /// The style of each cell that names one. Where its row or a column
    /// has a style, a cell that names none has the first, plain one.
    pub styles: Vec<(CellRef, usize)>,
    /// The data tables declared on cells (`<f t="dataTable">`).
    pub data_tables: Vec<zcel_core::DataTable>,
    /// Some were left out, for being none Excel could have written.
    pub lost_tables: bool,
    /// The part ends before its cells do.
    pub cut: bool,
    /// How many cells the file has.
    count: u64,
    /// A column has a style.
    styled_cols: bool,
    /// The rows the file does not have are hidden (`zeroHeight`).
    zero_height: bool,
}

/// How many more results the data tables of a sheet may have than it has
/// cells. Excel writes every result, so there are none it did not, but
/// another program may leave them to be worked out.
const TABLE_ROOM: u64 = 1 << 14;

impl SheetRead {
    /// Leaves out data tables with no row above their results or no column
    /// beside them, where their formulas would be, and those with results
    /// out of all proportion to the sheet: a few bytes can ask for one over
    /// every cell, which would be worked out for days.
    fn check_tables(&mut self) {
        let mut room = self.count.saturating_add(TABLE_ROOM);
        let before = self.data_tables.len();
        self.data_tables.retain(|table| {
            let range = table.range;
            let cells = u64::from(range.rows()) * u64::from(range.cols());
            let sound = range.start.row > 0 && range.start.col > 0 && cells <= room;
            room -= if sound { cells } else { 0 };
            sound
        });
        self.lost_tables = self.data_tables.len() < before;
    }
}

/// A shared formula's master: its text and the top left of its range,
/// which followers are shifted from.
struct Master {
    formula: String,
    start: (u32, u32),
}

/// Reads a worksheet, calling `visit` with each cell that has a value or
/// a formula, in the order the file has them. Stops at the first error
/// `visit` returns.
pub(crate) fn read_sheet<E>(
    source: &mut dyn BufRead,
    strings: &SharedStrings,
    visit: &mut dyn FnMut(&CellRecord<'_>) -> Result<(), E>,
) -> Result<SheetRead, E> {
    let mut reader = xml_reader(source);
    let mut writer = Writer::new(Vec::new());
    let mut out = SheetRead::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        let event = match reader.read_event_into(&mut buf) {
            Ok(Event::Eof) | Err(_) => break,
            Ok(event) => event,
        };
        let data = matches!(&event, Event::Start(e) if e.local_name().as_ref() == "sheetData");
        if let Event::Start(e) | Event::Empty(e) = &event {
            match e.local_name().as_ref() {
                "col" => out.styled_cols |= attribute(e, "style").is_some_and(|s| s != "0"),
                "sheetFormatPr" => {
                    let zero = attribute(e, "zeroHeight");
                    out.zero_height = matches!(zero.as_deref(), Some("1" | "true"));
                }
                _ => {}
            }
        }
        let _ = writer.write_event(event.borrow());
        if data {
            let end = read_data(&mut reader, strings, &mut out, visit)?;
            if let Some(end) = end {
                let _ = writer.write_event(Event::End(quick_xml::events::BytesEnd::new(end)));
            }
        }
    }
    out.skeleton = String::from_utf8(writer.into_inner()).unwrap_or_default();
    out.check_tables();
    Ok(out)
}

/// The rows of `<sheetData>`, up to its end tag, whose name it returns.
fn read_data<R: BufRead, E>(
    reader: &mut Reader<R>,
    strings: &SharedStrings,
    out: &mut SheetRead,
    visit: &mut dyn FnMut(&CellRecord<'_>) -> Result<(), E>,
) -> Result<Option<String>, E> {
    let mut buf = Vec::new();
    let mut cell = CellReader::default();
    // Where a cell without an `r` sits: the row from
    // the last `<row r>` or the rows since, the column one past the last
    // cell's.
    let (mut row, mut col) = (0u32, 0u32);
    let mut styled_row = false;
    loop {
        buf.clear();
        let (start, empty) = match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => (e, false),
            Ok(Event::Empty(e)) => (e, true),
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "row" => {
                    row = row.saturating_add(1);
                    col = 0;
                    continue;
                }
                "sheetData" => return Ok(Some(e.name().as_ref().to_owned())),
                _ => continue,
            },
            Ok(Event::Eof) | Err(_) => {
                out.cut = true;
                return Ok(None);
            }
            _ => continue,
        };
        match start.local_name().as_ref() {
            "row" => {
                if let Some(r) = attribute(&start, "r").and_then(|r| r.parse::<u32>().ok())
                    && r >= 1
                {
                    row = r - 1;
                }
                let record = if out.zero_height {
                    RowRecord::read(&start, row.checked_add(1))
                } else {
                    RowRecord::of(&start)
                };
                styled_row = record.as_ref().is_some_and(|r| r.custom_format);
                out.rows.extend(record);
                if empty {
                    row = row.saturating_add(1);
                    col = 0;
                }
            }
            "c" => {
                let record = cell.read(reader, &start, empty, (row, col), strings);
                if record.cut {
                    // A value cut short is not the value.
                    out.cut = true;
                    return Ok(None);
                }
                col = record.col.saturating_add(1);
                out.count += 1;
                let lent = styled_row || out.styled_cols;
                let style = record.style.or(lent.then_some(0));
                if let (Some(style), Some(at)) = (style, record.at()) {
                    out.styles.push((at, style));
                }
                if record.value.is_some() || record.formula.is_some() || record.array.is_some() {
                    visit(&record)?;
                }
                out.data_tables.append(&mut cell.data_tables);
            }
            _ => {}
        }
    }
}

/// A cell's `t` attribute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// No `t`, which means a number.
    Default,
    Number,
    Shared,
    Bool,
    Error,
    Str,
    Date,
    Inline,
    /// A type the format does not have.
    Other,
}

impl Kind {
    fn of(t: &str) -> Self {
        match t {
            "n" => Self::Number,
            "s" => Self::Shared,
            "b" => Self::Bool,
            "e" => Self::Error,
            "str" => Self::Str,
            "d" => Self::Date,
            "inlineStr" | "is" => Self::Inline,
            _ => Self::Other,
        }
    }
}

/// What a cell's value is, decided once the cell ends:
/// the last of `<v>`, `<is>` and `<f>` sets it, and `<f>` to nothing.
enum Read {
    None,
    /// Plain `<v>` text, in [`CellReader::value`].
    Raw,
    /// `<v>` text that may hold entities.
    Text(String),
    Inline(String),
}

/// Reads `<c>` elements, keeping what one cell leaves for the next:
/// shared formula masters and reusable buffers.
#[derive(Default)]
struct CellReader {
    masters: HashMap<usize, Master>,
    /// The data tables met so far.
    data_tables: Vec<zcel_core::DataTable>,
    value: String,
    buf: Vec<u8>,
    inner: Vec<u8>,
}

impl CellReader {
    fn read<'s, R: BufRead>(
        &'s mut self,
        reader: &mut Reader<R>,
        start: &BytesStart<'_>,
        empty: bool,
        implied: (u32, u32),
        strings: &SharedStrings,
    ) -> CellRecord<'s> {
        let mut record = CellRecord {
            row: implied.0,
            col: implied.1,
            value: None,
            formula: None,
            array: None,
            dynamic: false,
            error_metadata: None,
            style: None,
            rich: None,
            cut: false,
        };
        let mut kind = Kind::Default;
        let mut vm = None;
        for a in start.attributes().with_checks(false).flatten() {
            let value = &*a.value;
            match a.key.as_ref() {
                "r" => {
                    if let Some((row, col)) = position(value) {
                        record.row = row;
                        record.col = col;
                    }
                }
                "s" => record.style = value.parse().ok(),
                "t" => kind = Kind::of(value),
                "cm" => record.dynamic = true,
                "vm" => vm = value.parse::<u32>().ok(),
                _ => {}
            }
        }
        if kind == Kind::Error {
            record.error_metadata = vm;
        }
        if empty {
            return record;
        }
        let at = (record.row, record.col);
        let mut read = Read::None;
        let mut buf = std::mem::take(&mut self.buf);
        let mut inner = std::mem::take(&mut self.inner);
        self.value.clear();
        loop {
            buf.clear();
            let (child, child_empty) = match reader.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => (e, false),
                Ok(Event::Empty(e)) => (e, true),
                Ok(Event::End(e)) if e.local_name().as_ref() == "c" => break,
                Ok(Event::Eof) | Err(_) => {
                    record.cut = true;
                    break;
                }
                _ => continue,
            };
            match child.local_name().as_ref() {
                "v" => {
                    self.value.clear();
                    read = match kind {
                        Kind::Inline => {
                            if !child_empty {
                                skip(reader, "v", &mut inner);
                            }
                            Read::None
                        }
                        // Plain ASCII: the first text is taken as it is.
                        Kind::Default | Kind::Number | Kind::Shared | Kind::Bool | Kind::Error => {
                            if !child_empty {
                                first_text(reader, &mut inner, &mut self.value);
                            }
                            Read::Raw
                        }
                        Kind::Str | Kind::Date | Kind::Other => Read::Text(if child_empty {
                            String::new()
                        } else {
                            element_text(reader, "v", &mut inner)
                        }),
                    };
                }
                "is" => {
                    let text = if child_empty {
                        String::new()
                    } else {
                        let name = child.name().as_ref().to_owned();
                        let (text, runs) = read_string(reader, &name, &strings.palette, &mut false);
                        record.rich = runs;
                        text
                    };
                    read = Read::Inline(text);
                }
                "f" => {
                    let text = if child_empty {
                        String::new()
                    } else {
                        element_text(reader, "f", &mut inner)
                    };
                    if let Some(formula) = self.formula(&child, text, at, &mut record.array) {
                        record.formula = Some(formula);
                    }
                    read = Read::None;
                }
                local => {
                    if !child_empty {
                        let local = local.to_owned();
                        skip(reader, &local, &mut inner);
                    }
                }
            }
        }
        self.buf = buf;
        self.inner = inner;
        record.value = match read {
            Read::None => None,
            Read::Inline(text) => Some(Value::Text(text)),
            Read::Text(text) => typed_text(kind, text),
            Read::Raw => raw_value(kind, &self.value, strings),
        };
        record
    }

    /// The text of a `<f>`, a shared formula's follower shifted from its
    /// master, noting an array formula's range in `array`. `None` when the
    /// cell has no formula after all.
    fn formula(
        &mut self,
        f: &BytesStart<'_>,
        text: String,
        at: (u32, u32),
        array: &mut Option<CellRange>,
    ) -> Option<String> {
        let (mut t, mut si, mut range) = (None, None, None);
        for a in f.attributes().with_checks(false).flatten() {
            match a.key.as_ref() {
                "t" => t = Some(a.value),
                "si" => si = Some(a.value),
                "ref" => range = Some(a.value),
                _ => {}
            }
        }
        match t.as_deref() {
            Some("shared") => {
                let index: usize = si?.parse().ok()?;
                match range {
                    Some(range) => {
                        let start = dimension_start(&range)?;
                        self.masters.insert(
                            index,
                            Master {
                                formula: text.clone(),
                                start,
                            },
                        );
                        Some(text)
                    }
                    None => {
                        let master = self.masters.get(&index)?;
                        Some(crate::shared_formulas::expand(
                            &master.formula,
                            master.start,
                            at,
                        ))
                    }
                }
            }
            Some("array") => {
                *array = range.as_deref().and_then(array_range);
                Some(text)
            }
            // A data table's results are values; the table is the sheet's.
            Some("dataTable") => {
                let attributes: Vec<(String, String)> = f
                    .attributes()
                    .with_checks(false)
                    .flatten()
                    .map(|a| (a.key.as_ref().to_owned(), a.value.into_owned()))
                    .collect();
                self.data_tables.extend(crate::data_tables::from_attributes(
                    attributes.iter().map(|(k, v)| (k.as_str(), v.as_str())),
                ));
                None
            }
            _ => Some(text),
        }
    }
}

/// The value of `<v>` text that may hold entities, by the cell's type.
fn typed_text(kind: Kind, text: String) -> Option<Value<'static>> {
    match kind {
        Kind::Str => Some(Value::Text(unescape_excel(&text).into_owned())),
        Kind::Date => Some(Value::Text(text)),
        // One of a type the format does not have is a number, if it reads
        // as one.
        _ => text
            .trim()
            .parse::<f64>()
            .ok()
            .map(|n| Value::Number(n, "")),
    }
}

/// The value of plain `<v>` text `raw`, by the cell's type.
fn raw_value<'a>(kind: Kind, raw: &'a str, strings: &SharedStrings) -> Option<Value<'a>> {
    if raw.is_empty() {
        return None;
    }
    match kind {
        Kind::Shared => {
            // A string index that cannot be read is taken for the first.
            let index = raw.parse::<usize>().unwrap_or(0);
            strings.get(index).map(|_| Value::Shared(index))
        }
        Kind::Bool => match raw.trim() {
            "" => None,
            v => Some(Value::Bool(v == "1" || v.eq_ignore_ascii_case("true"))),
        },
        // An error zcel does not know at all is kept as `#N/A`.
        Kind::Error => Some(Value::Error(
            CellError::parse(raw.trim()).unwrap_or(CellError::NA),
        )),
        _ => match raw.parse::<f64>() {
            Ok(n) => Some(Value::Number(n, raw)),
            // Without a type, text that is not a number is text.
            Err(_) if kind == Kind::Default => Some(Value::Text(raw.to_owned())),
            Err(_) => None,
        },
    }
}

/// Reads the first text of the `<v>` whose start tag was just read into
/// `out`, and skips the rest of it.
fn first_text<R: BufRead>(reader: &mut Reader<R>, buf: &mut Vec<u8>, out: &mut String) {
    buf.clear();
    match reader.read_event_into(buf) {
        Ok(Event::Text(t)) => out.push_str(&t),
        Ok(Event::End(_)) | Ok(Event::Eof) | Err(_) => return,
        _ => {}
    }
    skip(reader, "v", buf);
}

/// Skips to the end of the element whose start tag, with local name
/// `local`, was just read.
fn skip<R: BufRead>(reader: &mut Reader<R>, local: &str, buf: &mut Vec<u8>) {
    let mut depth = 0u32;
    loop {
        buf.clear();
        match reader.read_event_into(buf) {
            Ok(Event::Start(e)) if e.local_name().as_ref() == local => depth += 1,
            Ok(Event::End(e)) if e.local_name().as_ref() == local => {
                if depth == 0 {
                    return;
                }
                depth -= 1;
            }
            Ok(Event::Eof) | Err(_) => return,
            _ => {}
        }
    }
}

/// A cell reference (`B7`) as zero-based `(row, col)`, without checking
/// it against the sheet's size.
pub(crate) fn position(r: &str) -> Option<(u32, u32)> {
    let bytes = r.as_bytes();
    let letters = bytes.iter().take_while(|b| b.is_ascii_alphabetic()).count();
    if letters == 0 || letters > 4 {
        return None;
    }
    let digits = &bytes[letters..];
    if digits.is_empty() || digits.len() > 9 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let col = bytes[..letters].iter().fold(0u32, |n, b| {
        n * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1
    });
    let row = digits
        .iter()
        .fold(0u32, |n, b| n * 10 + u32::from(b - b'0'));
    Some((row.checked_sub(1)?, col - 1))
}

/// The top left of a range (`A1:B9`) a shared formula's master names.
fn dimension_start(range: &str) -> Option<(u32, u32)> {
    position(range.split(':').next()?)
}

/// The range of an array formula's `ref`.
fn array_range(text: &str) -> Option<CellRange> {
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let cell = |s: &str| s.replace('$', "").parse::<CellRef>().ok();
    Some(CellRange::new(cell(a)?, cell(b)?))
}

/// The typed input and value of a cell's stored value, as loading puts it
/// in the book.
pub(crate) enum Stored<'a> {
    /// A constant: the input that types it and the value it gives.
    Value(Cow<'a, str>, CellValue),
    /// Input whose value only parsing it gives: numbers too large to be
    /// numbers here, which become text.
    Typed(String),
}

impl Stored<'_> {
    /// The input, as [`zcel_core::Book::apply_inputs`] would store it.
    pub(crate) fn input(&self) -> &str {
        match self {
            Self::Value(input, _) => input,
            Self::Typed(input) => input,
        }
    }

    /// The value it gives, a number to its last bit.
    pub(crate) fn value(&self) -> Option<CellValue> {
        match self {
            Self::Value(_, value) => Some(value.clone()),
            Self::Typed(input) => CellValue::parse_input(input),
        }
    }

    /// What puts it in a cell, a number to its last bit.
    pub(crate) fn to_input(&self) -> CellInput {
        match self {
            Self::Value(_, CellValue::Number(n)) => stored_number(*n),
            _ => CellInput::Typed(self.input().to_owned()),
        }
    }
}

/// What puts the number `n` of a file in a cell. Typing it would keep
/// fifteen of its digits.
pub(crate) fn stored_number(value: f64) -> CellInput {
    CellInput::Number {
        value,
        format: None,
    }
}

/// What `value` stores.
pub(crate) fn stored<'a>(value: &'a Value<'_>, strings: &'a SharedStrings) -> Stored<'a> {
    match value {
        Value::Number(n, raw) => {
            if !n.is_finite() {
                return Stored::Typed(n.to_string());
            }
            let input = if is_shortest(raw) {
                Cow::Borrowed(*raw)
            } else {
                Cow::Owned(n.to_string())
            };
            Stored::Value(input, CellValue::Number(*n))
        }
        Value::Shared(i) => {
            let input = strings.input(*i).unwrap_or_default();
            let text = strings.get(*i).unwrap_or_default();
            Stored::Value(Cow::Borrowed(input), CellValue::Text(text.to_owned()))
        }
        Value::Text(s) => Stored::Value(Cow::Owned(text_input(s)), CellValue::Text(s.clone())),
        Value::Bool(b) => Stored::Value(
            Cow::Borrowed(if *b { "TRUE" } else { "FALSE" }),
            CellValue::Bool(*b),
        ),
        Value::Error(e) => Stored::Value(Cow::Borrowed(e.as_str()), CellValue::Error(*e)),
    }
}

/// Whether `raw` is how Rust writes the number it reads as, so it can be
/// stored as it is: plain decimal digits, no exponent, no leading zeros
/// or trailing fractional zeros, and at most 15 significant digits, few
/// enough that no shorter text reads as the same number.
fn is_shortest(raw: &str) -> bool {
    let digits = raw.strip_prefix('-').unwrap_or(raw);
    let (int, frac) = match digits.split_once('.') {
        Some((int, frac)) => {
            if frac.is_empty() || frac.ends_with('0') {
                return false;
            }
            (int, frac)
        }
        None => (digits, ""),
    };
    let plain = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if int.is_empty() || !plain(int) || !plain(frac) || (int.len() > 1 && int.starts_with('0')) {
        return false;
    }
    let significant = int.trim_start_matches('0').len()
        + if int.trim_start_matches('0').is_empty() {
            frac.trim_start_matches('0').len()
        } else {
            frac.len()
        };
    significant <= 15 && raw != "-0"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn strings_of(xml: &str) -> SharedStrings {
        read_strings(
            xml_reader(xml.as_bytes()),
            &crate::styles::Palette::default(),
        )
    }

    /// Each cell of a worksheet as `(cell, input, formula)`, and what the
    /// pass left for the other readers.
    fn cells_of(
        xml: &str,
        strings: &SharedStrings,
    ) -> (Vec<(CellRef, String, Option<String>)>, SheetRead) {
        let mut cells = Vec::new();
        let read = read_sheet::<()>(&mut xml.as_bytes(), strings, &mut |cell| {
            let input = cell
                .value
                .as_ref()
                .map(|v| stored(v, strings).input().to_owned())
                .unwrap_or_default();
            cells.push((cell.at().unwrap(), input, cell.formula.clone()));
            Ok(())
        })
        .unwrap();
        (cells, read)
    }

    #[test]
    fn reads_shared_strings() {
        let strings = strings_of(
            r#"<sst><si><t>Item</t></si><si><r><t xml:space="preserve">Two </t></r><r><rPr/><t>runs</t></r><rPh><t>skip</t></rPh></si><si><t>a &amp; b &#x41;</t></si><si/><si><t xml:space="preserve"> kept </t></si><si><t> trimmed
</t></si><si><t>line_x000D__x000A_break _x005F_x0041_</t></si><si><t>&#x1F600;_xD83D__xDE00_</t></si></sst>"#,
        );
        let texts: Vec<&str> = (0..8).map(|i| strings.get(i).unwrap()).collect();
        assert_eq!(
            texts,
            [
                "Item",
                "Two runs",
                "a & b A",
                "",
                " kept ",
                "trimmed",
                "line\r\nbreak _x0041_",
                "\u{1F600}\u{1F600}"
            ]
        );
        let two = strings.rich(1).unwrap();
        assert_eq!(two.runs.len(), 2);
        assert_eq!(two.text(), "Two runs");
        assert_eq!(two.phonetic, "<rPh><t>skip</t></rPh>");
        assert!(strings.rich(0).is_none());
    }

    #[test]
    fn runs_keep_their_fonts_and_what_zcel_does_not_model() {
        let xml = r#"<sst><si><t>plain</t></si><si><r><rPr><b/><i val="0"/><strike/><u val="doubleAccounting"/><vertAlign val="superscript"/><sz val="14"/><color rgb="FFFF0000"/><rFont val="Arial"/><family val="2"/><scheme val="minor"/></rPr><t>x</t></r><r><t xml:space="preserve"> 2</t></r></si></sst>"#;
        let strings = strings_of(xml);
        assert!(strings.rich(0).is_none());
        let rich = strings.rich(1).unwrap();
        let font = rich.runs[0].font.as_ref().unwrap();
        assert!(font.bold && !font.italic && font.strikethrough);
        assert_eq!(font.underline, zcel_core::Underline::DoubleAccounting);
        assert_eq!(font.vert_align, VertAlign::Superscript);
        assert_eq!(font.size.map(|s| s.points()), Some(14.));
        assert_eq!(font.color.map(|c| c.to_rgb()), Some(0xFF0000));
        assert_eq!(font.family.map(|f| f.name()), Some("Arial"));
        // The scheme is the family's, and no longer text kept of the file.
        assert_eq!(
            font.family.and_then(|f| f.theme()),
            Some(zcel_core::ThemeFont::Minor)
        );
        assert_eq!(font.file_extras, r#"<family val="2"/>"#);
        assert_eq!(rich.runs[1].font, None);
        assert_eq!(rich.text(), "x 2");
    }

    #[test]
    fn a_runs_underline_is_read_in_each_of_its_kinds() {
        let kinds = [
            ("<u/>", zcel_core::Underline::Single),
            (r#"<u val="single"/>"#, zcel_core::Underline::Single),
            (r#"<u val="double"/>"#, zcel_core::Underline::Double),
            (
                r#"<u val="singleAccounting"/>"#,
                zcel_core::Underline::SingleAccounting,
            ),
            (
                r#"<u val="doubleAccounting"/>"#,
                zcel_core::Underline::DoubleAccounting,
            ),
            (r#"<u val="none"/>"#, zcel_core::Underline::None),
        ];
        for (u, underline) in kinds {
            let xml =
                format!("<sst><si><r><rPr>{u}<b/></rPr><t>x</t></r><r><t>y</t></r></si></sst>");
            let strings = strings_of(&xml);
            let font = strings.rich(0).unwrap().runs[0].font.clone().unwrap();
            assert_eq!(font.underline, underline, "{u}");
            assert_eq!(font.file_extras, "", "{u}: nothing kept as written");
        }
    }

    #[test]
    fn reads_every_kind_of_cell_value() {
        let strings = strings_of(
            r#"<sst><si><t>Item</t></si><si><t>=not a formula</t></si><si><t>12</t></si></sst>"#,
        );
        let sheet = r#"<worksheet><dimension ref="A1:N1"/><sheetData>
            <row r="1" spans="1:14">
              <c r="A1" t="s"><v>0</v></c>
              <c r="B1" t="s"><v>1</v></c>
              <c r="C1"><v>1200.5</v></c>
              <c r="D1" t="n"><v>7</v></c>
              <c r="E1" t="b"><v>1</v></c>
              <c r="F1" t="e"><f>SORT(X1:X3)</f><v>#SPILL!</v></c>
              <c r="G1" t="e"><v>#N/A</v></c>
              <c r="H1" t="str"><f>CONCAT(A1,"!")</f><v>Item!</v></c>
              <c r="I1" t="inlineStr"><is><t>in &lt;line&gt;</t></is></c>
              <c r="J1" s="3"/>
              <c r="K1" t="str"><f>""</f><v></v></c>
              <c r="L1" t="e"><v>#FUTURE!</v></c>
              <c r="M1" t="d"><v>2026-11-08</v></c>
              <c r="N1" t="s"><v>2</v></c>
              <c r="O1"><v>0.30000000000000004</v></c>
              <c r="P1"><v>1E-3</v></c>
              <c r="Q1"><v>007</v></c>
              <c r="R1"><v>TRUE</v></c>
              <c r="S1" t="str"><v> padded </v></c>
            </row></sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;
        let (cells, read) = cells_of(sheet, &strings);
        let inputs: Vec<(CellRef, &str)> = cells.iter().map(|(a, i, _)| (*a, i.as_str())).collect();
        let want: Vec<(CellRef, &str)> = [
            ("A1", "Item"),
            ("B1", "'=not a formula"),
            ("C1", "1200.5"),
            ("D1", "7"),
            ("E1", "TRUE"),
            ("F1", "#SPILL!"),
            ("G1", "#N/A"),
            ("H1", "Item!"),
            ("I1", "in <line>"),
            ("K1", "'"),
            ("L1", "#N/A"),
            ("M1", "'2026-11-08"),
            ("N1", "'12"),
            ("O1", "0.30000000000000004"),
            ("P1", "0.001"),
            ("Q1", "7"),
            ("R1", "'TRUE"),
            ("S1", " padded "),
        ]
        .iter()
        .map(|(a, v)| (at(a), *v))
        .collect();
        assert_eq!(inputs, want);
        assert_eq!(cells[5].2.as_deref(), Some("SORT(X1:X3)"));
        assert_eq!(read.styles, [(at("J1"), 3)]);
        assert_eq!(
            read.skeleton,
            r#"<worksheet><dimension ref="A1:N1"/><sheetData></sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#
        );
    }

    #[test]
    fn shared_formulas_follow_their_master() {
        let sheet = r#"<worksheet><sheetData>
            <row r="2"><c r="B2"><f t="shared" ref="B2:B4" si="0">A2*$C$1+SUM(A$1:A2)</f><v>1</v></c></row>
            <row r="3"><c r="B3"><f t="shared" si="0"/><v>2</v></c></row>
            <row r="4"><c r="B4"><f t="shared" si="0"></f><v>3</v></c><c r="C4"><f t="shared" si="7"/><v>9</v></c></row>
            </sheetData></worksheet>"#;
        let (cells, _) = cells_of(sheet, &SharedStrings::default());
        let formulas: Vec<(CellRef, Option<&str>)> =
            cells.iter().map(|(a, _, f)| (*a, f.as_deref())).collect();
        assert_eq!(
            formulas,
            [
                (at("B2"), Some("A2*$C$1+SUM(A$1:A2)")),
                (at("B3"), Some("A3*$C$1+SUM(A$1:A3)")),
                (at("B4"), Some("A4*$C$1+SUM(A$1:A4)")),
                // A follower whose master is missing keeps its value only.
                (at("C4"), None),
            ]
        );
    }

    #[test]
    fn cells_without_a_reference_follow_the_one_before() {
        let sheet = r#"<worksheet><sheetData>
            <row r="3"><c><v>1</v></c><c><v>2</v></c><c r="E3"><v>3</v></c><c><v>4</v></c></row>
            <row><c><v>5</v></c></row>
            <row r="9"/>
            <row><c t="inlineStr"><is><r><t>a</t></r><r><t>b</t></r></is></c></row>
            </sheetData></worksheet>"#;
        let (cells, _) = cells_of(sheet, &SharedStrings::default());
        let got: Vec<(CellRef, &str)> = cells.iter().map(|(a, i, _)| (*a, i.as_str())).collect();
        assert_eq!(
            got,
            [
                (at("A3"), "1"),
                (at("B3"), "2"),
                (at("E3"), "3"),
                (at("F3"), "4"),
                (at("A4"), "5"),
                (at("A10"), "ab"),
            ]
        );
    }

    #[test]
    fn array_formulas_rows_and_metadata_are_noted() {
        let sheet = r#"<worksheet><sheetData>
            <row r="1" ht="30" customHeight="1" hidden="1"><c r="A1" cm="1"><f t="array" ref="A1:A3">SEQUENCE(3)</f><v>1</v></c></row>
            <row r="2" s="4" customFormat="1"><c r="A2" t="e" vm="2"><v>#VALUE!</v></c></row>
            <row r="3" spans="1:1"><c r="A3"><v>3</v></c></row>
            </sheetData></worksheet>"#;
        let mut seen = Vec::new();
        let read = read_sheet::<()>(
            &mut sheet.as_bytes(),
            &SharedStrings::default(),
            &mut |cell| {
                seen.push(cell.clone().into_static());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(seen[0].array, Some(CellRange::new(at("A1"), at("A3"))));
        assert!(seen[0].dynamic);
        assert_eq!(seen[1].error_metadata, Some(2));
        assert_eq!(seen[2].error_metadata, None);
        assert_eq!(
            read.rows,
            [
                RowRecord {
                    row: 1,
                    hidden: true,
                    height: Some(30.),
                    custom_height: true,
                    ..RowRecord::default()
                },
                RowRecord {
                    row: 2,
                    custom_format: true,
                    style: Some(4),
                    ..RowRecord::default()
                },
            ]
        );
    }

    #[test]
    fn far_apart_cells_take_no_room_between_them() {
        let sheet = r#"<worksheet><dimension ref="A1:XFD1048576"/><sheetData>
            <row r="1"><c r="A1"><v>1</v></c></row>
            <row r="1048576"><c r="XFD1048576"><v>2</v></c></row>
            </sheetData></worksheet>"#;
        let (cells, _) = cells_of(sheet, &SharedStrings::default());
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[1].0, CellRef::new(1_048_575, 16_383));
    }

    #[test]
    fn numbers_are_stored_as_written_when_that_is_how_they_read() {
        for (raw, shortest) in [
            ("1", true),
            ("-12.5", true),
            ("0.001", true),
            ("123456789012345", true),
            ("1234567890123456", false),
            ("0.30000000000000004", false),
            ("1.50", false),
            ("01", false),
            ("1e3", false),
            ("1.", false),
            (".5", false),
            ("-0", false),
        ] {
            assert_eq!(is_shortest(raw), shortest, "{raw}");
            if shortest {
                assert_eq!(raw.parse::<f64>().unwrap().to_string(), raw);
            }
        }
    }

    impl CellRecord<'_> {
        fn into_static(self) -> CellRecord<'static> {
            CellRecord {
                value: None,
                ..self
            }
        }
    }
}
