//! PivotTables and their caches as the records of an .xls: the way back
//! from `../pivots.rs`, and like it by way of .xlsb's records, which say
//! the same things.
//!
//! What the format has no place for is left out and named: a setting where
//! the table is the same table without it, and otherwise the whole table,
//! whose cells stay.

use std::collections::{HashMap, HashSet};

use super::super::super::reader::Bytes;
use super::super::super::source::{Link, links};
use super::super::super::xlsb;
use super::super::super::xlsb::pivots as wide;
use super::super::super::xlsb::write::pivots::{Pivots as Read, date};
use super::super::super::xlsb::write::tokens::Tokens;
use super::super::pivots::{
    LAST, NEW, NO_ITEM, Named, OF_2007, OF_CACHE, OF_EXTRAS, OF_FIELD, OF_ITEM, OF_PRINT, OF_RULE,
    OF_TAG, OF_VIEW, RELATIVE, Rule, SINCE, STORAGE, VALUES, class,
};
use super::looks::Look;
use super::records::{Put, Records, limited};
use super::tokens::{COLS, Formulas, ROWS};
use super::{Writer, encoded};
use crate::package::pivots::cache_date_text;

const GONE: &str = "PivotTables, whose cells become plain values";
const SETTINGS: &str = "some settings of PivotTables";
const CALCULATIONS: &str =
    "calculations of PivotTables newer than Excel 2007, such as ranks and percentages of a parent";
const REPEATED: &str = "that PivotTables repeat their item labels";
const ALT_TEXT: &str = "the alternative text of PivotTables";

/// The most characters a name or a caption has.
const MOST_TEXT: usize = 255;
/// The most values of a field Excel 2003 takes, and a rule names.
const MOST_ITEMS: usize = 32_500;
const MOST_NAMED: usize = 4000;
/// The most caches that are made again for another table.
const MOST_IN_VAIN: usize = 20;
/// The first number of a field that rules cannot say.
const PAST_FIELDS: i32 = 0xFE;
/// The newest version a file of this format speaks of.
const NEWEST: u8 = 4;

/// The flags whose places are the second ones of `list` at the first.
fn moved(flags: u128, list: &[(u32, u32)]) -> u32 {
    list.iter()
        .filter(|(_, from)| flags >> from & 1 != 0)
        .fold(0, |out, (to, _)| out | 1 << to)
}

/// Adds a newer record, of at least six bytes.
fn newer(class: u8, kind: u8, data: &[u8], out: &mut Records) {
    let mut all = vec![0x64, 0x08, 0, 0, class, kind];
    all.extend(data);
    all.resize(all.len().max(12), 0);
    out.put(0x0864, &all);
}

/// The same with a text, which goes on in more of them where it is long.
fn newer_text(class: u8, kind: u8, text: &str, out: &mut Records) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut rest = &units[..];
    loop {
        let (now, later) = rest.split_at(rest.len().min(MOST_TEXT));
        let mut data = Vec::new();
        data.u32(units.len() as u32);
        data.u16(0);
        data.u16(now.len() as u16);
        data.units(now);
        newer(class, kind, &data, out);
        rest = later;
        if rest.is_empty() {
            return;
        }
    }
}

/// Six bytes of nothing, and what comes after them.
fn after_nothing(data: &[u8]) -> Vec<u8> {
    [&[0; 6], data].concat()
}

/// Text after its length, which is elsewhere; none has the longest.
fn counted(text: Option<&str>, sizes: &mut Vec<u8>, out: &mut Vec<u8>) {
    match text {
        Some(text) => {
            let units = limited(text, MOST_TEXT);
            sizes.u16(units.len() as u16);
            out.units(&units);
        }
        None => sizes.u16(u16::MAX),
    }
}

/// A number that has two bytes here.
fn short(value: u32) -> Option<u16> {
    u16::try_from(value).ok().filter(|n| *n < NO_ITEM)
}

fn field_of(value: i32) -> Option<u16> {
    if value == VALUES.into() {
        return Some(VALUES as u16);
    }
    u32::try_from(value).ok().and_then(short)
}

fn item_of(place: u32) -> Option<u16> {
    match RELATIVE.iter().find(|(_, there)| *there == place) {
        Some((here, _)) => Some(*here),
        None => short(place),
    }
}

// Rules.

/// Where the fields of a table are: the axis and the place on it.
#[derive(Default)]
struct Axes(HashMap<i32, (u16, u16)>);

impl Axes {
    /// The values are among the fields of an axis if there are several.
    fn of(&self, field: i32) -> (u16, u16) {
        let usual = if field == VALUES.into() { 8 } else { 0 };
        self.0.get(&field).copied().unwrap_or((usual, 0))
    }
}

/// The rule that is all there is of the kind in `record`.
fn rule_in(record: &wide::Record) -> Option<Rule> {
    rule(record.child(247)?)
}

fn rule(record: &wide::Record) -> Option<Rule> {
    let mut r = record.data;
    let field = r.i32()?;
    let (kind, flags) = (r.u8()?, r.u8()?);
    let place = r.u16()?;
    let offset = if flags >> 6 & 1 != 0 {
        let mut ends = [0; 4];
        for end in &mut ends {
            *end = u8::try_from(r.u32()?).ok()?;
        }
        Some(ends)
    } else {
        None
    };
    let mut names = Vec::new();
    for record in record.all(249).flat_map(|list| list.all(251)) {
        let mut r = record.data;
        let field = r.u32()?;
        r.u32()?;
        let subtotals = r.u16()?;
        let selected = r.u8()? != 0;
        let mut items = Vec::new();
        for item in record.all(382) {
            let mut r = item.data;
            items.push(short(r.u32()?)?.into());
        }
        if items.len() > MOST_NAMED {
            return None;
        }
        names.push(Named {
            field,
            subtotals,
            selected,
            items,
        });
    }
    Some(Rule {
        field,
        kind,
        flags,
        axis: (place & 0xF) as u8,
        position: (place >> 4) as u8,
        offset,
        names,
    })
}

impl Rule {
    fn bits(&self) -> u32 {
        let mut out = moved(self.flags.into(), OF_RULE) | u32::from(self.kind) << 4;
        out |= u32::from(self.offset.is_some()) << 8;
        // The totals are said twice.
        out | (out >> 11 & 1) << 13 | (out >> 12 & 1) << 15
    }

    fn place(&self) -> u8 {
        if self.position == u8::MAX {
            0
        } else {
            self.position
        }
    }

    /// In the records of Excel 97; `None` where they have no room.
    fn put_older(&self, axes: &Axes, out: &mut Records) -> Option<()> {
        let field = match self.field {
            -1 => 0xFF,
            field if field == VALUES.into() => PAST_FIELDS as u8,
            field => u8::try_from(field)
                .ok()
                .filter(|f| *f < PAST_FIELDS as u8)?,
        };
        let mut data = vec![self.place(), field];
        let flags = self.bits() | u32::from(self.axis) | u32::from(self.flags >> 4 & 1) << 14;
        data.u16(flags as u16);
        data.u16(0);
        data.u16(self.names.len() as u16);
        data.extend(self.offset.into_iter().flatten());
        let mut inner = Records::default();
        for name in &self.names {
            let (axis, place) = axes.of(name.field as i32);
            let field = match name.field as i32 {
                field if field == VALUES.into() => 0x3FE,
                field => u16::try_from(field).ok().filter(|f| *f < 0x3FE)?,
            };
            let mut data = Vec::new();
            data.u16(axis | place << 6);
            data.u16(field | u16::from(name.selected) << 10);
            data.u16(name.subtotals);
            data.u16(name.items.len() as u16);
            inner.put(0x00F2, &data);
            if !name.items.is_empty() {
                let mut data = Vec::new();
                name.items.iter().for_each(|item| data.u16(*item as u16));
                inner.put(0x00F5, &data);
            }
        }
        out.put(0x00F0, &data);
        out.0.extend(inner.0);
        Some(())
    }

    /// In those of Excel 2007.
    fn put_newer(&self, axes: &Axes, out: &mut Records) {
        newer(class::RULE, 0, &[], out);
        let mut data = vec![0; 6];
        data.u32(self.bits() | u32::from(self.flags >> 7) << 16);
        data.u16(u16::from(self.flags >> 5 & 1) << 1);
        data.extend(self.offset.unwrap_or_default());
        data.u32(self.names.len() as u32);
        data.u32(self.place().into());
        data.u32(self.field as u32);
        newer(class::RULE, 0x13, &data, out);
        for name in &self.names {
            newer(class::FILTER, 0, &[], out);
            let (axis, place) = axes.of(name.field as i32);
            let mut data = vec![0; 6];
            data.u16(axis | u16::from(name.selected) << 4);
            data.u16(name.subtotals);
            data.u32(place.into());
            data.u32(name.field);
            data.u32(name.items.len() as u32);
            newer(class::FILTER, 0x14, &data, out);
            if !name.items.is_empty() {
                let mut data = vec![0; 6];
                name.items.iter().for_each(|item| data.u16(*item as u16));
                newer(class::FILTER, 0x15, &data, out);
            }
            newer(class::FILTER, LAST, &[], out);
        }
        newer(class::RULE, LAST, &[], out);
    }
}

// The caches.

/// The PivotTables of a workbook on their way.
#[derive(Default)]
pub(super) struct Pivots {
    /// What .xlsb would have of them.
    read: Read,
    /// The day the workbook counts from, by those of 1900.
    from: f64,
    /// Each cache's place among those written, by its part, unless it
    /// cannot be; and those.
    known: HashMap<String, Option<usize>>,
    caches: Vec<Cache>,
    /// How often a cache was made for a table that could not be.
    in_vain: usize,
}

/// A cache as records.
struct Cache {
    /// Its fields' names, and whether each is calculated.
    fields: Vec<(String, bool)>,
    globals: Vec<u8>,
    stream: Vec<u8>,
}

impl Pivots {
    /// Reads those the sheets with the parts `sheets` have.
    pub(super) fn read<'a>(
        archive: &crate::archive::Archive,
        sheets: impl Iterator<Item = &'a str>,
        from: f64,
    ) -> Self {
        let mut list: Vec<(String, String)> = Vec::new();
        let mut add = |link: Link, kind: &str| {
            let one = (link.target, format!(".{kind}+xml"));
            let is_new = !link.external && !list.contains(&one);
            if is_new {
                list.push(one);
            }
            is_new
        };
        for sheet in sheets {
            for link in ordered(archive, sheet, "pivotTable") {
                let table = link.target.clone();
                if !add(link, "pivotTable") {
                    continue;
                }
                for link in ordered(archive, &table, "pivotCacheDefinition") {
                    add(link, "pivotCacheDefinition");
                }
            }
        }
        Self {
            // Where the values come from elsewhere, the connection is lost
            // and the cache with it.
            read: Read::read(archive, &list, from, &HashSet::new()),
            from,
            ..Self::default()
        }
    }

    /// Whether the table that a PivotChart names as its source is among
    /// them: `[Book]Sheet!Table`, whose parts may have a `!` themselves.
    pub(super) fn has_table_of(&self, source: &str) -> bool {
        let ends = source.match_indices('!');
        ends.into_iter()
            .any(|(at, _)| self.read.has_table(&source[at + 1..]))
    }

    /// The records of the workbook that say which caches there are.
    pub(super) fn globals(&self, out: &mut Records) {
        for cache in &self.caches {
            out.0.extend(&cache.globals);
        }
    }

    /// The caches' streams, each with its name.
    pub(super) fn streams(&self) -> impl Iterator<Item = (String, &[u8])> {
        let name = |(i, cache)| -> (String, &[u8]) {
            let cache: &Cache = cache;
            (format!("{STORAGE}/{:04X}", i + 1), &cache.stream)
        };
        self.caches.iter().enumerate().map(name)
    }
}

/// The links of `part` of this kind, in the order of their targets.
fn ordered(archive: &crate::archive::Archive, part: &str, kind: &str) -> Vec<Link> {
    let mut out: Vec<Link> = links(archive, part)
        .into_values()
        .filter(|link| link.kind == kind)
        .collect();
    out.sort_by(|a, b| (a.target.len(), &a.target).cmp(&(b.target.len(), &b.target)));
    out
}

/// Where the values of a cache are: the file and the sheet as the format
/// says them, none for the workbook itself.
fn file(sheet: Option<&str>, book: Option<&str>) -> Option<Vec<u16>> {
    let text = match (sheet, book) {
        (None, None) => String::new(),
        (Some(sheet), None) => format!("\u{2}{sheet}"),
        (None, Some(book)) => encoded(book),
        (Some(sheet), Some(book)) => {
            let path = encoded(book);
            let start = path.rfind(|c: char| c < ' ').map_or(0, |at| at + 1);
            format!("{}[{}]{sheet}", &path[..start], &path[start..])
        }
    };
    let units: Vec<u16> = text.encode_utf16().collect();
    (units.len() <= MOST_TEXT).then_some(units)
}

/// Cells or a name that values come from.
fn place(r: &mut Bytes, books: &HashMap<String, Link>, out: &mut Records) -> Option<()> {
    let named = r.u8()? != 0;
    r.u8()?;
    let there = r.u8()?;
    let sheet = if there & 2 != 0 {
        Some(r.wide()?)
    } else {
        None
    };
    let book = if there & 1 != 0 {
        Some(r.wide()?)
    } else {
        None
    };
    let book = match &book {
        Some(id) => Some(books.get(id).filter(|link| link.external)?.target.as_str()),
        None => None,
    };
    let units = file(sheet.as_deref(), book)?;
    let mut data = Vec::new();
    let kind = if named {
        let name = r.wide()?;
        if name.encode_utf16().count() > MOST_TEXT {
            return None;
        }
        data.long(&name);
        0x0052
    } else {
        let mut ends = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
        // Whole columns end where the format's do.
        if ends[0] >= ROWS || ends[2] >= COLS || units.is_empty() {
            return None;
        }
        ends[1] = ends[1].min(ROWS - 1);
        ends[3] = ends[3].min(COLS - 1);
        data.narrow_range(ends);
        0x0051
    };
    data.u16(units.len() as u16);
    if !units.is_empty() {
        data.units(&units);
    }
    out.put(kind, &data);
    Some(())
}

/// Where the values of a cache come from; and the number of that kind.
fn source(record: &wide::Record, books: &HashMap<String, Link>, out: &mut Records) -> Option<u16> {
    if let Some(cells) = record.child(187) {
        out.number(0x00E3, 1);
        place(&mut { cells.data }, books, out)?;
        return Some(1);
    }
    let several = record.child(207)?;
    out.number(0x00E3, 4);
    let mut r = several.data;
    let auto = u16::from(r.u8()? != 0);
    let pages: Vec<_> = several.all(209).flat_map(|list| list.all(211)).collect();
    let ranges: Vec<_> = several.all(215).flat_map(|list| list.all(217)).collect();
    if pages.len() > 4 || ranges.is_empty() {
        return None;
    }
    let mut data = Vec::new();
    data.u16(short(ranges.len() as u32)?);
    data.u16(ranges.len() as u16);
    data.u16(pages.len() as u16 | auto << 15);
    out.put(0x00D0, &data);
    let mut after = Records::default();
    for range in ranges {
        let mut r = range.data;
        let mut data = Vec::new();
        for at in 0..4 {
            let item = r.i32()?;
            if at < pages.len() {
                data.u16(i16::try_from(item).ok()? as u16);
            }
        }
        after.put(0x00D2, &data);
        place(&mut r, books, out)?;
    }
    out.0.extend(after.0);
    for page in pages {
        out.number(0x00D1, short(page.inner.len() as u32)?);
        for item in &page.inner {
            let mut r = item.data;
            put_text(&r.wide()?, out)?;
        }
    }
    Some(4)
}

/// A text of a cache. Excel does not open a file with one of more than 255
/// letters, and leaves such a table out of its own.
fn put_text(text: &str, out: &mut Records) -> Option<()> {
    if text.encode_utf16().count() > MOST_TEXT {
        return None;
    }
    let mut data = Vec::new();
    data.long(text);
    out.put(0x00CD, &data);
    Some(())
}

/// A value of a cache; `None` where the format has none like it.
fn value(kind: u16, r: &mut Bytes, out: &mut Records) -> Option<()> {
    let mut data = Vec::new();
    match kind {
        20 => out.mark(0x00CF),
        21 => {
            data.f64(r.f64()?);
            out.put(0x00C9, &data);
        }
        22 => out.number(0x00CA, r.u8()?.into()),
        23 => out.number(0x00CB, r.u8()?.into()),
        24 => {
            put_text(&r.wide()?, out)?;
        }
        25 => out.put(0x00CE, r.take(8)?),
        _ => return None,
    }
    Some(())
}

/// A value listed, of which more may be said.
fn listed(record: &wide::Record, out: &mut Records) -> Option<()> {
    let kind = match record.kind {
        kind @ 27..=32 => kind - 7,
        kind => kind,
    };
    value(kind, &mut { record.data }, out)
}

/// A day and time counted from `from`, as a value.
fn day(number: f64, from: f64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    date(&cache_date_text(number + from), &mut data)?;
    Some(data)
}

/// A formula of a cache, after `r`, and the names in it that `names` has.
fn formula(
    r: &mut Bytes,
    names: Option<&wide::Record>,
    calculated: &HashSet<(u32, i32)>,
    out: &mut Records,
) -> Option<()> {
    let mut one = || {
        let size = r.u32()?;
        Some(r.take(size as usize)?.to_vec())
    };
    let tokens = Tokens {
        tokens: one()?,
        arrays: one()?,
    };
    let tokens = Formulas::default().of_pivot(&tokens)?;
    let names: Vec<_> = names.into_iter().flat_map(|n| n.all(255)).collect();
    let mut data = Vec::new();
    data.u16(tokens.len() as u16);
    data.u16(short(names.len() as u32)?);
    data.extend(tokens);
    out.put(0x00F9, &data);
    for name in names {
        let item = name.child(257).and_then(|list| list.child(259));
        let mut data = Vec::new();
        data.u16(0);
        let mut r = name.data;
        data.u16(match item {
            Some(_) => u16::MAX,
            None => field_of(r.i32()?)?,
        });
        data.u16(u16::MAX);
        data.u16(item.is_some().into());
        out.put(0x00F6, &data);
        if let Some(item) = item {
            let mut r = item.data;
            let kind = r.u8()?;
            let (field, place) = (r.u32()?, r.i32()?);
            let is_calculated = kind == 0 && calculated.contains(&(field, place));
            let mut data = Vec::new();
            data.u16(short(field)?);
            data.u16(i16::try_from(place).ok()? as u16);
            data.u16(0);
            data.u16(u16::from(is_calculated) | u16::from(kind) << 3);
            out.put(0x00F8, &data);
        }
    }
    Some(())
}

/// The cache with .xlsb's records `definition` and, if it keeps them, those
/// of its rows, which is number `place` of the workbook.
fn cache(
    definition: &[u8],
    rows: Option<&[u8]>,
    books: &HashMap<String, Link>,
    place: usize,
    from: f64,
    lost: &mut bool,
) -> Option<Cache> {
    let (root, unknown) = wide::tree(definition, 179)?;
    *lost |= unknown;
    let mut r = root.data;
    let [refreshed, least, created, flags] = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
    let missing = r.i32()?;
    let date = r.f64()?;
    let more = r.u8()?;
    let count = r.u32()?;
    let by = r.wide()?;
    let is_new = created >= NEW;
    let number = u16::try_from(place + 1).ok()?;

    let mut globals = Records::default();
    globals.number(0x00D5, number);
    let kind = source(root.child(185)?, books, &mut globals)?;
    let of_cache = |kind: u8, data: &[u8], out: &mut Records| newer(class::CACHE, kind, data, out);
    of_cache(0, &u32::from(number).to_le_bytes(), &mut globals);
    let mut data = vec![0; 6];
    data.u32(missing as u32);
    data.extend([
        refreshed.min(NEWEST).max(if is_new { NEW } else { 0 }),
        least.min(NEW),
    ]);
    data.f64(date);
    data.u16(0);
    of_cache(2, &data, &mut globals);
    of_cache(0x18, &[created.min(NEWEST)], &mut globals);
    if is_new {
        of_cache(SINCE, &[2], &mut globals);
        of_cache(0x41, &[more >> 3 & 1 | (more >> 2 & 1) << 1], &mut globals);
        let real = flags >> 4 & 1 | (flags >> 1 & 1) << 1;
        of_cache(0x34, &[real], &mut globals);
        of_cache(SINCE, &[LAST], &mut globals);
    }
    of_cache(LAST, &[], &mut globals);

    let list = root.child(181)?;
    let all: Vec<_> = list.all(183).collect();
    let mut calculated = HashSet::new();
    for (field, record) in all.iter().enumerate() {
        let values = record.child(189).into_iter().flat_map(|v| &v.inner);
        for (place, item) in values.enumerate() {
            if (27..=32).contains(&item.kind) {
                let more = item.data.0.len().checked_sub(6)?;
                if item.data.0[more] & 2 != 0 {
                    calculated.insert((field as u32, place as i32));
                }
            }
        }
    }
    let mut fields = Vec::new();
    let mut written = Records::default();
    let mut stored = Vec::new();
    for (place, record) in all.iter().enumerate() {
        fields.push(cache_field(
            record,
            place,
            from,
            &calculated,
            &mut stored,
            &mut written,
            lost,
        )?);
    }
    let kept = match rows.filter(|_| flags & 1 != 0) {
        Some(rows) => Some(rows_of(rows, &stored)?),
        None => None,
    };

    let mut stream = Records::default();
    let mut data = Vec::new();
    data.u32(kept.as_ref().map_or(count, |(count, _)| *count));
    data.u16(number);
    // Excel 2003 has to work out the tables of later versions again before
    // it changes them.
    let mut bits = moved((flags & !1).into(), OF_CACHE) | u32::from(kept.is_some());
    if is_new {
        bits = bits & !(1 << 5) | 1 << 1;
    }
    data.u16(bits as u16);
    data.u16(0x0AAA);
    data.u16(short(stored.len() as u32)?);
    data.u16(short(all.len() as u32)?);
    data.u16(0);
    data.u16(kind);
    let who = Some(&by[..]).filter(|by| more & 1 != 0 && !by.is_empty());
    let mut text = Vec::new();
    counted(who, &mut data, &mut text);
    data.extend(text);
    stream.put(0x00C6, &data);
    let own = root.child(243);
    let formulas: Vec<_> = own.into_iter().flat_map(|list| list.all(245)).collect();
    let mut data = Vec::new();
    data.f64(date);
    data.u32(formulas.len() as u32);
    stream.put(0x0122, &data);
    for record in formulas {
        let mut r = record.data;
        let field = r.i32()?;
        formula(&mut r, record.child(253), &calculated, &mut stream)?;
        rule_in(record)?.put_older(&Axes::default(), &mut stream)?;
        let mut data = Vec::new();
        data.u16(0);
        data.u16(match field {
            -1 => u16::MAX,
            field => field_of(field)?,
        });
        stream.put(0x0103, &data);
    }
    stream.0.extend(written.0);
    stream
        .0
        .extend(kept.map(|(_, rows)| rows.0).unwrap_or_default());
    stream.mark(super::END);
    Some(Cache {
        fields,
        globals: globals.0,
        stream: stream.0,
    })
}

/// How a field that is in the source has its values in the rows: as the
/// places of so many listed, or as they are.
struct Stored {
    count: usize,
    kind: wide::Stored,
}

/// The records of the field `record`, number `place` of its cache: its
/// name, and whether it is calculated.
fn cache_field(
    record: &wide::Record,
    place: usize,
    from: f64,
    calculated: &HashSet<(u32, i32)>,
    stored: &mut Vec<Stored>,
    out: &mut Records,
    lost: &mut bool,
) -> Option<(String, bool)> {
    let mut r = record.data;
    let flags = r.u16()?;
    r.u32()?;
    let kind = r.i16()?;
    r.take(12)?;
    let name = r.wide()?;
    if name.encode_utf16().count() > MOST_TEXT {
        return None;
    }
    // Another name for it has no place here.
    if flags >> 3 & 1 != 0 {
        r.wide()?;
        *lost = true;
    }
    let is_calculated = flags >> 8 & 1 != 0;
    let is_own = flags >> 2 & 1 != 0;
    let values = record.child(189);
    let mut kinds = 0;
    let mut count = 0;
    if let Some(values) = values {
        kinds = { values.data }.u16()?;
        count = values.inner.len();
    }
    let group = record.child(219);
    let (mut parent, mut base) = (-1, -1);
    if let Some(group) = group {
        let mut r = group.data;
        (parent, base) = (r.i32()?, r.i32()?);
    }
    let range = group.and_then(|g| g.child(223));
    let list = |kind: u16, item: u16| -> Vec<&wide::Record> {
        let list = group.and_then(|g| g.child(kind));
        list.into_iter().flat_map(|l| l.all(item)).collect()
    };
    let groups: Vec<_> = group
        .and_then(|g| g.child(221))
        .map(|list| list.inner.iter().collect())
        .unwrap_or_default();
    let places = list(225, 26);
    if count.max(groups.len()).max(places.len()) > MOST_ITEMS {
        return None;
    }

    let has = |bit: u16| kinds & bit != 0;
    let dates = has(wide::DATES);
    let numbers = has(wide::NUMBERS) && !dates;
    let mut bits = 0;
    for (at, set) in [
        (0, count > 0 || !groups.is_empty() || is_calculated),
        (3, parent >= 0),
        (4, range.is_some()),
        (5, numbers || is_calculated),
        (6, numbers && has(1 << 7)),
        (7, has(wide::TEXTS) && is_own),
        (8, numbers || dates),
        (9, count > 255),
        (10, is_own && !dates || is_calculated),
        (11, dates),
        (12, count > 0),
        (13, flags & 1 != 0),
        (15, is_calculated),
    ] {
        bits |= u16::from(set) << at;
    }
    let field = |place: i32| match place {
        -1 => Some(u16::MAX),
        place => field_of(place),
    };
    let mut data = Vec::new();
    data.u16(bits);
    data.u16(field(parent)?);
    data.u16(field(if is_calculated { place as i32 } else { base })?);
    data.u16(count.max(groups.len()) as u16);
    data.u16(groups.len() as u16);
    data.u16(places.len() as u16);
    data.u16(count as u16);
    data.long(&name);
    out.put(0x00C7, &data);
    out.put(0x01BB, &kind.to_le_bytes());
    if is_calculated {
        formula(&mut r, record.child(253), calculated, out)?;
    }
    for item in groups {
        listed(item, out)?;
    }
    if let Some(range) = range {
        let mut r = range.data;
        let (by, flags) = (r.u8()?, r.u8()?);
        let numbers = [r.f64()?, r.f64()?, r.f64()?];
        out.number(0x00D8, u16::from(flags & 3) | u16::from(by) << 2);
        if by == 0 {
            // Days grouped by a number of them are grouped by days.
            (flags & 4 == 0).then_some(())?;
            for number in numbers {
                out.put(0x00C9, &number.to_le_bytes());
            }
        } else {
            for number in &numbers[..2] {
                out.put(0x00CE, &day(*number, from)?);
            }
            out.number(0x00CC, numbers[2] as i16 as u16);
        }
    }
    if !places.is_empty() {
        let mut data = Vec::new();
        for item in places {
            let mut r = item.data;
            data.u16(short(r.u32()?)?);
        }
        out.put(0x00D9, &data);
    }
    for item in values.into_iter().flat_map(|v| &v.inner) {
        listed(item, out)?;
    }
    if is_own {
        stored.push(Stored {
            count,
            kind: wide::Stored::of(kinds, count),
        });
    }
    Some((name, is_calculated))
}

/// The rows of a cache of which .xlsb has the records `part`, and how many
/// there are.
fn rows_of(part: &[u8], fields: &[Stored]) -> Option<(u32, Records)> {
    let mut records = xlsb::records(part);
    let (193, mut r) = records.next()? else {
        return None;
    };
    let count = r.u32()?;
    let mut out = Records::default();
    let mut found = 0;
    loop {
        let (kind, mut row) = records.next()?;
        match kind {
            194 => break,
            33 | 34 => {}
            _ => return None,
        }
        found += 1;
        let mut places = Vec::new();
        let mut values = Records::default();
        for field in fields {
            // A row says all in one record where each value is of the kind
            // its field has.
            let (kind, mut r) = if kind == 34 {
                records.next()?
            } else {
                let kind = match field.kind {
                    wide::Stored::Listed => 26,
                    wide::Stored::Number => 21,
                    wide::Stored::Date => 25,
                    wide::Stored::Text => 24,
                };
                (kind, row)
            };
            if field.count > 0 {
                (kind == 26).then_some(())?;
                let place = r.u32().filter(|p| (*p as usize) < field.count)?;
                if field.count > 255 {
                    places.u16(place as u16);
                } else {
                    places.push(place as u8);
                }
            } else {
                value(kind, &mut r, &mut values)?;
            }
            row = r;
        }
        if !places.is_empty() {
            out.put(0x00C8, &places);
        }
        out.0.extend(values.0);
    }
    (found == count).then_some((count, out))
}

// The tables.

/// What a table has that the format does not.
#[derive(Default)]
struct Beyond {
    settings: bool,
    calculations: bool,
    repeated: bool,
    alt_text: bool,
}

impl Writer<'_> {
    /// Adds the records of the PivotTables of the sheet in `part`.
    pub(super) fn pivots(&mut self, part: &str, out: &mut Records) {
        for link in ordered(self.archive, part, "pivotTable") {
            if self.pivot(&link.target, out).is_none() {
                self.lost.add(GONE);
            }
        }
    }

    /// Adds the records of the table in `name`; a cache made for one that
    /// cannot be is taken out again, for another table to have it made.
    fn pivot(&mut self, name: &str, out: &mut Records) -> Option<()> {
        let count = self.pivots.caches.len();
        let made = self.pivot_and_cache(name, out);
        if made.is_none() && self.pivots.caches.len() > count {
            self.pivots.caches.truncate(count);
            self.pivots.in_vain += 1;
            let is_enough = self.pivots.in_vain > MOST_IN_VAIN;
            self.pivots.known.retain(|_, place| {
                let was_made = place.is_some_and(|place| place >= count);
                if was_made {
                    *place = None;
                }
                !was_made || is_enough
            });
        }
        made
    }

    fn pivot_and_cache(&mut self, name: &str, out: &mut Records) -> Option<()> {
        let cache_part = ordered(self.archive, name, "pivotCacheDefinition")
            .into_iter()
            .next()?
            .target
            .to_ascii_lowercase();
        let place = match self.pivots.known.get(&cache_part) {
            Some(known) => (*known)?,
            None => {
                let made = self.cache(&cache_part);
                let place = made.is_some().then_some(self.pivots.caches.len());
                self.pivots.caches.extend(made);
                self.pivots.known.insert(cache_part, place);
                place?
            }
        };
        let records = self.pivots.read.parts.get(&name.to_ascii_lowercase())?;
        let (root, unknown) = wide::tree(records, 280)?;
        let mut beyond = Beyond {
            settings: unknown,
            ..Beyond::default()
        };
        let fields = &self.pivots.caches[place].fields;
        let made = self.pivot_table(&root, fields, place, &mut beyond)?;
        out.0.extend(made.0);
        for (is, what) in [
            (beyond.settings, SETTINGS),
            (beyond.calculations, CALCULATIONS),
            (beyond.repeated, REPEATED),
            (beyond.alt_text, ALT_TEXT),
        ] {
            if is {
                self.lost.add(what);
            }
        }
        Some(())
    }

    /// The cache in `name`, a part's in lower case.
    fn cache(&mut self, name: &str) -> Option<Cache> {
        let place = self.pivots.caches.len();
        let definition = self.pivots.read.parts.get(name)?;
        let books = links(self.archive, name);
        let rows = books
            .values()
            .find(|link| link.kind == "pivotCacheRecords" && !link.external)
            .and_then(|link| {
                let name = link.target.to_ascii_lowercase();
                self.pivots.read.parts.get(&name)
            });
        let mut lost = false;
        let from = self.pivots.from;
        let made = cache(
            definition,
            rows.map(|rows| &rows[..]),
            &books,
            place,
            from,
            &mut lost,
        )?;
        if lost {
            self.lost.add(SETTINGS);
        }
        Some(made)
    }

    fn pivot_table(
        &self,
        root: &wide::Record,
        of_cache: &[(String, bool)],
        cache: usize,
        beyond: &mut Beyond,
    ) -> Option<Records> {
        let mut r = root.data;
        let created = r.u8()?;
        let mut flags = [0; 16];
        flags[..11].copy_from_slice(r.take(11)?);
        let flags = u128::from_le_bytes(flags);
        let [axis, wrap, updated, least] = [r.u8()?, r.u8()?, r.u8()?, r.u8()?];
        let position = r.i32()?;
        let format = r.u16()?;
        r.take(10)?;
        let name = r.wide()?;
        let mut texts: HashMap<&str, String> = HashMap::new();
        for (text, bit, there) in wide::VIEW_TEXTS {
            if (flags >> bit & 1 != 0) == *there {
                texts.insert(text, r.wide()?);
            }
        }
        let text = |name: &str| texts.get(name).map(|text| &text[..]);
        let is_new = created >= NEW;

        let place = root.child(314)?;
        let mut r = place.data;
        let cells = [r.u32()?, r.u32()?, r.u32()?, r.u32()?];
        if cells[1] >= ROWS || cells[3] >= COLS {
            return None;
        }
        let starts = [r.u32()?, r.u32()?, r.u32()?];
        let pages_around = [r.u32()?, r.u32()?];

        let inner = |outer: u16, kind: u16| -> Vec<&wide::Record> {
            let lists = root.all(outer);
            lists.flat_map(|list| list.all(kind)).collect()
        };
        let fields = inner(287, 285);
        let pages = inner(291, 289);
        let values = inner(295, 293);
        if fields.len() != of_cache.len() {
            return None;
        }
        // The fields on the rows and the columns.
        let mut on_axes = [Vec::new(), Vec::new()];
        for (list, kind) in on_axes.iter_mut().zip([309, 311]) {
            if let Some(record) = root.child(kind) {
                let mut r = record.data;
                for _ in 0..r.u32()? {
                    list.push(field_of(r.i32()?)? as i16);
                }
            }
        }
        let mut axes = Axes::default();
        for (at, list) in on_axes.iter().enumerate() {
            for (place, field) in list.iter().enumerate() {
                let place = (1 << at, place as u16);
                axes.0.insert((*field).into(), place);
            }
        }
        for (place, page) in pages.iter().enumerate() {
            let mut r = page.data;
            axes.0.insert(r.i32()?, (4, place as u16));
        }
        let lines = [inner(299, 297), inner(301, 297)];

        let mut out = Records::default();
        let mut data = Vec::new();
        data.range(cells);
        for start in starts {
            data.u16(u16::try_from(start).ok()?);
        }
        data.u16(cache as u16);
        data.u16(0);
        data.u16(if axis == 1 { 1 } else { 2 });
        data.u16(i16::try_from(position).ok()? as u16);
        for count in [
            fields.len(),
            on_axes[0].len(),
            on_axes[1].len(),
            pages.len(),
            values.len(),
            lines[0].len(),
            lines[1].len(),
        ] {
            data.u16(u16::try_from(count).ok()?);
        }
        data.u16(moved(flags, OF_VIEW) as u16);
        data.u16(format);
        let mut after = Vec::new();
        counted(Some(&name), &mut data, &mut after);
        let caption = text("dataCaption").unwrap_or_default();
        counted(Some(caption), &mut data, &mut after);
        data.extend(after);
        out.put(0x00B0, &data);

        for (record, (_, is_calculated)) in fields.iter().zip(of_cache) {
            self.pivot_field(record, *is_calculated, beyond, &mut out)?;
        }
        for list in &on_axes {
            if !list.is_empty() {
                let mut data = Vec::new();
                list.iter().for_each(|field| data.u16(*field as u16));
                out.put(0x00B4, &data);
            }
        }
        if !pages.is_empty() {
            let mut data = Vec::new();
            for page in &pages {
                let mut r = page.data;
                data.u16(field_of(r.i32()?)?);
                data.u16(item_of(r.u32()?)?);
                // The list it is chosen from is an object Excel makes.
                data.u16(u16::MAX);
            }
            out.put(0x00B6, &data);
        }
        for record in &values {
            self.value_field(record, beyond, &mut out)?;
        }
        for (list, fields) in lines.iter().zip(&on_axes) {
            put_lines(list, fields, &mut out)?;
        }
        self.after_lines(
            root,
            (flags, wrap),
            pages_around,
            &texts,
            &axes,
            &mut out,
            beyond,
        )?;

        let mut data = vec![0x02, 0x08, 0, 0, 1, 0];
        data.u16(if is_new { 2 } else { 1 });
        data.u32(moved(flags, OF_TAG));
        data.extend([
            updated.clamp(if is_new { NEW } else { 0 }, 8),
            least.min(NEW),
        ]);
        data.extend([0x10, 0]);
        data.long(&String::from_utf16_lossy(&limited(&name, MOST_TEXT)));
        data.u16(0);
        out.put(0x0802, &data);
        // Whether a field has its items in the form of an outline.
        let mut outline = false;
        for field in &fields {
            let mut r = field.data;
            r.take(8)?;
            outline |= r.u32()? >> 6 & 1 != 0;
        }
        let mut data = vec![0x10, 0x08];
        data.u16(if is_new { 2 } else { 0 });
        data.u32(0);
        data.u32(moved(flags, OF_PRINT) | u32::from(is_new && outline) << 2);
        data.u16(format);
        let grand = text("grandTotalCaption").unwrap_or_default();
        data.long(&String::from_utf16_lossy(&limited(grand, MOST_TEXT)));
        out.put(0x0810, &data);
        if created > 0 {
            newer_text(class::VIEW, 0, &name, &mut out);
            let mut data = vec![created];
            data.u32(flags as u32 & 0x00FF_FFFF);
            newer(class::VIEW, 2, &data, &mut out);
            self.newer_records(
                root, flags, is_new, &fields, of_cache, &axes, &texts, &mut out,
            )?;
            newer(class::VIEW, LAST, &[], &mut out);
        }
        Some(out)
    }

    fn pivot_field(
        &self,
        record: &wide::Record,
        is_calculated: bool,
        beyond: &mut Beyond,
        out: &mut Records,
    ) -> Option<()> {
        let field = Field::read(record)?;
        let subtotals = field.look & 0xFFF;
        let items: Vec<_> = record.all(283).flat_map(|list| list.all(282)).collect();
        if items.len() > MOST_ITEMS {
            return None;
        }
        let mut data = Vec::new();
        data.u16(field.axis.into());
        data.u16(subtotals.count_ones() as u16);
        data.u16(subtotals as u16);
        data.u16(items.len() as u16);
        let mut text = Vec::new();
        counted(field.name.as_deref(), &mut data, &mut text);
        data.extend(text);
        out.put(0x00B1, &data);
        for item in items {
            let mut r = item.data;
            let kind = r.u8()?;
            let flags = r.u16()?;
            let place = r.i32()?;
            let name = if flags >> 4 & 1 != 0 {
                Some(r.wide()?)
            } else {
                None
            };
            let mut data = Vec::new();
            data.u16(kind.into());
            data.u16(moved(flags.into(), OF_ITEM) as u16);
            data.u16(match place {
                place if kind != 0 || place < 0 => u16::MAX,
                place => short(place as u32)?,
            });
            let mut text = Vec::new();
            counted(name.as_deref(), &mut data, &mut text);
            data.extend(text);
            out.put(0x00B2, &data);
        }
        let mut flags = moved(field.flags.into(), OF_FIELD);
        flags |= u32::from(field.flags >> 4 & 1 == 0) << 5 | u32::from(is_calculated) << 13;
        flags |= (field.shown.clamp(0, 255) as u32) << 24;
        let (by, sort) = field.sort;
        if sort.is_some() {
            // Only newer records say what else it is sorted by.
            const SORTED: u32 = 9;
            flags &= !(1 << SORTED);
        }
        let mut data = Vec::new();
        data.u32(flags);
        data.u16(by.unwrap_or(u16::MAX));
        data.u16(match field.rank {
            rank if rank < 0 => u16::MAX,
            rank => short(rank as u32)?,
        });
        data.u16(self.styles.number_given(field.format));
        let mut text = Vec::new();
        counted(field.subtotal.as_deref(), &mut data, &mut text);
        data.extend([0; 8]);
        data.extend(text);
        out.put(0x0100, &data);
        for more in record.all(1061) {
            let mut r = more.data;
            r.u32()?;
            beyond.repeated |= r.u32()? != 0;
        }
        Some(())
    }

    fn value_field(
        &self,
        record: &wide::Record,
        beyond: &mut Beyond,
        out: &mut Records,
    ) -> Option<()> {
        let mut r = record.data;
        let [field, function, shown] = [r.u32()?, r.u32()?, r.u32()?];
        let (base, item, format) = (r.i32()?, r.u32()?, r.u32()?);
        let name = if r.u8()? != 0 { Some(r.wide()?) } else { None };
        let mut data = Vec::new();
        data.u16(short(field)?);
        data.u16(function as u16);
        data.u16(shown as u16);
        // Neither means anything where a value is shown as it is.
        data.u16(u32::try_from(base).ok().and_then(short).unwrap_or(0));
        data.u16(match item_of(item) {
            Some(item) => item,
            None if shown == 0 || item == NO_ITEM_WIDE => 0,
            None => return None,
        });
        data.u16(self.styles.number_given(format));
        let mut text = Vec::new();
        counted(name.as_deref(), &mut data, &mut text);
        data.extend(text);
        out.put(0x00C5, &data);
        beyond.calculations |= record.child(1044).is_some();
        Some(())
    }

    /// What comes after the lines: the captions, the pages' places and the
    /// formats.
    #[expect(clippy::too_many_arguments, reason = "all of a table's own")]
    fn after_lines(
        &self,
        root: &wide::Record,
        (flags, wrap): (u128, u8),
        around: [u32; 2],
        texts: &HashMap<&str, String>,
        axes: &Axes,
        out: &mut Records,
        beyond: &mut Beyond,
    ) -> Option<()> {
        let mut formats = Records::default();
        let mut count = 0;
        for record in root.all(305).flat_map(|list| list.all(303)) {
            let mut r = record.data;
            let (kind, look) = (r.u16()?, r.u32()?);
            let look = usize::try_from(look).ok().and_then(|at| self.looks.get(at));
            let look = look.map(|look| Look::new(look, &self.styles.colors).whole());
            let mut data = Vec::new();
            data.u16(kind);
            data.u16(look.as_ref().map_or(0, |look| look.len() as u16));
            let mut rule = Records::default();
            let made = rule_in(record).and_then(|r| r.put_older(axes, &mut rule));
            if made.is_none() {
                beyond.settings = true;
                continue;
            }
            formats.put(0x00FB, &data);
            formats.0.append(&mut rule.0);
            if let Some(look) = look {
                formats.put(0x00F4, &look);
            }
            count += 1;
        }
        let mut data = Vec::new();
        let mut text = Vec::new();
        let mut put = |name: &str, sizes: &mut Vec<u8>| {
            counted(texts.get(name).map(|text| &text[..]), sizes, &mut text);
        };
        data.u16(u16::try_from(count).ok()?);
        put("errorCaption", &mut data);
        put("missingCaption", &mut data);
        put("tag", &mut data);
        data.u16(0);
        for count in around {
            data.u16(u16::try_from(count).ok()?);
        }
        // Bit 9 is set by every Excel.
        data.u32(moved(flags, OF_EXTRAS) | u32::from(wrap) << 1 | 1 << 9);
        put("pageStyle", &mut data);
        put("pivotTableStyle", &mut data);
        put("vacatedStyle", &mut data);
        data.extend(text);
        out.put(0x00F1, &data);
        out.0.extend(formats.0);
        for more in root.all(1062) {
            let mut r = more.data;
            r.u32()?;
            // That no row says "Values" the cells show by themselves.
            beyond.repeated |= r.u32()? & 1 != 0;
            r.u8()?;
            for _ in 0..2 {
                let text = r.wide_or_none()?;
                beyond.alt_text |= text.is_some_and(|text| !text.is_empty());
            }
        }
        Some(())
    }

    /// What is newer than Excel 2002 about a table.
    #[expect(clippy::too_many_arguments, reason = "all of a table's own")]
    fn newer_records(
        &self,
        root: &wide::Record,
        flags: u128,
        is_new: bool,
        fields: &[&wide::Record],
        of_cache: &[(String, bool)],
        axes: &Axes,
        texts: &HashMap<&str, String>,
        out: &mut Records,
    ) -> Option<()> {
        if is_new {
            let bits = moved(flags, OF_2007) | ((flags >> 12) as u32) << 20;
            newer(class::VIEW, 0x19, &bits.to_le_bytes(), out);
        }
        for (record, (name, _)) in fields.iter().zip(of_cache) {
            let field = Field::read(record)?;
            if field.look >> 17 & 1 != 0 {
                newer_text(class::FIELD, 0, name, out);
                newer(class::FIELD, 2, &[1], out);
                newer(class::FIELD, LAST, &[], out);
            }
            if is_new {
                field.put_newer(name, axes, out);
            }
        }
        if let Some(style) = root.child(513) {
            let mut r = style.data;
            let mut data = vec![0; 6];
            data.u16(r.u16()? & 0x3E);
            let units = limited(&r.wide_or_none()?.unwrap_or_default(), MOST_TEXT);
            data.u16(units.len() as u16);
            units.iter().for_each(|unit| data.u16(*unit));
            newer(class::VIEW, 0x1E, &data, out);
        }
        if !is_new {
            return Some(());
        }
        for (kind, name) in [(0x21, "rowHeaderCaption"), (0x22, "colHeaderCaption")] {
            if let Some(text) = texts.get(name) {
                newer_text(class::VIEW, kind, text, out);
            }
        }
        newer(class::VIEW, SINCE, &[2], out);
        let conditions: Vec<_> = root.all(560).flat_map(|list| list.all(558)).collect();
        if !conditions.is_empty() {
            let count = conditions.len() as u32;
            newer(class::CONDITIONS, 0, &count.to_le_bytes(), out);
            for record in conditions {
                let rules: Vec<_> = record.all(641).flat_map(|list| list.all(247)).collect();
                let mut data = after_nothing(record.data.0.get(..12)?);
                data.u32(rules.len() as u32);
                newer(class::CONDITION, 0x35, &data, out);
                for record in rules {
                    rule(record)?.put_newer(axes, out);
                }
                newer(class::CONDITION, LAST, &[], out);
            }
            newer(class::CONDITIONS, LAST, &[], out);
        }
        let filters: Vec<_> = root.all(599).flat_map(|list| list.all(601)).collect();
        if !filters.is_empty() {
            let count = filters.len() as u32;
            newer(class::FILTERS, 0, &count.to_le_bytes(), out);
            for record in filters {
                filter(record, out)?;
            }
            newer(class::FILTERS, LAST, &[], out);
        }
        newer(class::VIEW, SINCE, &[LAST], out);
        Some(())
    }
}

/// No item among those of a field, as .xlsb says it.
const NO_ITEM_WIDE: u32 = 0x0010_0100;

/// A field of a table.
struct Field {
    axis: u8,
    look: u32,
    format: u32,
    flags: u32,
    shown: i32,
    rank: i32,
    name: Option<String>,
    subtotal: Option<String>,
    /// The value it is sorted by, or the cells where that is not all.
    sort: (Option<u16>, Option<Rule>),
}

impl Field {
    fn read(record: &wide::Record) -> Option<Self> {
        let mut r = record.data;
        let axis = r.u8()?;
        let look = r.take(3)?;
        let look = u32::from_le_bytes([look[0], look[1], look[2], 0]);
        let format = r.u32()?;
        let flags = r.u32()?;
        let (shown, rank) = (r.i32()?, r.i32()?);
        let name = if look >> 21 & 1 != 0 {
            Some(r.wide()?)
        } else {
            None
        };
        let subtotal = if look >> 22 & 1 != 0 {
            Some(r.wide()?)
        } else {
            None
        };
        let sort = match record.child(459) {
            Some(area) => {
                let rule = rule_in(area)?;
                match &rule.names[..] {
                    [name] if name.field as i32 == VALUES.into() && name.items.len() == 1 => {
                        (Some(name.items[0] as u16), None)
                    }
                    _ => (None, Some(rule)),
                }
            }
            None => (None, None),
        };
        Some(Self {
            axis,
            look,
            format,
            flags,
            shown,
            rank,
            name,
            subtotal,
            sort,
        })
    }

    /// What Excel 2007 says of it, which is called `name` in the cache.
    fn put_newer(&self, name: &str, axes: &Axes, out: &mut Records) {
        let own = class::FIELD_2007;
        newer_text(own, 0, name, out);
        let bits = (self.look >> 20 & 1) << 3 | (self.flags >> 18 & 1) << 5;
        newer(own, 0x19, &bits.to_le_bytes(), out);
        newer(own, SINCE, &[2], out);
        if self.shown > 255 {
            newer(own, 0x37, &self.shown.to_le_bytes(), out);
        }
        if let (_, Some(rule)) = &self.sort {
            let ascending = self.flags >> wide::SORTED[1] & 1;
            newer(class::SORT, 0, &ascending.to_le_bytes(), out);
            rule.put_newer(axes, out);
            newer(class::SORT, LAST, &[], out);
        }
        newer(own, SINCE, &[LAST], out);
        newer(own, LAST, &[], out);
    }
}

/// The rows or the columns of a table, on an axis with these fields.
fn put_lines(lines: &[&wide::Record], fields: &[i16], out: &mut Records) -> Option<()> {
    let values = fields.iter().position(|field| *field == VALUES);
    let mut data = Vec::new();
    // Each says all of its items, those of the line before too.
    let mut items = vec![NO_ITEM; fields.len()];
    for line in lines {
        let mut r = line.data;
        let same = usize::from(r.u16()?);
        let kind = r.u8()?;
        r.u8()?;
        let count = r.u32()? as usize;
        let value = r.u32()?;
        let used = same.checked_add(count).filter(|n| *n <= fields.len());
        // The totals of all have an item even where the axis has no field.
        let used = match kind {
            13 => used.unwrap_or(0).min(1),
            _ => used?,
        };
        if let Some(record) = line.child(388) {
            let mut r = record.data;
            for item in items.get_mut(same..used)? {
                let place = r.u32()?;
                *item = if place == NO_ITEM_WIDE {
                    NO_ITEM
                } else {
                    short(place)?
                };
            }
        }
        items.get_mut(used..)?.fill(NO_ITEM);
        let is_total = (1..=13).contains(&kind);
        let mut flags = (value as u16 & 0xFF) << 1 | u16::from(is_total) << 9;
        flags |= u16::from(kind == 13) << 11;
        if let Some(values) = values {
            flags |= 1 << 12 | u16::from(is_total && (values >= used || kind == 13));
        }
        flags |= u16::from(used < fields.len()) << 14 | u16::from(kind == 14) << 13;
        data.u16(same as u16);
        data.u16(kind.into());
        data.u16(used as u16);
        data.u16(flags);
        items.iter().for_each(|item| data.u16(*item));
    }
    if !lines.is_empty() {
        out.put(0x00B5, &data);
    }
    Some(())
}

/// A filter by labels, dates or values.
fn filter(record: &wide::Record, out: &mut Records) -> Option<()> {
    let own = class::ADVANCED;
    let mut r = record.data;
    let field = r.u32()?;
    let property = r.i32()?;
    let kind = r.u32()?;
    r.i32()?;
    let id = r.u32()?;
    let measure = r.i32()?;
    r.i32()?;
    let there = r.u16()?;
    newer(own, 0, &id.to_le_bytes(), out);
    let mut data = vec![0; 6];
    data.u32(field);
    data.u32(property as u32);
    data.u32(kind);
    data.u32(u32::MAX);
    data.u32(measure.max(0) as u32);
    data.u32(if measure < 0 { 0 } else { u32::MAX });
    newer(own, 0x38, &data, out);
    for (at, kind) in [0x2F, 0x39, 0x3A, 0x3B].into_iter().enumerate() {
        if there >> at & 1 != 0 {
            newer_text(own, kind, &r.wide()?, out);
        }
    }
    let column = record.child(161).and_then(|r| r.child(163));
    let first = column.and_then(|c| c.inner.first());
    let mut texts = Vec::new();
    let mut data = vec![0; 6];
    match first.map(|f| (f.kind, f)) {
        None => data.extend([0; 36]),
        Some((170, top)) => {
            let mut r = top.data;
            let flags = r.u8()?;
            let many = r.f64()?;
            data.u32(3);
            data.u32(1);
            data.u32(1 + u32::from(flags >> 1 & 1));
            data.u16(u16::from(flags & 1));
            data.f64(many);
            data.extend([0; 14]);
        }
        Some((171, dynamic)) => {
            let mut r = dynamic.data;
            data.u32(r.u32()?);
            data.extend([0; 32]);
        }
        Some((165, list)) => {
            let [value] = &list.inner[..] else {
                return None;
            };
            let mut r = value.data;
            (value.kind == 167).then_some(())?;
            texts.push(r.wide()?);
            data.u32(0);
            data.u32(1);
            data.extend([6, 2, 1]);
            data.extend([0; 17]);
            data.u32(2);
            data.u32(0);
        }
        Some((172, list)) => {
            let mut r = list.data;
            let join = if r.u32()? != 0 { 1 } else { 2 };
            let count = list.inner.len();
            if !(1..=2).contains(&count) {
                return None;
            }
            data.u32(0);
            data.u32(count as u32);
            for one in &list.inner {
                let mut r = one.data;
                let head = r.take(10)?;
                data.extend(head);
                if head[0] == 6 {
                    texts.push(r.wide()?);
                } else if count == 2 {
                    texts.push(String::new());
                }
            }
            if count == 1 {
                data.extend([0; 10]);
            }
            data.u32(if count == 1 { 2 } else { join });
            data.u32(if count == 1 { 0 } else { join });
        }
        Some(_) => return None,
    }
    newer(own, 0x3C, &data, out);
    for (text, kind) in texts.iter().zip([0x3D, 0x3E]) {
        if !text.is_empty() {
            newer_text(own, kind, text, out);
        }
    }
    newer(own, LAST, &[], out);
    Some(())
}
