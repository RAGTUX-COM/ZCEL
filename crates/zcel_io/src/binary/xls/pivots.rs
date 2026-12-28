//! PivotTables and their caches ([MS-XLS] 2.1.7.12, 2.1.7.20.3 and 2.2.5).
//! A cache is a stream of its own that the workbook's records name; a table
//! is a run of records on its sheet, and what is newer than Excel 2003 comes
//! after it in records that each say of which class and kind they are.
//!
//! .xlsb has the same settings with the same meanings, so what is here
//! rewrites the records as .xlsb's, and its reader (`xlsb/pivots.rs`) makes
//! the parts of them. A table is read whole or not at all, as there.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::super::formula::Refs;
use super::super::reader::Bytes;
use super::super::xlsb::pivots as wide;
use super::super::xlsb::write::records::{Put, Records as Made};
use super::{Converter, OFFICE, Pieces, Record, Records, XML, external_path, read_range};
use super::{escape, relationships};
use crate::package::pivots::cache_date;

/// What is said of tables that cannot be read.
pub(super) const LOST: &str = "PivotTables, whose cells are plain values now,";
const SETTINGS: &str = "some settings of PivotTables";

/// The storage the caches are in.
pub(super) const STORAGE: &str = "/_SX_DB_CUR";

/// The most caches read; a table names its cache in fifteen bits.
const MOST_CACHES: usize = 1 << 15;
/// The most fields of a cache, whose numbers have as many bits.
const MOST_FIELDS: usize = 1 << 15;

/// No item: what a total is of.
pub(super) const NO_ITEM: u16 = 0x7FFF;
/// The version whose tables have the newer records.
pub(super) const NEW: u8 = 3;
/// The place of the values among the fields of an axis.
pub(super) const VALUES: i16 = -2;
/// The items before and after another, and all of them, as places here and
/// in .xlsb.
pub(super) const RELATIVE: [(u16, u32); 3] = [
    (0x7FFB, 0x0010_00FC),
    (0x7FFC, 0x0010_00FD),
    (0x7FFD, wide::ALL_ITEMS),
];

/// Where each setting of a table is among .xlsb's flags, by its bit in the
/// first record, in the one after the table's lines, and in the newer ones.
pub(super) const OF_VIEW: &[(u32, u32)] = &[
    (0, 37),
    (1, 38),
    (3, 32),
    (4, 48),
    (5, 49),
    (6, 50),
    (7, 51),
    (8, 52),
    (9, 53),
];
pub(super) const OF_EXTRAS: &[(u32, u32)] = &[
    (0, 35),
    (16, 28),
    (17, 29),
    (18, 30),
    (19, 31),
    (20, 42),
    (21, 33),
    (22, 34),
    (23, 36),
];
/// What a table remembers since Excel 2000, and how it is printed.
pub(super) const OF_TAG: &[(u32, u32)] = &[(1, 25), (3, 26), (4, 27)];
pub(super) const OF_PRINT: &[(u32, u32)] = &[(1, 39), (5, 41)];
/// Those of Excel 2007, beside the twelve from bit 20 on, which are said
/// again from bit 12 on in the record of Excel 2002.
pub(super) const OF_2007: &[(u32, u32)] = &[
    (0, 56),
    (1, 57),
    (2, 58),
    (3, 59),
    (4, 60),
    (5, 61),
    (6, 64),
    (7, 65),
    (8, 68),
    (10, 70),
];
/// The settings of a field, and of an item.
pub(super) const OF_FIELD: &[(u32, u32)] = &[
    (0, 5),
    (1, 0),
    (2, 1),
    (3, 2),
    (4, 3),
    (7, 9),
    (9, 12),
    (10, 13),
    (11, 14),
    (12, 15),
    (14, 11),
    (15, 16),
    (21, 6),
    (22, 7),
    (23, 8),
];
pub(super) const OF_ITEM: &[(u32, u32)] = &[(0, 0), (1, 1), (3, 2), (4, 3)];
/// Those of a cache.
pub(super) const OF_CACHE: &[(u32, u32)] = &[(0, 0), (1, 1), (2, 2), (3, 3), (4, 5), (5, 4)];
/// What a rule is about, by the bits of the record.
pub(super) const OF_RULE: &[(u32, u32)] = &[(9, 0), (10, 1), (11, 2), (12, 3)];

/// `flags` with each bit at the place the list has for it.
fn moved(flags: u32, list: &[(u32, u32)]) -> u128 {
    list.iter()
        .filter(|(from, _)| flags >> from & 1 != 0)
        .fold(0, |out, (_, to)| out | 1 << to)
}

/// The classes of the newer records.
pub(super) mod class {
    pub const VIEW: u8 = 0;
    pub const FIELD: u8 = 1;
    pub const CACHE: u8 = 3;
    pub const RULE: u8 = 0x0C;
    pub const FILTER: u8 = 0x0D;
    pub const SORT: u8 = 0x12;
    pub const FIELD_2007: u8 = 0x17;
    pub const CONDITIONS: u8 = 0x1A;
    pub const CONDITION: u8 = 0x1B;
    pub const FILTERS: u8 = 0x1C;
    pub const ADVANCED: u8 = 0x1D;
}

/// The kind of a newer record that ends its class, and of the one that says
/// from which version on what follows is.
pub(super) const LAST: u8 = 0xFF;
pub(super) const SINCE: u8 = 1;

/// A record that is newer than the format: its class, its kind, and what
/// it says.
struct Newer<'a> {
    class: u8,
    kind: u8,
    data: &'a [u8],
}

fn newer(data: &[u8]) -> Option<Newer<'_>> {
    let mut r = Bytes(data);
    r.take(4)?;
    Some(Newer {
        class: r.u8()?,
        kind: r.u8()?,
        data: r.0,
    })
}

/// Newer records, one after another.
struct List<'a>(std::iter::Peekable<std::vec::IntoIter<Newer<'a>>>);

impl<'a> List<'a> {
    fn next(&mut self) -> Option<Newer<'a>> {
        self.0.next()
    }

    /// The next one, if it is of this class and kind.
    fn is(&mut self, class: u8, kind: u8) -> Option<Bytes<'a>> {
        let next = self.0.next_if(|n| n.class == class && n.kind == kind)?;
        Some(Bytes(next.data))
    }

    /// Passes over the rest of `class` and what is within.
    fn end(&mut self, class: u8) -> Option<()> {
        loop {
            let next = self.next()?;
            if next.class == class && next.kind == LAST {
                return Some(());
            }
        }
    }

    /// A text of any length, which goes on in further records of its kind.
    fn text(&mut self, first: &Newer<'a>) -> Option<String> {
        let mut r = Bytes(first.data);
        let whole = r.u32()? as usize;
        r.u16()?;
        let mut out = super::text(&mut r)?;
        let mut size = out.encode_utf16().count();
        while size < whole {
            let mut r = self.is(first.class, first.kind)?;
            r.take(6)?;
            let more = super::text(&mut r)?;
            size += more.encode_utf16().count();
            out += &more;
            if more.is_empty() {
                return None;
            }
        }
        Some(out)
    }
}

/// Text of which the length came before, none for the longest there is.
fn counted(r: &mut Bytes, size: u16) -> Option<Option<String>> {
    if size == u16::MAX {
        return Some(None);
    }
    r.chars(size.into()).map(Some)
}

// Rules: the cells of a table that something is about.

/// A field a rule speaks of, and its items.
pub(super) struct Named {
    pub field: u32,
    pub subtotals: u16,
    pub selected: bool,
    pub items: Vec<u32>,
}

/// The cells of a table a format, a sort or a formula is about.
pub(super) struct Rule {
    pub field: i32,
    pub kind: u8,
    pub flags: u8,
    pub axis: u8,
    pub position: u8,
    pub offset: Option<[u8; 4]>,
    pub names: Vec<Named>,
}

impl Rule {
    fn put(&self, out: &mut Made) {
        let mut data = Vec::new();
        data.i32(self.field);
        data.extend([self.kind, self.flags | u8::from(self.offset.is_some()) << 6]);
        data.u16(u16::from(self.axis) | u16::from(self.position) << 4);
        if let Some(offset) = self.offset {
            data.range(offset.map(u32::from));
        }
        out.put(247, &data);
        if !self.names.is_empty() {
            out.put(249, &(self.names.len() as u32).to_le_bytes());
            for name in &self.names {
                let mut data = Vec::new();
                data.u32(name.field);
                data.u32(name.items.len() as u32);
                data.u16(name.subtotals.max(1));
                data.push(name.selected.into());
                out.put(251, &data);
                for item in &name.items {
                    out.put(382, &item.to_le_bytes());
                    out.mark(383);
                }
                out.mark(252);
            }
            out.mark(250);
        }
        out.mark(248);
    }

    /// One in the records of Excel 97, the first of them `r`.
    fn older(r: &mut Bytes, run: &mut Run) -> Option<Self> {
        let (position, field) = (r.u8()?, r.u8()?);
        let flags = r.u16()?;
        r.u16()?;
        let count = r.u16()?;
        let offset = if flags >> 8 & 1 != 0 {
            Some([r.u8()?, r.u8()?, r.u8()?, r.u8()?])
        } else {
            None
        };
        let axis = (flags & 0xF) as u8;
        // Those of a cache say nothing of how a table is laid out.
        let of_cache = flags >> 14 & 1 != 0;
        let mut bits = moved(flags.into(), OF_RULE) as u8;
        bits |= if of_cache {
            1 << 4
        } else {
            u8::from(bits & 2 == 0) << 7
        };
        let mut names = Vec::new();
        for _ in 0..count {
            let mut r = run.take(0x00F2)?;
            r.u16()?;
            let field = r.u16()?;
            let subtotals = r.u16()?;
            let count = r.u16()?;
            let mut items = Vec::new();
            if count > 0 {
                let mut r = run.take(0x00F5)?;
                for _ in 0..count {
                    items.push(r.u16()?.into());
                }
            }
            names.push(Named {
                field: match field & 0x3FF {
                    0x3FE => VALUES as u32,
                    field => field.into(),
                },
                subtotals,
                selected: field >> 10 & 1 != 0,
                items,
            });
        }
        let field = match field {
            0xFF => -1,
            0xFE => VALUES.into(),
            field => field.into(),
        };
        Some(Self {
            field,
            kind: (flags >> 4 & 0xF) as u8,
            flags: bits,
            axis,
            position,
            offset,
            names,
        })
    }

    /// One in the records of Excel 2007.
    fn newer(list: &mut List) -> Option<Self> {
        list.is(class::RULE, 0)?;
        let mut r = list.is(class::RULE, 0x13)?;
        r.take(6)?;
        let flags = r.u32()?;
        let more = r.u16()?;
        let offset = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
        let count = r.u32()?;
        let (position, field) = (r.i32()?, r.i32()?);
        let mut names = Vec::new();
        for _ in 0..count {
            list.is(class::FILTER, 0)?;
            let mut r = list.is(class::FILTER, 0x14)?;
            r.take(6)?;
            let bits = r.u16()?;
            let subtotals = r.u16()?;
            r.i32()?;
            let field = r.u32()?;
            let count = r.u32()?;
            let mut items = Vec::new();
            if count > 0 {
                let mut r = list.is(class::FILTER, 0x15)?;
                r.take(6)?;
                for _ in 0..count {
                    items.push(r.u16()?.into());
                }
            }
            list.is(class::FILTER, LAST)?;
            names.push(Named {
                field,
                subtotals,
                selected: bits >> 4 & 1 != 0,
                items,
            });
        }
        list.is(class::RULE, LAST)?;
        let mut bits = moved(flags, OF_RULE) as u8;
        bits |= u8::from(more >> 1 & 1 != 0) << 5 | u8::from(flags >> 16 & 1 != 0) << 7;
        Some(Self {
            field,
            kind: (flags >> 4 & 0xF) as u8,
            flags: bits,
            axis: 0,
            position: u8::try_from(position).unwrap_or(0xFF),
            offset: (flags >> 8 & 1 != 0).then_some(offset),
            names,
        })
    }
}

// The tables.

/// The records of a table and those that go with it.
struct Run<'a, 'b> {
    list: std::iter::Peekable<std::slice::Iter<'b, Whole<'a>>>,
}

/// A record with those that continue it, put together.
type Whole<'a> = (u16, std::borrow::Cow<'a, [u8]>);

impl<'b> Run<'_, 'b> {
    /// The next record, if it is of this kind.
    fn take(&mut self, kind: u16) -> Option<Bytes<'b>> {
        let next = self.list.next_if(|(k, _)| *k == kind)?;
        Some(Bytes(&next.1))
    }
}

/// Whether records of this kind go with a table.
fn is_of_view(kind: u16) -> bool {
    matches!(
        kind,
        0x00B0..=0x00B2 | 0x00B4..=0x00B6 | 0x00C5 | 0x00F0..=0x00F5 | 0x00F7 | 0x00FB | 0x0100
            | 0x0802..=0x0810 | 0x0864
    )
}

/// A table of a sheet, as a part.
pub(super) struct Table {
    /// Its cache's place among the workbook's.
    pub cache: usize,
    name: String,
    pub xml: String,
    /// The columns that charts draw: the items each is of, by their fields.
    drawn: Vec<Vec<(i32, i32)>>,
    /// The orders of the conditional formats that are of it.
    pub rules: Vec<u32>,
}

impl Table {
    /// Adds the formats that the `charts` of this table on `sheet` give
    /// their series. The records have none, as the chart has a series for
    /// each column.
    pub(super) fn add_charts(&mut self, sheet: &str, charts: &[(String, usize)]) {
        let own = format!("{sheet}!{}", self.name);
        let mut out = String::new();
        let (mut count, mut next) = (0, 0);
        for (chart, (_, series)) in charts.iter().filter(|(t, _)| *t == own).enumerate() {
            if *series != self.drawn.len() {
                continue;
            }
            next = chart + 1;
            for (format, items) in self.drawn.iter().enumerate() {
                count += 1;
                let _ = write!(
                    out,
                    r#"<chartFormat chart="{chart}" format="{format}" series="1"><pivotArea type="data" outline="0" fieldPosition="0"><references count="{}">"#,
                    items.len()
                );
                for (field, item) in items {
                    let _ = write!(
                        out,
                        r#"<reference field="{}" count="1" selected="0"><x v="{item}"/></reference>"#,
                        *field as u32
                    );
                }
                out += "</references></pivotArea></chartFormat>";
            }
        }
        // They come before what a table without a server's cube has after
        // its fields and formats.
        let place = [
            "<pivotTableStyleInfo",
            "<filters",
            "<extLst",
            "</pivotTableDefinition>",
        ]
        .iter()
        .find_map(|start| self.xml.find(start));
        if let Some(place) = place.filter(|_| count > 0) {
            let list = format!(r#"<chartFormats count="{count}">{out}</chartFormats>"#);
            self.xml.insert_str(place, &list);
            let start = "<pivotTableDefinition";
            if let Some(at) = self.xml.find(start) {
                let next = format!(r#" chartFormat="{next}""#);
                self.xml.insert_str(at + start.len(), &next);
            }
        }
    }
}

/// The columns among `lines` that charts draw: each item but the headings
/// of a group whose items follow. The items are in the order that formats
/// name them, the value first.
fn drawn(lines: &[Line], fields: &[i16]) -> Vec<Vec<(i32, i32)>> {
    let values = i32::from(VALUES);
    let mut out = Vec::new();
    for (i, (kind, items)) in lines.iter().enumerate() {
        let next = lines.get(i + 1);
        let is_heading =
            next.is_some_and(|(k, n)| *k == 0 && n.len() > items.len() && n.starts_with(items));
        if *kind != 0 || is_heading {
            continue;
        }
        let mut of: Vec<(i32, i32)> = (fields.iter().map(|f| i32::from(*f)))
            .zip(items.iter().copied())
            .filter(|(_, item)| *item != NOTHING)
            .collect();
        if !fields.iter().any(|f| i32::from(*f) == values) {
            of.push((values, 0));
        }
        of.sort_by_key(|(field, _)| *field);
        out.push(of);
    }
    // One without fields across has a column all the same.
    if fields.is_empty() {
        out = vec![vec![(values, 0)]];
    }
    out
}

/// The tables on a sheet with the records `stream`, whose caches are read.
pub(super) fn tables(stream: &[u8], book: &mut Converter) -> Vec<Table> {
    let mut runs: Vec<Vec<Whole>> = Vec::new();
    let mut within = false;
    for record in super::substream(stream) {
        within = record.kind == 0x00B0 || within && is_of_view(record.kind);
        if record.kind == 0x00B0 {
            runs.push(Vec::new());
        }
        if within && let Some(run) = runs.last_mut() {
            run.push((record.kind, super::joined(record.data, &record.more)));
        }
    }
    let mut out = Vec::new();
    for run in runs {
        let mut unknown = false;
        let looks = book.out.conditional.len();
        match table(&run, book, &mut unknown) {
            Some(table) => {
                if unknown {
                    book.lose(SETTINGS);
                }
                out.push(table);
            }
            None => {
                book.out.conditional.truncate(looks);
                book.lose(LOST);
            }
        }
    }
    out
}

/// A field of a table as its records come, .xlsb's flags.
#[derive(Default)]
struct Field {
    axis: u8,
    look: u32,
    flags: u32,
    shown: i32,
    rank: i32,
    format: u32,
    name: Option<String>,
    subtotal: Option<String>,
    items: Made,
    count: u32,
    sort: Option<Rule>,
    /// The value it is sorted by, where only the older records say it.
    sorted_by: i16,
}

impl Field {
    fn read(run: &mut Run) -> Option<Self> {
        let mut r = run.take(0x00B1)?;
        let axis = r.u16()?;
        r.u16()?;
        let subtotals = r.u16()?;
        r.u16()?;
        let size = r.u16()?;
        let mut out = Self {
            axis: (axis & 0xF) as u8,
            look: u32::from(subtotals & 0xFFF),
            name: counted(&mut r, size)?,
            ..Self::default()
        };
        while let Some(mut r) = run.take(0x00B2) {
            let kind = u8::try_from(r.u16()?).ok()?;
            let flags = r.u16()?;
            let place = r.i16()?;
            let size = r.u16()?;
            let name = counted(&mut r, size)?;
            let mut data = vec![kind];
            data.u16(moved(flags.into(), OF_ITEM) as u16 | u16::from(name.is_some()) << 4);
            data.i32(place.into());
            if let Some(name) = name {
                data.wide(&name);
            }
            out.items.put(282, &data);
            out.items.mark(281);
            out.count += 1;
        }
        let mut r = run.take(0x0100)?;
        let flags = r.u32()?;
        out.flags = moved(flags, OF_FIELD) as u32 | u32::from(flags >> 5 & 1 == 0) << 4;
        out.shown = (flags >> 24) as i32;
        out.sorted_by = r.i16()?;
        out.rank = r.i16()?.into();
        out.format = r.u16()?.into();
        // Files of Excel 97 may end here.
        let size = r.u16().unwrap_or(u16::MAX);
        r.take(8);
        out.subtotal = counted(&mut r, size)?;
        Some(out)
    }

    fn put(&self, out: &mut Made) {
        let mut look = self.look;
        look |= u32::from(self.name.is_some()) << 21 | u32::from(self.subtotal.is_some()) << 22;
        let mut data = vec![self.axis];
        data.extend(&look.to_le_bytes()[..3]);
        data.u32(self.format);
        data.u32(self.flags);
        data.i32(self.shown);
        data.i32(self.rank);
        for text in [&self.name, &self.subtotal].into_iter().flatten() {
            data.wide(text);
        }
        out.put(285, &data);
        if self.count > 0 {
            out.put(283, &self.count.to_le_bytes());
            out.0.extend(&self.items.0);
            out.mark(284);
        }
        let older = || {
            let place = u32::try_from(self.sorted_by).ok()?;
            Some(Rule {
                field: -1,
                kind: 1,
                flags: 0,
                axis: 0,
                position: 0,
                offset: None,
                names: vec![Named {
                    field: VALUES as u32,
                    subtotals: 1,
                    selected: false,
                    items: vec![place],
                }],
            })
        };
        let sorted = self.flags >> wide::SORTED[0] & 1 != 0;
        if sorted {
            let made = older().filter(|_| self.sort.is_none());
            if let Some(rule) = self.sort.as_ref().or(made.as_ref()) {
                out.mark(459);
                rule.put(out);
                out.mark(460);
            }
        }
        out.mark(286);
    }
}

/// What the newer records say of a table.
#[derive(Default)]
struct Extras {
    created: u8,
    flags: u128,
    style: Option<(u16, Option<String>)>,
    /// What the headings of a compact table's rows and columns are called.
    headings: [Option<String>; 2],
    conditions: Made,
    /// The orders of the formats.
    rules: Vec<u32>,
    filters: Made,
    filter_count: usize,
    unknown: bool,
}

impl Extras {
    /// Reads them, with what they say of `fields`.
    fn read(list: &mut List, fields: &mut [Field]) -> Option<Self> {
        let mut out = Self {
            // A table of Excel 2000 says nothing of it, and does not show
            // where fields can be dropped.
            flags: 1 << 24,
            style: Some((1 << 1 | 1 << 4 | 1 << 5, None)),
            ..Self::default()
        };
        let (mut place, mut of_2002) = (0, 0);
        while let Some(next) = list.next() {
            let mut r = Bytes(next.data);
            match (next.class, next.kind) {
                (class::VIEW, 0) => drop(list.text(&next)?),
                (class::VIEW, 2) => {
                    out.created = r.u8()?;
                    let flags = r.u32()?;
                    out.flags = u128::from(flags & 0x00FF_FFFF);
                }
                (class::VIEW, 0x19) => {
                    let flags = r.u32()?;
                    out.flags &= 0xFFF;
                    out.flags |= moved(flags, OF_2007) | u128::from(flags >> 20) << 12;
                }
                (class::VIEW, 0x1E) => {
                    r.take(6)?;
                    let flags = r.u16()? & 0x3E;
                    let size = r.u16()?;
                    let name = r.utf16(size.into())?;
                    out.style = Some((flags, Some(name).filter(|n| !n.is_empty())));
                }
                (class::VIEW, kind @ (0x21 | 0x22)) => {
                    out.headings[usize::from(kind - 0x21)] = Some(list.text(&next)?);
                }
                (class::VIEW, SINCE) => {}
                (class::VIEW, LAST) => return Some(out),
                (class::FIELD, 0) => {
                    list.text(&next)?;
                    // Before the field's newer records, in a table that has
                    // those; the fields without this one have only them.
                    of_2002 = of_2002.max(place) + 1;
                    let field = fields.get_mut(of_2002 - 1)?;
                    if let Some(mut r) = list.is(class::FIELD, 2) {
                        field.look |= (r.u32()? & 1) << 17;
                    }
                    list.end(class::FIELD)?;
                }
                (class::FIELD_2007, 0) => {
                    list.text(&next)?;
                    let field = fields.get_mut(place)?;
                    place += 1;
                    out.unknown |= more_of_field(list, field)?;
                }
                (class::CONDITIONS, 0) => {
                    let count = r.u32()?;
                    for _ in 0..count {
                        out.condition(list)?;
                    }
                    list.is(class::CONDITIONS, LAST)?;
                }
                (class::FILTERS, 0) => {
                    let count = r.u32()?;
                    for _ in 0..count {
                        out.filter(list, fields)?;
                    }
                    list.is(class::FILTERS, LAST)?;
                }
                _ => {
                    out.unknown = true;
                    if next.kind == 0 {
                        list.end(next.class)?;
                    }
                }
            }
        }
        Some(out)
    }

    fn condition(&mut self, list: &mut List) -> Option<()> {
        let mut r = list.is(class::CONDITION, 0x35)?;
        r.take(6)?;
        self.conditions.put(558, r.take(12)?);
        let count = r.u32()?;
        let mut order = Bytes(self.conditions.0.last_chunk::<4>()?);
        self.rules.push(order.u32()?);
        self.conditions.put(641, &count.to_le_bytes());
        for _ in 0..count {
            Rule::newer(list)?.put(&mut self.conditions);
        }
        self.conditions.mark(642);
        self.conditions.mark(559);
        list.is(class::CONDITION, LAST).map(drop)
    }

    fn filter(&mut self, list: &mut List, fields: &mut [Field]) -> Option<()> {
        let id = list.is(class::ADVANCED, 0)?.u32()?;
        let mut r = list.is(class::ADVANCED, 0x38)?;
        r.take(6)?;
        let (field, property, kind) = (r.u32()?, r.i32()?, r.u32()?);
        r.i32()?;
        let (measure, hierarchy) = (r.i32()?, r.i32()?);
        if hierarchy > 0 {
            return None;
        }
        // Texts and dates have none: the record says the first all the same.
        let measured = matches!(kind, 1..=3 | 18..=25);
        if measured && let Some(field) = fields.get_mut(field as usize) {
            field.flags |= 1 << 17;
        }
        let mut texts: [Option<String>; 4] = Default::default();
        let mut compared: [Option<String>; 2] = Default::default();
        let mut found = None;
        loop {
            let next = list.next().filter(|n| n.class == class::ADVANCED)?;
            match next.kind {
                0x2F => texts[0] = Some(list.text(&next)?),
                0x39 => texts[1] = Some(list.text(&next)?),
                0x3A => texts[2] = Some(list.text(&next)?),
                0x3B => texts[3] = Some(list.text(&next)?),
                0x3D => compared[0] = Some(list.text(&next)?),
                0x3E => compared[1] = Some(list.text(&next)?),
                0x3C => {
                    let mut r = Bytes(next.data);
                    r.take(6)?;
                    found = Some((r.u32()?, r.u32()?, Bytes(r.take(28)?)));
                }
                LAST => break,
                _ => return None,
            }
        }
        let mut data = Vec::new();
        data.u32(field);
        data.i32(property);
        data.u32(kind);
        data.i32(-1);
        data.u32(id);
        data.i32(if measured { measure } else { -1 });
        data.i32(-1);
        let there = |at: usize| u16::from(texts[at].is_some()) << at;
        data.u16((0..4).map(there).sum());
        texts.iter().flatten().for_each(|text| data.wide(text));
        self.filters.put(601, &data);
        if let Some((kind, count, r)) = found {
            condition_of(kind, count, r, &compared, &mut self.filters)?;
        }
        self.filters.mark(602);
        self.filter_count += 1;
        Some(())
    }
}

/// What a filter compares with, as the filter of a column.
fn condition_of(
    kind: u32,
    count: u32,
    mut r: Bytes,
    texts: &[Option<String>; 2],
    out: &mut Made,
) -> Option<()> {
    let mut data = Vec::new();
    data.range([0; 4]);
    out.put(161, &data);
    out.put(163, &[0; 6]);
    match kind {
        3 => {
            let by = r.u32()?;
            let top = r.u16()? & 1;
            let many = r.f64()?;
            let mut data = vec![top as u8 | u8::from(by == 2) << 1 | 1 << 2];
            data.f64(many);
            data.f64(many);
            out.put(170, &data);
        }
        8..=0x27 => {
            let mut data = Vec::new();
            data.u32(kind);
            data.push(0);
            data.f64(0.);
            data.f64(0.);
            out.put(171, &data);
        }
        _ if count > 0 => {
            let mut both = Vec::new();
            for text in texts.iter().take(count as usize) {
                let head = [r.u8()?, r.u8()?];
                let value: [u8; 8] = r.take(8)?.try_into().ok()?;
                both.push((head, value, text));
            }
            if count < 2 {
                r.take(10)?;
            }
            let and = r.u32()? == 1 && count == 2;
            // One text that has to be the whole one is picked from a list.
            if let [([6, 2], [1, ..], Some(text))] = &both[..] {
                out.put(165, &0_u32.to_le_bytes());
                let mut data = Vec::new();
                data.wide(text);
                out.put(167, &data);
                out.mark(166);
            } else {
                out.put(172, &u32::from(and).to_le_bytes());
                for (head, value, text) in both {
                    let mut data = head.to_vec();
                    data.extend(value);
                    if head[0] == 6 {
                        data.wide(text.as_deref()?);
                    }
                    out.put(174, &data);
                }
                out.mark(173);
            }
        }
        _ => {}
    }
    out.mark(164);
    out.mark(162);
    Some(())
}

/// What the records of Excel 2007 say more of a field; whether there is
/// something among it that is not read.
fn more_of_field(list: &mut List, field: &mut Field) -> Option<bool> {
    let mut unknown = false;
    loop {
        let next = list.next()?;
        let mut r = Bytes(next.data);
        match (next.class, next.kind) {
            (class::FIELD_2007, 0x19) => {
                let flags = r.u32()?;
                field.look |= (flags >> 3 & 1) << 20;
                field.flags |= (flags >> 5 & 1) << 18;
            }
            (class::FIELD_2007, SINCE) => {}
            (class::FIELD_2007, 0x37) => {
                field.shown = i32::try_from(r.u32()?).ok()?;
            }
            (class::SORT, 0) => {
                let [sorted, ascending] = wide::SORTED;
                field.flags =
                    field.flags & !(1 << ascending) | 1 << sorted | (r.u32()? & 1) << ascending;
                field.sort = Some(Rule::newer(list)?);
                list.is(class::SORT, LAST)?;
            }
            (class::FIELD_2007, LAST) => return Some(unknown),
            (class::FIELD_2007, _) => unknown = true,
            _ => return None,
        }
    }
}

fn table(run: &[Whole], book: &mut Converter, unknown: &mut bool) -> Option<Table> {
    let mut run = Run {
        list: run.iter().peekable(),
    };
    let mut r = run.take(0x00B0)?;
    let cells = read_range(&mut r)?;
    let starts = [r.u16()?, r.u16()?, r.u16()?].map(u32::from);
    let cache = usize::from(r.u16()?);
    r.u16()?;
    let axis = r.u16()?;
    let position = r.i16()?;
    let count = usize::from(r.u16()?);
    let [rows, columns, pages, values] = [r.u16()?, r.u16()?, r.u16()?, r.u16()?];
    let lines = [r.u16()?, r.u16()?];
    let flags = r.u16()?;
    let mut format = r.u16()?;
    let sizes = [r.u16()?, r.u16()?];
    let name = r.chars(sizes[0].into())?;
    let caption = r.chars(sizes[1].into())?;
    if book.pivots.fields(cache) != Some(count) {
        return None;
    }

    let mut fields = Vec::new();
    for _ in 0..count {
        fields.push(Field::read(&mut run)?);
    }
    let mut on_axes = [Vec::new(), Vec::new()];
    for (list, count) in on_axes.iter_mut().zip([rows, columns]) {
        if count > 0 {
            let mut r = run.take(0x00B4)?;
            for _ in 0..count {
                list.push(r.i16()?);
            }
        }
    }
    let mut above = Made::default();
    if pages > 0 {
        let mut r = run.take(0x00B6)?;
        for _ in 0..pages {
            let (field, item) = (r.u16()?, r.u16()?);
            r.u16()?;
            let mut data = Vec::new();
            data.u32(field.into());
            data.u32(item_of(item));
            data.i32(-1);
            data.push(0);
            above.put(289, &data);
            above.mark(290);
        }
    }
    let mut summed = Made::default();
    for _ in 0..values {
        let mut r = run.take(0x00C5)?;
        let [field, function, shown] = [r.u16()?, r.u16()?, r.u16()?].map(u32::from);
        let (base, item, format) = (r.i16()?, r.u16()?, r.u16()?);
        let size = r.u16()?;
        let name = counted(&mut r, size)?;
        let mut data = Vec::new();
        data.u32(field);
        data.u32(function);
        data.u32(shown);
        data.i32(base.into());
        data.u32(item_of(item));
        data.u32(format.into());
        data.push(name.is_some().into());
        if let Some(name) = name {
            data.wide(&name);
        }
        summed.put(293, &data);
        summed.mark(294);
    }
    let mut laid = [Made::default(), Made::default()];
    let mut across = Vec::new();
    for (i, out) in laid.iter_mut().enumerate() {
        let mut last = Line::default();
        if lines[i] > 0 {
            let mut r = run.take(0x00B5)?;
            for _ in 0..lines[i] {
                line(&mut r, on_axes[i].len(), &mut last, out)?;
                if i == 1 {
                    across.push(last.clone());
                }
            }
        }
    }

    let mut r = run.take(0x00F1)?;
    let formats = r.u16()?;
    let captions = [r.u16()?, r.u16()?, r.u16()?];
    let selections = r.u16()?;
    let around = [r.u16()?, r.u16()?];
    let extras = r.u32()?;
    let styles = [r.u16()?, r.u16()?, r.u16()?];
    let mut read = |size| counted(&mut r, size);
    let [error, missing, tag] = [read(captions[0])?, read(captions[1])?, read(captions[2])?];
    let [above_style, style, vacated] = [read(styles[0])?, read(styles[1])?, read(styles[2])?];
    for _ in 0..selections {
        run.take(0x00F7)?;
        let mut r = run.take(0x00F0)?;
        Rule::older(&mut r, &mut run)?;
    }
    let mut looks = Made::default();
    for _ in 0..formats {
        let mut r = run.take(0x00FB)?;
        let kind = r.u16()? & 0xF;
        let has_look = r.u16()? != 0;
        let mut r = run.take(0x00F0)?;
        let rule = Rule::older(&mut r, &mut run)?;
        let mut look = u32::MAX;
        if has_look {
            let mut r = run.take(0x00F4)?;
            let xml = book.read_look_and_more(&mut r)?;
            book.out.conditional.push(xml);
            look = book.out.conditional.len() as u32 - 1;
        }
        let mut data = Vec::new();
        data.u16(kind);
        data.u32(look);
        looks.put(303, &data);
        rule.put(&mut looks);
        looks.mark(304);
    }

    let mut bits = moved(flags.into(), OF_VIEW) | moved(extras, OF_EXTRAS);
    let (mut updated, mut least) = (0, 0);
    if let Some(mut r) = run.take(0x0802) {
        r.take(8)?;
        bits |= moved(r.u32()?, OF_TAG);
        (updated, least) = (r.u8()?, r.u8()?);
    }
    // Those say how the data came from elsewhere, and of a server's cube
    // what a table here has none of.
    while run.take(0x0803).is_some() {}
    let mut grand = None;
    if let Some(mut r) = run.take(0x0810) {
        r.take(8)?;
        bits |= moved(r.u32()?, OF_PRINT);
        format = Some(r.u16()?).filter(|f| *f != 1).unwrap_or(format);
        grand = super::text(&mut r).filter(|text| !text.is_empty());
    }
    let mut list = Vec::new();
    while let Some(r) = run.take(0x0864) {
        list.push(newer(r.0)?);
    }
    if run.list.next().is_some() {
        return None;
    }
    let more = Extras::read(&mut List(list.into_iter().peekable()), &mut fields)?;
    *unknown |= more.unknown;
    bits |= more.flags;

    let mut texts = Vec::new();
    let [row_heading, column_heading] = more.headings;
    let said = [
        Some(caption),
        grand,
        error,
        missing,
        above_style,
        style,
        vacated,
        tag,
        column_heading,
        row_heading,
    ];
    for (text, (_, bit, there)) in said.iter().zip(wide::VIEW_TEXTS) {
        if text.is_some() == *there {
            bits |= 1 << bit;
        }
        if let Some(text) = text {
            texts.wide(text);
        }
    }
    let mut out = Made::default();
    let mut data = vec![more.created];
    data.extend(&bits.to_le_bytes()[..11]);
    data.push((axis & 3) as u8);
    data.extend([(extras >> 1) as u8, updated, least]);
    data.i32(position.into());
    data.u16(format);
    data.u16(0);
    data.u32(0);
    data.u32(cache as u32 + 1);
    data.wide(&name);
    data.extend(texts);
    out.put(280, &data);
    let mut data = Vec::new();
    data.range(cells);
    starts.into_iter().for_each(|n| data.u32(n));
    around.into_iter().for_each(|n| data.u32(n.into()));
    out.put(314, &data);
    out.mark(313);
    let mut all = Made::default();
    fields.iter().for_each(|field| field.put(&mut all));
    put_list([287, 288], fields.len(), &all, &mut out);
    let kinds = [[309, 310, 299, 300], [311, 312, 301, 302]];
    for (i, [fields, fields_end, start, end]) in kinds.into_iter().enumerate() {
        if !on_axes[i].is_empty() {
            let mut data = Vec::new();
            data.u32(on_axes[i].len() as u32);
            on_axes[i].iter().for_each(|f| data.i32((*f).into()));
            out.put(fields, &data);
            out.mark(fields_end);
        }
        put_list([start, end], lines[i].into(), &laid[i], &mut out);
    }
    put_list([291, 292], pages.into(), &above, &mut out);
    put_list([295, 296], values.into(), &summed, &mut out);
    put_list([305, 306], formats.into(), &looks, &mut out);
    let conditions = more.rules.len();
    put_list([560, 561], conditions, &more.conditions, &mut out);
    if let Some((flags, name)) = &more.style {
        let mut data = Vec::new();
        data.u16(*flags);
        data.wide_or_none(name.as_deref());
        out.put(513, &data);
    }
    put_list([599, 600], more.filter_count, &more.filters, &mut out);
    // The cells show whether a row says "Values" over the names of the
    // values where nothing else is across; the format has no setting.
    let has_heads = more.created >= NEW && bits >> 23 & 1 == 0 && bits >> 60 & 1 != 0;
    if has_heads && on_axes[1] == [VALUES] && starts[0] == cells[0] {
        let mut data = vec![0; 9];
        for _ in 0..3 {
            data.wide_or_none(None);
        }
        out.newer(|out| out.put(1062, &data));
    }
    out.mark(315);
    let made = wide::table(&out.0)?;
    *unknown |= made.unknown;
    Some(Table {
        cache,
        name,
        drawn: drawn(&across, &on_axes[1]),
        xml: made.xml,
        rules: more.rules,
    })
}

/// The records `inner` between those that say how many things they are and
/// that they end, unless there is none.
fn put_list(kinds: [u16; 2], count: usize, inner: &Made, out: &mut Made) {
    if count > 0 {
        out.put(kinds[0], &(count as u32).to_le_bytes());
        out.0.extend(&inner.0);
        out.mark(kinds[1]);
    }
}

fn item_of(place: u16) -> u32 {
    let relative = RELATIVE.iter().find(|(here, _)| *here == place);
    relative.map_or(place.into(), |(_, there)| *there)
}

/// The place of an item a line has nothing for.
const NOTHING: i32 = 0x0010_0100;

/// The kind of a line and its items.
type Line = (u16, Vec<i32>);

/// A row or a column of a table: which of its items are not those of the
/// one before, which `last` is. The record has room for one of each of the
/// axis' `count` fields.
fn line(r: &mut Bytes, count: usize, last: &mut Line, out: &mut Made) -> Option<()> {
    let same = r.u16()?;
    let kind = r.u16()? & 0x7FFF;
    let used = usize::from(r.u16()?);
    let flags = r.u16()?;
    let mut items = Bytes(r.take(2 * count)?);
    let mut data = Vec::new();
    data.u16(same);
    data.extend([u8::try_from(kind).ok()?, 0]);
    let mut fresh = Vec::new();
    // The totals of all have one item, of no meaning.
    if kind == 13 {
        fresh.push(0);
    } else {
        items.take(2 * usize::from(same))?;
        for _ in usize::from(same)..used {
            fresh.push(match items.u16()? {
                NO_ITEM => NOTHING,
                place => place.into(),
            });
        }
    }
    data.u32(fresh.len() as u32);
    data.u32(u32::from(flags >> 1 & 0xFF));
    out.put(297, &data);
    let mut places = Vec::new();
    fresh.iter().for_each(|place| places.i32(*place));
    last.0 = kind;
    last.1.truncate(same.into());
    last.1.extend(fresh);
    if !places.is_empty() {
        out.put(388, &places);
        out.mark(389);
    }
    out.mark(298);
    Some(())
}

// The caches.

/// The caches of the workbook.
#[derive(Default)]
pub(super) struct Caches {
    /// What the workbook's records say of each.
    listed: Vec<Listed>,
    /// The streams they are in, by their numbers.
    pub streams: HashMap<u16, Vec<u8>>,
    /// Those that could be read, each with whether a table uses it.
    read: Vec<Option<(Cache, bool)>>,
}

/// What the workbook's records say of a cache.
#[derive(Default)]
struct Listed {
    stream: u16,
    kind: u16,
    /// Where its values come from.
    source: Vec<(u16, Vec<u8>)>,
    more: Vec<Vec<u8>>,
}

/// A cache as parts.
struct Cache {
    /// How many fields it has.
    fields: usize,
    definition: String,
    records: Option<Vec<u8>>,
    /// The workbooks its values come from, by the numbers of their
    /// relationships from 2 on.
    books: Vec<String>,
}

impl Caches {
    /// Adds one of the workbook's records about them.
    pub(super) fn add(&mut self, record: &Record) -> Option<()> {
        let mut r = Bytes(record.data);
        if record.kind == 0x00D5 {
            if self.listed.len() < MOST_CACHES {
                self.listed.push(Listed {
                    stream: r.u16()?,
                    ..Listed::default()
                });
            }
            return Some(());
        }
        let last = self.listed.last_mut()?;
        match record.kind {
            0x00E3 => last.kind = r.u16()?,
            0x0864 => last.more.push(record.data.to_vec()),
            kind => last.source.push((kind, record.data.to_vec())),
        }
        Some(())
    }

    /// Reads them. `from` is the day the workbook counts from, by those of
    /// 1900.
    pub(super) fn read(&mut self, from: f64, refs: &mut Refs) {
        // Each stream is of one cache.
        self.read = std::mem::take(&mut self.listed)
            .into_iter()
            .map(|listed| {
                let stream = self.streams.remove(&listed.stream)?;
                Some((cache(&listed, &stream, from, refs)?, false))
            })
            .collect();
    }

    /// How many fields the cache at `place` has, if it was read.
    fn fields(&self, place: usize) -> Option<usize> {
        let (cache, _) = self.read.get(place)?.as_ref()?;
        Some(cache.fields)
    }
}

/// The parts of the workbook's PivotTables.
#[derive(Default)]
pub(super) struct Parts {
    /// Each with its name, the end of its type and its text.
    pub parts: Vec<(String, &'static str, String)>,
    /// The parts with relationships and those that are bytes.
    pub more: Vec<(String, Vec<u8>)>,
    /// The caches as the workbook lists them, and its relationships to
    /// them.
    pub list: String,
    pub related: String,
    /// The tables, each with its sheet's name, and the numbers of the
    /// caches with records.
    tables: Vec<(String, Table)>,
    records: Vec<usize>,
}

impl Parts {
    /// Adds the tables of the sheet `name`, and to `links` its
    /// relationships.
    pub(super) fn add(
        &mut self,
        name: &str,
        tables: Vec<Table>,
        caches: &mut Caches,
        links: &mut String,
    ) {
        for table in tables {
            let n = self.tables.len() + 1;
            let cache = table.cache + 1;
            if let Some(Some((_, used))) = caches.read.get_mut(table.cache) {
                *used = true;
            }
            let _ = write!(
                links,
                r#"<Relationship Id="pivot{n}" Type="{OFFICE}pivotTable" Target="../pivotTables/pivotTable{n}.xml"/>"#
            );
            let link = format!(
                r#"<Relationship Id="rId1" Type="{OFFICE}pivotCacheDefinition" Target="../pivotCache/pivotCacheDefinition{cache}.xml"/>"#
            );
            self.more.push((
                format!("xl/pivotTables/_rels/pivotTable{n}.xml.rels"),
                relationships(&link).into_bytes(),
            ));
            self.tables.push((name.to_owned(), table));
        }
    }

    /// Makes the parts of the tables, which the `charts` are of, and of the
    /// caches they use; one without a table is none.
    pub(super) fn end(&mut self, caches: &mut Caches, charts: &[(String, usize)]) {
        for (i, (sheet, mut table)) in std::mem::take(&mut self.tables).into_iter().enumerate() {
            table.add_charts(&sheet, charts);
            self.parts.push((
                format!("xl/pivotTables/pivotTable{}.xml", i + 1),
                "spreadsheetml.pivotTable",
                table.xml,
            ));
        }
        for (i, cache) in std::mem::take(&mut caches.read).into_iter().enumerate() {
            let Some((cache, true)) = cache else { continue };
            let n = i + 1;
            let _ = write!(self.list, r#"<pivotCache cacheId="{n}" r:id="cache{n}"/>"#);
            let _ = write!(
                self.related,
                r#"<Relationship Id="cache{n}" Type="{OFFICE}pivotCacheDefinition" Target="pivotCache/pivotCacheDefinition{n}.xml"/>"#
            );
            let mut links = String::new();
            if let Some(records) = cache.records {
                let _ = write!(
                    links,
                    r#"<Relationship Id="rId1" Type="{OFFICE}pivotCacheRecords" Target="pivotCacheRecords{n}.xml"/>"#
                );
                self.more
                    .push((format!("xl/pivotCache/pivotCacheRecords{n}.xml"), records));
                self.records.push(n);
            }
            for (i, book) in cache.books.iter().enumerate() {
                let _ = write!(
                    links,
                    r#"<Relationship Id="rId{}" Type="{OFFICE}externalLinkPath" Target="{}" TargetMode="External"/>"#,
                    i + 2,
                    escape(book)
                );
            }
            if !links.is_empty() {
                self.more.push((
                    format!("xl/pivotCache/_rels/pivotCacheDefinition{n}.xml.rels"),
                    relationships(&links).into_bytes(),
                ));
            }
            self.parts.push((
                format!("xl/pivotCache/pivotCacheDefinition{n}.xml"),
                "spreadsheetml.pivotCacheDefinition",
                cache.definition,
            ));
        }
    }

    /// The types of the parts that are bytes.
    pub(super) fn types(&self) -> String {
        let one = |n: &usize| {
            format!(
                r#"<Override PartName="/xl/pivotCache/pivotCacheRecords{n}.xml" ContentType="{XML}spreadsheetml.pivotCacheRecords+xml"/>"#
            )
        };
        self.records.iter().map(one).collect()
    }
}

/// The name in a source's record that says which workbook and sheet it is
/// on: the sheet, and the workbook unless it is this one.
fn file_of(text: &str) -> Option<(Option<String>, Option<String>)> {
    if text.is_empty() {
        return Some((None, None));
    }
    if let Some(sheet) = text.strip_prefix('\u{2}') {
        return Some((Some(sheet.to_owned()), None));
    }
    // The file's own name is in brackets where a sheet comes after it.
    match text.split_once('[') {
        Some((folder, rest)) => {
            let (file, sheet) = rest.rsplit_once(']')?;
            Some((
                Some(sheet.to_owned()).filter(|s| !s.is_empty()),
                Some(external_path(&format!("{folder}{file}"))),
            ))
        }
        None => Some((None, Some(external_path(text)))),
    }
}

/// Cells or a name that values come from, as .xlsb says it.
fn place_of(kind: u16, r: &mut Bytes, books: &mut Vec<String>) -> Option<Vec<u8>> {
    let mut there = Vec::new();
    let named = match kind {
        0x0051 => {
            there.range(super::read_narrow_range(r)?);
            false
        }
        0x0052 => {
            there.wide(&super::text(r)?);
            true
        }
        _ => return None,
    };
    let size = r.u16()?;
    let text = if size == 0 {
        String::new()
    } else {
        r.chars(size.into())?
    };
    let (sheet, book) = file_of(&text)?;
    let mut out = vec![
        named.into(),
        0,
        u8::from(book.is_some()) | u8::from(sheet.is_some()) << 1,
    ];
    if let Some(sheet) = sheet {
        out.wide(&sheet);
    }
    if let Some(book) = book {
        books.push(book);
        out.wide(&format!("rId{}", books.len() + 1));
    }
    out.extend(there);
    Some(out)
}

impl Listed {
    /// Where its values come from, as .xlsb says it.
    fn put_source(&self, books: &mut Vec<String>, out: &mut Made) -> Option<()> {
        let mut records = self.source.iter().map(|(kind, data)| (*kind, Bytes(data)));
        let (kind, mut r) = records.next()?;
        let mut data = Vec::new();
        data.u32(if self.kind == 4 { 2 } else { 0 });
        data.u32(0);
        out.put(185, &data);
        match (self.kind, kind) {
            (1, _) => {
                out.put(187, &place_of(kind, &mut r, books)?);
                out.mark(188);
            }
            (4, 0x00D0) => {
                let count = usize::from(r.u16()?);
                r.u16()?;
                let pages = r.u16()?;
                let (pages, auto) = (usize::from(pages & 0x7FFF), pages >> 15);
                if pages > 4 || count > self.source.len() {
                    return None;
                }
                let mut places = Vec::new();
                for _ in 0..count {
                    let (kind, mut r) = records.next()?;
                    places.push(place_of(kind, &mut r, books)?);
                }
                for place in &mut places {
                    let (_, mut r) = records.next().filter(|(kind, _)| *kind == 0x00D2)?;
                    let mut items = Vec::new();
                    for at in 0..4 {
                        let item = if at < pages { r.i16()? } else { -1 };
                        items.i32(item.into());
                    }
                    place.splice(0..0, items);
                }
                out.put(207, &[auto as u8, 0]);
                let mut inner = Made::default();
                for _ in 0..pages {
                    let (_, mut r) = records.next().filter(|(kind, _)| *kind == 0x00D1)?;
                    let count = r.u16()?;
                    inner.put(211, &u32::from(count).to_le_bytes());
                    for _ in 0..count {
                        let (_, mut r) = records.next().filter(|(kind, _)| *kind == 0x00CD)?;
                        let mut data = Vec::new();
                        data.wide(&super::text(&mut r)?);
                        inner.put(213, &data);
                        inner.mark(214);
                    }
                    inner.mark(212);
                }
                put_list([209, 210], pages, &inner, out);
                let mut inner = Made::default();
                for place in &places {
                    inner.put(217, place);
                    inner.mark(218);
                }
                put_list([215, 216], places.len(), &inner, out);
                out.mark(208);
            }
            // Data from elsewhere has a connection, which is not read.
            _ => return None,
        }
        out.mark(186);
        records.next().is_none().then_some(())
    }
}

/// What the values of a field are.
#[derive(Clone, Copy, Default)]
struct Kinds {
    text: bool,
    long: bool,
    blank: bool,
    number: bool,
    broken: bool,
    date: bool,
    ends: Option<[f64; 2]>,
}

impl Kinds {
    fn end(&mut self, value: f64) {
        let [least, most] = self.ends.unwrap_or([value; 2]);
        self.ends = Some([least.min(value), most.max(value)]);
    }

    /// Adds a value in .xlsb's record.
    fn add(&mut self, kind: u16, data: &[u8]) {
        match kind {
            20 => self.blank = true,
            21 => {
                let value = Bytes(data).f64().unwrap_or(0.);
                self.number = true;
                self.broken |= value.fract() != 0.;
                if !self.date {
                    self.end(value);
                }
            }
            25 => {
                // Where there are both, the dates are what is said.
                if !std::mem::replace(&mut self.date, true) {
                    self.ends = None;
                }
                if let Some(day) = day_of(&mut Bytes(data)) {
                    self.end(day);
                }
            }
            _ => {
                self.text = true;
                // The length of a text comes first, in characters.
                self.long |= kind == 24 && Bytes(data).u32().is_some_and(|n| n > 255);
            }
        }
    }

    /// The head of a field's list of `count` values.
    fn put(&self, count: usize, from: f64) -> Vec<u8> {
        let many = [self.text, self.number, self.date];
        let mixed = many.into_iter().filter(|there| *there).count() > 1;
        let nothing = !many.contains(&true) && !self.blank;
        let ends = self.ends.filter(|_| !(self.date && self.number));
        let mut flags = 1 << 10;
        for (at, set) in [
            (0, self.text || self.blank || nothing),
            (1, self.text || self.number || self.blank || nothing),
            (2, self.date),
            (3, self.text || nothing),
            (4, self.blank),
            (5, mixed),
            (6, self.number),
            (7, self.number && !self.broken),
            (8, ends.is_some()),
            (9, self.long),
        ] {
            flags |= u16::from(set) << at;
        }
        let mut data = Vec::new();
        data.u16(flags);
        data.u32(count as u32);
        for (at, end) in ends.into_iter().flatten().enumerate() {
            // Of days alone the last is the one after them.
            let after = at == 1 && self.date && end.fract() == 0.;
            data.f64(if self.date {
                end - from + f64::from(after)
            } else {
                end
            });
        }
        data
    }
}

/// The number of the day and time in `r`, by the days from 1900.
fn day_of(r: &mut Bytes) -> Option<f64> {
    let (year, month) = (r.u16()?, r.u16()?);
    let [day, hour, minute, second] = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
    cache_date(&format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}"
    ))
}

/// A value of a cache in .xlsb's record.
fn value(record: Record) -> Option<(u16, Vec<u8>)> {
    let mut r = Bytes(record.data);
    let mut data = Vec::new();
    let kind = match record.kind {
        0x00CF => 20,
        0x00C9 => {
            data.f64(Some(r.f64()?).filter(|n| n.is_finite())?);
            21
        }
        0x00CA => {
            data.push((r.u16()? != 0).into());
            22
        }
        0x00CB => {
            data.push(r.u16()? as u8);
            23
        }
        0x00CD => {
            let count = usize::from(r.u16()?);
            let mut pieces = Pieces::new(record);
            pieces.skip(2)?;
            let is_wide = count > 0 && pieces.here()?.u8()? & 1 != 0;
            data.wide(&pieces.chars(count, is_wide)?);
            24
        }
        0x00CE => {
            day_of(&mut r.clone())?;
            data.extend(r.take(8)?);
            25
        }
        _ => return None,
    };
    Some((kind, data))
}

fn is_value(kind: u16) -> bool {
    matches!(kind, 0x00C9..=0x00CB | 0x00CD..=0x00CF)
}

/// A field of a cache as its records come.
struct CacheField {
    /// Those of .xlsb before the values, and after them.
    head: Vec<u8>,
    group: Made,
    names: Made,
    /// The values listed, and what those in the records are.
    values: Vec<(u16, Vec<u8>)>,
    kinds: Kinds,
    /// What the values are by the field's own word.
    said: Kinds,
    /// It is in the source.
    own: bool,
}

/// A formula of a cache: its tokens and what it names, as .xlsb has them.
/// `items` is whether it names items rather than fields.
fn formula(
    r: &mut Bytes,
    mut next: impl FnMut(u16) -> Option<Vec<u8>>,
    items: bool,
) -> Option<(Vec<u8>, Made)> {
    let (size, count) = (r.u16()?, r.u16()?);
    let mut tokens = Vec::new();
    tokens.sized(r.take(size.into())?);
    tokens.sized(&[]);
    let mut names = Made::default();
    for _ in 0..count {
        let data = next(0x00F6)?;
        let mut r = Bytes(&data);
        let flags = r.u16()?;
        let field = r.i16()?;
        r.u16()?;
        let pairs = r.u16()?;
        // One of a field that is gone names nothing.
        if pairs != u16::from(items) || !items && (flags & 2 != 0 || field < 0) {
            return None;
        }
        let mut data = Vec::new();
        data.i32(field.into());
        data.extend([1, 0]);
        names.put(255, &data);
        if items {
            let data = next(0x00F8)?;
            let mut r = Bytes(&data);
            let (field, item) = (r.u16()?, r.i16()?);
            r.u16()?;
            let mut data = vec![(r.u16()? >> 3 & 3) as u8];
            data.u32(field.into());
            data.i32(item.into());
            names.put(257, &1_u32.to_le_bytes());
            names.put(259, &data);
            names.mark(260);
            names.mark(258);
        }
        names.mark(256);
    }
    let mut out = Made::default();
    put_list([253, 254], count.into(), &names, &mut out);
    Some((tokens, out))
}

/// The cache in `stream`.
fn cache(listed: &Listed, stream: &[u8], from: f64, refs: &mut Refs) -> Option<Cache> {
    let mut records = Records(stream).peekable();
    let first = records.next_if(|r| r.kind == 0x00C6)?;
    let mut r = Bytes(first.data);
    let rows = r.u32()?;
    r.u16()?;
    let flags = u32::from(r.u16()?);
    r.u16()?;
    let (own, all) = (r.u16()?, usize::from(r.u16()?));
    r.u32()?;
    let size = r.u16()?;
    let by = counted(&mut r, size)?;
    let mut flags = moved(flags, OF_CACHE) as u8;
    if all > MOST_FIELDS || flags & 1 == 0 && rows == 0 && all == 0 {
        return None;
    }
    let second = records.next_if(|r| r.kind == 0x0122)?;
    let mut r = Bytes(second.data);
    let mut date = r.f64()?;
    let formulas = r.u32()?;

    // The formulas of items, whose cells a rule says.
    let mut items = Made::default();
    let mut calculated = Vec::new();
    for _ in 0..formulas {
        let first = records.next_if(|r| r.kind == 0x00F9)?;
        let mut take = |kind| Some(records.next_if(|r| r.kind == kind)?.data.to_vec());
        let (tokens, names) = formula(&mut Bytes(first.data), &mut take, true)?;
        let mut rule: Vec<Whole> = Vec::new();
        while let Some(record) = records.next_if(|r| matches!(r.kind, 0x00F0 | 0x00F2 | 0x00F5)) {
            rule.push((record.kind, super::joined(record.data, &record.more)));
        }
        let mut run = Run {
            list: rule.iter().peekable(),
        };
        let mut r = run.take(0x00F0)?;
        let rule = Rule::older(&mut r, &mut run)?;
        let last = records.next_if(|r| r.kind == 0x0103)?;
        let mut r = Bytes(last.data);
        r.u16()?;
        let mut data = Vec::new();
        data.i32(r.i16()?.into());
        data.extend(tokens);
        items.put(245, &data);
        rule.put(&mut items);
        if let [name] = &rule.names[..] {
            calculated.extend(name.items.iter().map(|item| (name.field, *item)));
        }
        items.0.extend(names.0);
        items.mark(246);
    }

    let mut fields = Vec::new();
    for at in 0..all {
        fields.push(cache_field(&mut records, at < own.into(), from)?);
    }
    for (field, item) in calculated {
        let field = fields.get_mut(field as usize);
        // One said to be calculated has its kind's other record.
        if let Some((kind @ ..=25, data)) = field.and_then(|f| f.values.get_mut(item as usize)) {
            *kind += 7;
            data.u16(2);
            data.u32(0);
        }
    }
    let made = if flags & 1 != 0 && rows > 0 {
        Some(rows_of(&mut records, &mut fields, rows)?)
    } else {
        // Nothing says what the values are but the fields themselves.
        for field in fields.iter_mut().filter(|f| f.own && f.values.is_empty()) {
            field.kinds = field.said;
        }
        None
    };
    if records.next()?.kind != super::END {
        return None;
    }

    let mut versions = [0; 3];
    let mut missing = -1;
    for record in &listed.more {
        let next = newer(record)?;
        let mut r = Bytes(next.data);
        match (next.class, next.kind) {
            (class::CACHE, 2) => {
                r.take(6)?;
                missing = r.i32()?;
                versions[0] = r.u8()?;
                versions[1] = r.u8()?;
                date = r.f64()?;
            }
            (class::CACHE, 0x18) => versions[2] = r.u8()?,
            (class::CACHE, 0x34) => {
                let more = r.u32()?;
                flags &= !(1 << 1 | 1 << 4);
                flags |= ((more >> 1 & 1) << 1 | (more & 1) << 4) as u8;
            }
            _ => {}
        }
    }
    let mut out = Made::default();
    let mut data = versions.map(|v| if v == u8::MAX { 0 } else { v }).to_vec();
    // One of an older version becomes one of this when it is refreshed.
    data.push(flags | u8::from(data[2] < NEW) << 6);
    data.i32(missing.max(-1));
    data.f64(date);
    data.push(1 | u8::from(made.is_some()) << 1);
    data.u32(rows);
    data.wide(by.as_deref().unwrap_or_default());
    if made.is_some() {
        data.wide("rId1");
    }
    out.put(179, &data);
    let mut books = Vec::new();
    listed.put_source(&mut books, &mut out)?;
    out.put(181, &(all as u32).to_le_bytes());
    for field in &fields {
        out.put(183, &field.head);
        out.0.extend(&field.names.0);
        if field.own || !field.values.is_empty() {
            out.put(189, &field.kinds.put(field.values.len(), from));
            field
                .values
                .iter()
                .for_each(|(kind, data)| out.put(*kind, data));
            out.mark(190);
        }
        out.0.extend(&field.group.0);
        out.mark(184);
    }
    out.mark(182);
    put_list([243, 244], formulas as usize, &items, &mut out);
    out.mark(180);
    let part = wide::cache(&out.0, from, &HashSet::new(), refs)?;
    let records = match made {
        Some(made) => Some(wide::records(&made.0, &part.stored)?),
        None => None,
    };
    Some(Cache {
        fields: all,
        definition: part.xml,
        records,
        books,
    })
}

/// How values are read off the records of a cache, one after another.
type Rest<'a> = std::iter::Peekable<Records<'a>>;

fn cache_field(records: &mut Rest, own: bool, from: f64) -> Option<CacheField> {
    let first = records.next_if(|r| r.kind == 0x00C7)?;
    let mut r = Bytes(first.data);
    let flags = r.u16()?;
    let (parent, base) = (r.u16()?, r.u16()?);
    r.u16()?;
    let [groups, places, listed] = [r.u16()?, r.u16()?, r.u16()?];
    let name = super::text(&mut r)?;
    let kind = records.next_if(|r| r.kind == 0x01BB)?;
    let has = |at: u16| flags >> at & 1 != 0;
    let calculated = has(15);

    let mut names = Made::default();
    let mut tokens = None;
    if calculated {
        let first = records.next_if(|r| r.kind == 0x00F9)?;
        let mut take = |kind| Some(records.next_if(|r| r.kind == kind)?.data.to_vec());
        let made = formula(&mut Bytes(first.data), &mut take, false)?;
        tokens = Some(made.0);
        names = made.1;
    }
    let mut group = Made::default();
    if has(3) || has(4) || groups > 0 {
        let mut data = Vec::new();
        data.i32(if has(3) { parent.into() } else { -1 });
        data.i32(if has(4) || groups > 0 {
            base.into()
        } else {
            -1
        });
        group.put(219, &data);
        let mut inner = Made::default();
        for _ in 0..groups {
            let (kind, data) = value(records.next_if(|r| is_value(r.kind))?)?;
            inner.put(kind, &data);
        }
        if has(4) {
            group.put(223, &range(records, from)?);
            group.mark(224);
        }
        if places > 0 {
            let record = records.next_if(|r| r.kind == 0x00D9)?;
            let data = super::joined(record.data, &record.more);
            let mut r = Bytes(&data);
            let mut inner = Made::default();
            for _ in 0..places {
                inner.put(26, &u32::from(r.u16()?).to_le_bytes());
            }
            put_list([225, 226], places.into(), &inner, &mut group);
        }
        put_list([221, 222], groups.into(), &inner, &mut group);
        group.mark(220);
    }
    let mut kinds = Kinds::default();
    let mut values = Vec::new();
    for _ in 0..listed {
        let (kind, data) = value(records.next_if(|r| is_value(r.kind))?)?;
        kinds.add(kind, &data);
        values.push((kind, data));
    }
    let mut head = Vec::new();
    // It is a list without repeats, and in the source or not.
    head.u16(u16::from(has(13)) | u16::from(own) << 2 | u16::from(tokens.is_some()) << 8);
    head.u32(0);
    head.extend(Bytes(kind.data).take(2)?);
    head.extend([0; 12]);
    head.wide(&name);
    head.extend(tokens.unwrap_or_default());
    Some(CacheField {
        head,
        group,
        names,
        values,
        kinds,
        said: Kinds {
            number: has(5) && !has(11),
            broken: !has(6),
            date: has(11),
            text: has(7),
            ..Kinds::default()
        },
        own,
    })
}

/// How a field groups numbers or dates.
fn range(records: &mut Rest, from: f64) -> Option<Vec<u8>> {
    let flags = Bytes(records.next_if(|r| r.kind == 0x00D8)?.data).u16()?;
    let by = (flags >> 2 & 7) as u8;
    let mut data = vec![by, (flags & 3) as u8 | u8::from(by != 0) << 2];
    let mut next = |kind: u16| records.next_if(|r| r.kind == kind).map(|r| Bytes(r.data));
    if by == 0 {
        for _ in 0..3 {
            data.f64(next(0x00C9)?.f64()?);
        }
    } else {
        for _ in 0..2 {
            data.f64(day_of(&mut next(0x00CE)?)? - from);
        }
        data.f64(next(0x00CC)?.i16()?.into());
    }
    Some(data)
}

/// The rows of a cache, of which there are `count`: the places of the
/// values its fields list, and the values of those that list none.
fn rows_of(records: &mut Rest, fields: &mut [CacheField], count: u32) -> Option<Made> {
    let mut out = Made::default();
    out.put(193, &count.to_le_bytes());
    let listing = fields.iter().any(|f| f.own && !f.values.is_empty());
    if !fields.iter().any(|f| f.own) {
        return None;
    }
    for _ in 0..count {
        out.mark(34);
        let places = if listing {
            let record = records.next_if(|r| r.kind == 0x00C8)?;
            super::joined(record.data, &record.more)
        } else {
            Default::default()
        };
        let mut places = Bytes(&places);
        for field in fields.iter_mut().filter(|f| f.own) {
            if !field.values.is_empty() {
                let place = if field.values.len() > 255 {
                    u32::from(places.u16()?)
                } else {
                    places.u8()?.into()
                };
                out.put(26, &place.to_le_bytes());
            } else {
                let (kind, data) = value(records.next_if(|r| is_value(r.kind))?)?;
                field.kinds.add(kind, &data);
                out.put(kind, &data);
            }
        }
    }
    out.mark(194);
    Some(out)
}
