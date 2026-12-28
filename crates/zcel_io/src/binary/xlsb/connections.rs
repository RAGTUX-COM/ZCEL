//! The connections of a workbook to data elsewhere and the query tables
//! that show it, as .xlsb has them ([MS-XLSB] 2.1.7.24 and 42), written as
//! the XML .xlsx has. What `write/connections.rs` needs for the way back is
//! here too.
//!
//! A connection is read whole or not at all, and a query table goes with
//! its connection: Excel repairs a file where the one names another that is
//! not there.

use std::collections::HashSet;
use std::fmt::Write;

use super::super::model::{DECLARATION, MAIN, attr, flag, text_value};
use super::super::reader::Bytes;
use super::pivots::{Bit, not, off, on, said};
use super::sorts::Sorting;
use super::{Records, sized};

/// What is said to be lost when a connection is.
pub(super) const CONNECTIONS: &str = "connections to outside data";

/// What a query's parameter gets that no text stands for.
pub(super) const PARAMETERS: &str = "some parameters of connections to outside data";

/// The settings of a connection.
pub(super) const CONNECTION: &[Bit] = &[
    off(0, "keepAlive"),
    off(1, "new"),
    off(2, "deleted"),
    off(3, "onlyUseConnectionFile"),
    off(4, "background"),
    off(5, "refreshOnLoad"),
    off(6, "saveData"),
];

pub(super) const CREDENTIALS: [&str; 3] = ["integrated", "none", "stored"];

/// What newer versions of Excel say of a connection, after a byte of its
/// own bit each; the workbook's data model is one.
pub(super) const NEWER: &[Bit] = &[
    off(1, "model"),
    off(2, "excludeFromRefreshAll"),
    off(3, "autoDelete"),
    off(4, "usedByAddin"),
];
pub(super) const NEWER_EXT: &str = "{DE250136-89BD-433C-8126-D09CA5730AF9}";

/// The kinds of connections that are known: those of databases, web pages
/// and texts, and cells the data model has. The other kinds the data model
/// has say more than is read here.
pub(super) const CELLS: u32 = 102;
pub(super) fn is_kind(kind: u32) -> bool {
    (1..=8).contains(&kind) || kind == CELLS
}

pub(super) const CUBE: &[Bit] = &[
    off(0, "local"),
    not(1, "localRefresh"),
    on(2, "serverFill"),
    on(3, "serverFontColor"),
    on(4, "serverFont"),
    on(5, "serverNumberFormat"),
    off(6, "sendLocale"),
];

pub(super) const PAGE: &[Bit] = &[
    off(0, "xml"),
    off(1, "sourceData"),
    off(2, "parsePre"),
    off(3, "consecutive"),
    off(4, "firstRow"),
    off(5, "xl97"),
    off(6, "textDates"),
    off(7, "xl2000"),
    off(8, "htmlTables"),
];
pub(super) const PAGE_FORMATS: [&str; 3] = ["none", "rtf", "all"];

/// How a text is cut into columns, of the four bytes its record begins
/// with. The first twelve bits say what letters it has, two more what a
/// text in it is between.
pub(super) const TEXT: &[Bit] = &[
    on(12, "delimited"),
    on(13, "tab"),
    off(14, "space"),
    off(15, "comma"),
    off(16, "semicolon"),
    off(17, "consecutive"),
    on(21, "prompt"),
];
pub(super) const QUALIFIER: u32 = 18;
/// A letter of the file's own is between the columns.
pub(super) const OWN_LETTER: u32 = 22;
pub(super) const QUALIFIERS: [&str; 3] = ["doubleQuote", "singleQuote", "none"];
pub(super) const FILE_TYPES: [&str; 3] = ["mac", "win", "dos"];
pub(super) const COLUMN_TYPES: [&str; 10] = [
    "general", "text", "MDY", "DMY", "YMD", "MYD", "DYM", "YDM", "skip", "EMD",
];

/// The code pages by the numbers Excel's records have for them, which the
/// specification does not give: read from what Excel for Windows saves for
/// each. Two are not known.
pub(super) const CODE_PAGES: [u16; 105] = [
    10000, 1252, 850, 708, 720, 28596, 10004, 1256, 775, 28594, 1257, 852, 28592, 10029, 1250,
    54936, 936, 20936, 10008, 950, 20000, 20002, 10002, 10082, 866, 28595, 20866, 21866, 10007,
    1251, 28603, 0, 863, 20106, 737, 28597, 10006, 1253, 869, 862, 38598, 28598, 10005, 1255,
    20003, 1142, 1143, 1147, 1141, 1149, 1148, 1144, 1145, 1146, 1140, 1047, 20924, 861, 10079,
    57006, 57003, 57002, 57010, 57008, 57009, 57007, 57011, 57004, 57005, 20269, 20932, 10001, 932,
    949, 1361, 10003, 20949, 28593, 28605, 865, 20108, 855, 437, 858, 860, 10010, 20107, 20261,
    20001, 20004, 10021, 874, 857, 28599, 10081, 1254, 10017, 65000, 65001, 20127, 1258, 20005, 0,
    20105, 28591,
];

/// The place in [`CODE_PAGES`] of the page a file has that does not say, by
/// its place in [`FILE_TYPES`].
pub(super) fn usual_page(file: usize) -> usize {
    if file == 2 { 2 } else { 1 }
}

pub(super) const QUERY: &[Bit] = &[
    on(0, "headers"),
    off(1, "rowNumbers"),
    off(2, "disableRefresh"),
    on(3, "backgroundRefresh"),
    off(4, "firstBackgroundRefresh"),
    off(5, "refreshOnLoad"),
    off(8, "fillFormulas"),
    Bit {
        opposite: true,
        ..off(9, "removeDataOnSave")
    },
    off(10, "disableEdit"),
    on(11, "preserveFormatting"),
    on(12, "adjustColumnWidth"),
    off(13, "intermediate"),
];
/// Two bits: rows that are no more are deleted, or written over.
pub(super) const GROWS: u32 = 6;
pub(super) const GROWTH: [&str; 3] = ["insertClear", "insertDelete", "overwriteClear"];
/// What of its look a query table takes from its format: always said.
pub(super) const APPLIED: [(u32, &str); 6] = [
    (14, "applyNumberFormats"),
    (15, "applyFontFormats"),
    (16, "applyAlignmentFormats"),
    (17, "applyBorderFormats"),
    (18, "applyPatternFormats"),
    (19, "applyWidthHeightFormats"),
];
pub(super) const REFRESH: &[Bit] = &[
    on(0, "preserveSortFilterLayout"),
    off(3, "fieldIdWrapped"),
    on(4, "headersInLastRefresh"),
];
pub(super) const FIELD: &[Bit] = &[
    not(0, "dataBound"),
    off(1, "fillFormulas"),
    off(2, "rowNumbers"),
    off(3, "clipped"),
];

fn text_attr(name: &str, text: &str) -> String {
    format!(r#" {name}="{}""#, text_value(text))
}

/// A piece of the part: cells are said only once the sheets are known.
#[derive(Debug)]
enum Piece {
    Xml(String),
    /// The tokens of the cell a parameter is taken from.
    Cell(Vec<u8>, Vec<u8>),
}

/// The connections of a workbook.
#[derive(Debug, Default)]
pub(super) struct Connections {
    pieces: Vec<Piece>,
    /// The numbers of those that are read.
    pub ids: HashSet<u32>,
    /// The part they are in, in lower case, when there are any.
    pub part: Option<String>,
    /// One is not.
    pub lost: bool,
}

impl Connections {
    pub(super) fn read(name: &str, part: &[u8]) -> Self {
        let mut out = Self::default();
        let mut open: Option<Vec<(u16, Bytes)>> = None;
        let mut passed = 0_usize;
        for (kind, data) in Records(part) {
            match kind {
                37 => passed += 1,
                38 => passed = passed.saturating_sub(1),
                _ if passed > 0 => {}
                201 => {
                    out.lost |= open.is_some();
                    open = Some(vec![(kind, data)]);
                }
                202 => {
                    let read = open.take().and_then(|records| connection(&records));
                    match read {
                        Some((id, pieces)) if out.ids.insert(id) => out.pieces.extend(pieces),
                        _ => out.lost = true,
                    }
                }
                _ => {
                    if let Some(open) = &mut open {
                        open.push((kind, data));
                    }
                }
            }
        }
        out.lost |= open.is_some();
        out.part = (!out.ids.is_empty()).then(|| name.to_ascii_lowercase());
        out
    }

    /// The part, with `cell` for the text of a parameter's cell. A
    /// parameter without one is asked for.
    pub(super) fn xml(&mut self, mut cell: impl FnMut(&[u8], &[u8]) -> Option<String>) -> String {
        let mut out = format!("{DECLARATION}<connections {MAIN}>");
        for piece in std::mem::take(&mut self.pieces) {
            match piece {
                Piece::Xml(xml) => out += &xml,
                Piece::Cell(tokens, extra) => {
                    if let Some(text) = cell(&tokens, &extra) {
                        out += r#" parameterType="cell""#;
                        out += &text_attr("cell", &text);
                    }
                }
            }
        }
        out + "</connections>"
    }
}

fn connection(records: &[(u16, Bytes)]) -> Option<(u32, Vec<Piece>)> {
    let ((_, head), rest) = records.split_first()?;
    let mut r = *head;
    let (refreshed, least, password) = (r.u8()?, r.u8()?, r.u8()?);
    r.u8()?;
    let interval = r.u16()?;
    let (flags, there) = (r.u16()?, r.u16()?);
    let (kind, again, id) = (r.u32()?, r.u32()?, r.u32()?);
    let credentials = r.u8()?;
    if !is_kind(kind) || id == 0 {
        return None;
    }
    let mut out = format!("<connection{}", attr("id", id));
    for (bit, name) in [
        (0, "sourceFile"),
        (1, "odcFile"),
        (2, "description"),
        (3, "name"),
        (4, "singleSignOnId"),
    ] {
        // Its name is always there.
        if bit == 3 || there >> bit & 1 != 0 {
            out += &text_attr(name, &r.wide()?);
        }
    }
    out += &attr("type", kind);
    out += &said(CONNECTION, flags.into());
    if interval != 0 {
        out += &attr("interval", interval);
    }
    if again != 1 {
        out += &attr("reconnectionMethod", again);
    }
    out += &attr("refreshedVersion", refreshed);
    if least != 0 {
        out += &attr("minRefreshableVersion", least);
    }
    out += &flag("savePassword", password == 1 && matches!(kind, 1 | 5));
    if credentials != 0 {
        out += &attr("credentials", CREDENTIALS.get(usize::from(credentials))?);
    }
    out += ">";
    let mut pieces = Vec::new();
    let mut newer = String::new();
    let mut tables: Option<Vec<String>> = None;
    // Whether what a web page is read as is not ended yet.
    let mut page = false;
    let mut columns = 0_u32;
    for (kind, data) in rest {
        let mut r = *data;
        match kind {
            203 => {
                let command = r.u32()?;
                let there = r.u8()?;
                out += "<dbPr";
                out += &text_attr("connection", &r.wide()?);
                for (bit, name) in [(2, "command"), (1, "serverCommand")] {
                    if there & bit != 0 {
                        out += &text_attr(name, &r.wide()?);
                    }
                }
                if command != 2 {
                    out += &attr("commandType", command);
                }
                out += "/>";
            }
            205 => {
                let flags = r.u8()?;
                let rows = r.u32()?;
                out += "<olapPr";
                out += &said(CUBE, flags.into());
                if r.u8()? & 1 != 0 {
                    out += &text_attr("localConnection", &r.wide()?);
                }
                out += &attr("rowDrillCount", rows);
                out += "/>";
            }
            261 => {
                let format = r.u8()?;
                let flags = r.u16()?;
                r.u8()?;
                let there = r.u8()?;
                out += "<webPr";
                out += &said(PAGE, flags.into());
                for (bit, name) in [(4, "url"), (1, "post"), (2, "editPage")] {
                    if there & bit != 0 {
                        out += &text_attr(name, &r.wide()?);
                    }
                }
                if format != 0 {
                    out += &attr("htmlFormat", PAGE_FORMATS.get(usize::from(format))?);
                }
                out += ">";
                page = true;
            }
            263 => tables = Some(Vec::new()),
            20 => tables.as_mut()?.push("<m/>".into()),
            24 => {
                let text = text_attr("v", &r.wide()?);
                tables.as_mut()?.push(format!("<s{text}/>"));
            }
            26 => {
                let place = attr("v", r.u32()?);
                tables.as_mut()?.push(format!("<x{place}/>"));
            }
            264 => {
                let list = tables.take()?;
                if !list.is_empty() {
                    let _ = write!(
                        out,
                        r#"<tables count="{}">{}</tables>"#,
                        list.len(),
                        list.concat()
                    );
                }
            }
            262 => {
                out += "</webPr>";
                page = false;
            }
            538 => out += &text_file(&mut r)?,
            540 => {
                columns = r.u32()?;
                out += "<textFields";
                if columns != 1 {
                    out += &attr("count", columns);
                }
                out += ">";
            }
            542 => {
                let (kind, position) = (r.u32()?, r.u32()?);
                columns = columns.checked_sub(1)?;
                out += "<textField";
                if kind != 0 {
                    out += &attr("type", COLUMN_TYPES.get(kind as usize)?);
                }
                if position != 0 {
                    out += &attr("position", position);
                }
                out += "/>";
            }
            541 => out += "</textFields>",
            539 => out += "</textPr>",
            265 => {
                let _ = write!(out, r#"<parameters count="{}">"#, r.u32()?);
            }
            266 => out += "</parameters>",
            267 => parameter(&mut r, &mut out, &mut pieces)?,
            268 => out += "/>",
            2109 => {
                r.u32()?;
                let flags = r.u8()?;
                let id = r.wide_or_none()?.unwrap_or_default();
                newer = format!(
                    r#"<ext uri="{NEWER_EXT}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:connection{}{}>"#,
                    text_attr("id", &id),
                    said(NEWER, flags.into())
                );
            }
            2116 => {
                r.u32()?;
                let name = r.wide_or_none()?.unwrap_or_default();
                newer += &format!("<x15:rangePr{}/>", text_attr("sourceName", &name));
            }
            2110 => newer += "</x15:connection></ext>",
            // The ends of what stands alone, and the marks around what is
            // newer.
            204 | 206 | 35 | 36 => {}
            _ => return None,
        }
    }
    // The elements are closed by the records' ends: one without them, or
    // in another order, is damaged.
    if page || tables.is_some() || columns != 0 || !paired(rest) {
        return None;
    }
    if !newer.is_empty() {
        let _ = write!(out, "<extLst>{newer}</extLst>");
    }
    out += "</connection>";
    pieces.push(Piece::Xml(out));
    Some((id, pieces))
}

/// Whether each record that begins something is followed by its end, with
/// no other thing begun between them that does not belong there.
fn paired(records: &[(u16, Bytes)]) -> bool {
    /// What begins, what ends it, and in what it is.
    const PAIRS: [(u16, u16, u16); 10] = [
        (203, 204, 0),
        (205, 206, 0),
        (261, 262, 0),
        (263, 264, 261),
        (265, 266, 0),
        (267, 268, 265),
        (538, 539, 0),
        (540, 541, 538),
        (35, 36, 0),
        (2109, 2110, 35),
    ];
    const WITHIN: [(u16, u16); 5] = [(20, 263), (24, 263), (26, 263), (542, 540), (2116, 2109)];
    let mut open: Vec<(u16, u16)> = Vec::new();
    let mut had: HashSet<u16> = HashSet::new();
    for (kind, _) in records {
        let inside = open.last().map_or(0, |(begin, _)| *begin);
        if let Some((_, end, within)) = PAIRS.iter().find(|(begin, ..)| begin == kind) {
            // Only parameters come more than once.
            if inside != *within || !had.insert(*kind) && *kind != 267 {
                return false;
            }
            open.push((*kind, *end));
        } else if let Some((_, within)) = WITHIN.iter().find(|(record, _)| record == kind) {
            if inside != *within {
                return false;
            }
        } else if open.pop().is_none_or(|(_, end)| end != *kind) {
            return false;
        }
    }
    open.is_empty()
}

fn text_file(r: &mut Bytes) -> Option<String> {
    let flags = r.u32()?;
    let own = r.u16()?;
    let first = r.u32()?;
    let (decimal, thousands) = (r.u8()?, r.u8()?);
    let file = r.wide()?;
    let mut out = String::from("<textPr");
    let kind = (flags & 3) as usize;
    let name = FILE_TYPES.get(kind)?;
    if kind != 1 {
        out += &attr("fileType", name);
    }
    let page = (flags >> 2 & 0x3FF) as usize;
    if page != usual_page(kind) && (page, kind) != (0, 0) {
        out += &attr("codePage", CODE_PAGES.get(page).filter(|p| **p != 0)?);
    }
    if first != 1 {
        out += &attr("firstRow", first);
    }
    out += &text_attr("sourceFile", &file);
    out += &said(TEXT, flags.into());
    for (name, letter, usual) in [("decimal", decimal, b'.'), ("thousands", thousands, b',')] {
        if letter != usual {
            out += &text_attr(name, &char::from(letter).to_string());
        }
    }
    let qualifier = (flags >> QUALIFIER & 3).min(2);
    if qualifier != 0 {
        out += &attr("qualifier", QUALIFIERS[qualifier as usize]);
    }
    if flags >> OWN_LETTER & 1 != 0 {
        out += &text_attr("delimiter", &char::from_u32(own.into())?.to_string());
    }
    Some(out + ">")
}

/// A value of a query that is given when it runs. Its element is closed by
/// the record's end.
fn parameter(r: &mut Bytes, out: &mut String, pieces: &mut Vec<Piece>) -> Option<()> {
    let flags = r.u8()?;
    r.u8()?;
    let sql = r.i16()?;
    let more = r.u32()?;
    out.push_str("<parameter");
    *out += &text_attr("name", &r.wide()?);
    if sql != 0 {
        *out += &attr("sqlType", sql);
    }
    *out += &flag("refreshOnChange", flags & 8 != 0);
    match flags & 7 {
        0 => {
            if more & 1 != 0 {
                *out += &text_attr("prompt", &r.wide()?);
            }
        }
        1 => {
            *out += r#" parameterType="value""#;
            *out += &match more {
                1 => attr("double", Some(r.f64()?).filter(|v| v.is_finite())?),
                2 => text_attr("string", &r.wide()?),
                4 => attr("boolean", r.u8()? & 1),
                0x800 => {
                    let value = r.f64()?;
                    let whole = value as i32;
                    attr("integer", Some(whole).filter(|w| f64::from(*w) == value)?)
                }
                _ => return None,
            };
        }
        2 => {
            let (tokens, extra) = (sized(r)?.to_vec(), sized(r)?.to_vec());
            pieces.push(Piece::Xml(std::mem::take(out)));
            pieces.push(Piece::Cell(tokens, extra));
        }
        _ => return None,
    }
    Some(())
}

/// A query table part; `None` when it is damaged or has none of the
/// connections `there`.
pub(super) fn query_table(part: &[u8], there: &HashSet<u32>) -> Option<String> {
    let mut out = String::new();
    let mut fields = Vec::new();
    let mut deleted = Vec::new();
    let mut refresh = None;
    let mut sorting: Option<Sorting> = None;
    let mut sorted = String::new();
    let mut ended = false;
    for (kind, mut r) in super::known(part) {
        if ended || out.is_empty() && kind != 447 {
            return None;
        }
        match kind {
            447 if out.is_empty() => {
                let flags = r.u32()?;
                let format = r.u16()?;
                let connection = r.u32()?;
                if !there.contains(&connection) {
                    return None;
                }
                out = format!("{DECLARATION}<queryTable {MAIN}");
                out += &text_attr("name", &r.wide()?);
                out += &said(QUERY, flags.into());
                let grows = GROWTH.get((flags >> GROWS & 3) as usize)?;
                if *grows != GROWTH[1] {
                    out += &attr("growShrinkType", grows);
                }
                out += &attr("connectionId", connection);
                out += &attr("autoFormatId", format);
                for (bit, name) in APPLIED {
                    out += &attr(name, flags >> bit & 1);
                }
                out += ">";
            }
            449 if refresh.is_none() => {
                let flags = r.u16()?;
                let next = r.u32()?;
                let (left, right) = (r.u16()?, r.u16()?);
                let mut tag = said(REFRESH, flags.into());
                tag += &attr("nextId", next);
                for (name, value) in [
                    ("minimumVersion", flags >> 5 & 31),
                    ("unboundColumnsLeft", left),
                    ("unboundColumnsRight", right),
                ] {
                    if value != 0 {
                        tag += &attr(name, value);
                    }
                }
                refresh = Some(tag);
            }
            457 => {
                let flags = r.u32()?;
                let (id, column) = (r.u32()?, r.u32()?);
                let mut tag = format!("<queryTableField{}", attr("id", id));
                if flags & 16 != 0 {
                    tag += &text_attr("name", &r.wide()?);
                }
                tag += &said(FIELD, flags.into());
                if column != 0 {
                    tag += &attr("tableColumnId", column);
                }
                fields.push(tag + "/>");
            }
            453 => deleted.push(format!("<deletedField{}/>", text_attr("name", &r.wide()?))),
            530 => sorting = Some(Sorting::new(&mut r)?),
            532 => sorting.as_mut()?.key(&mut r, false),
            531 => sorted = sorting.take().filter(|s| !s.broken)?.xml(),
            448 => ended = true,
            450 | 451 | 452 | 454 | 455 | 456 | 458 | 533 => {}
            _ => return None,
        }
    }
    if !ended {
        return None;
    }
    if let Some(refresh) = refresh {
        let _ = write!(
            out,
            r#"<queryTableRefresh{refresh}><queryTableFields count="{}">{}</queryTableFields>"#,
            fields.len(),
            fields.concat()
        );
        if !deleted.is_empty() {
            let _ = write!(
                out,
                r#"<queryTableDeletedFields count="{}">{}</queryTableDeletedFields>"#,
                deleted.len(),
                deleted.concat()
            );
        }
        out += &sorted;
        out += "</queryTableRefresh>";
    } else if !fields.is_empty() || !deleted.is_empty() || !sorted.is_empty() {
        return None;
    }
    Some(out + "</queryTable>")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record: its number, and its size and data.
    fn record(kind: u16, data: &[u8]) -> Vec<u8> {
        let mut out = if kind < 128 {
            vec![kind as u8]
        } else {
            vec![kind as u8 | 128, (kind >> 7) as u8]
        };
        out.extend([data.len() as u8 & 127 | 128, (data.len() >> 7) as u8]);
        out.extend(data);
        out
    }

    fn wide(text: &str) -> Vec<u8> {
        let mut out = (text.len() as u32).to_le_bytes().to_vec();
        out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        out
    }

    /// The connection `id` of `kind`, called `c`, with `inner`.
    fn one(id: u8, kind: u8, inner: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut head = vec![8, 5, 2, 0, 0, 0, 0, 0, 8, 0, kind, 0, 0, 0, 1, 0, 0, 0];
        head.extend([id, 0, 0, 0, 0]);
        head.extend(wide("c"));
        let mut out = record(201, &head);
        for (kind, data) in inner {
            out.extend(record(*kind, data));
        }
        out.extend(record(202, &[]));
        out
    }

    fn read(part: &[u8]) -> (String, usize, bool) {
        let mut all = Connections::read("a", part);
        let (count, lost) = (all.ids.len(), all.lost);
        (all.xml(|_, _| None), count, lost)
    }

    /// Cells the data model has: as Excel saved them.
    #[test]
    fn cells_of_the_data_model_are_read() {
        let mut named = vec![0; 5];
        named.extend(wide("Figs"));
        let mut cells = vec![0; 4];
        cells.extend(wide("_xlcn.Figs1"));
        let inner = [
            (35, vec![3, 15, 0, 0]),
            (2109, named),
            (2116, cells),
            (2110, vec![]),
            (36, vec![]),
        ];
        let (xml, count, lost) = read(&one(2, 102, &inner));
        assert_eq!((count, lost), (1, false));
        assert!(
            xml.contains(r#"<x15:connection id="Figs"><x15:rangePr sourceName="_xlcn.Figs1"/></x15:connection></ext></extLst></connection>"#),
            "{xml}"
        );
    }

    /// The part stays one that can be read, whatever its records are.
    #[test]
    fn records_out_of_their_place_leave_out_their_connection() {
        let page = vec![0, 0, 0, 0, 0];
        let odd: [&[(u16, Vec<u8>)]; 8] = [
            // Not ended, or not begun.
            &[(261, page.clone())],
            &[(262, vec![])],
            // Ended inside something else, or by another end.
            &[
                (261, page.clone()),
                (263, vec![]),
                (262, vec![]),
                (264, vec![]),
            ],
            &[(265, vec![1, 0, 0, 0]), (204, vec![])],
            // Twice, in the wrong thing, and not known.
            &[
                (261, page.clone()),
                (262, vec![]),
                (261, page),
                (262, vec![]),
            ],
            &[(26, vec![1, 0, 0, 0])],
            &[(999, vec![])],
            // It says less than it should.
            &[(203, vec![1]), (204, vec![])],
        ];
        for (at, inner) in odd.iter().enumerate() {
            let mut part = one(1, 4, inner);
            part.extend(one(2, 4, &[]));
            let (xml, count, lost) = read(&part);
            assert_eq!((count, lost), (1, true), "{at}");
            assert!(!xml.contains(r#"id="1""#), "{at}: {xml}");
        }
        // Two of one number, and one without.
        let twice = [one(1, 4, &[]), one(1, 4, &[]), one(0, 4, &[])].concat();
        let (_, count, lost) = read(&twice);
        assert_eq!((count, lost), (1, true));
    }

    #[test]
    fn a_query_table_goes_with_its_connection() {
        let mut head = vec![0x49, 0x9A, 4, 0, 16, 0, 7, 0, 0, 0];
        head.extend(wide("q"));
        let part = [record(447, &head), record(448, &[])].concat();
        assert!(query_table(&part, &HashSet::from([7])).is_some());
        assert_eq!(query_table(&part, &HashSet::from([1])), None);
        assert_eq!(
            query_table(&part[..part.len() - 4], &HashSet::from([7])),
            None
        );
    }
}
