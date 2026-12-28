//! .xls files older than Excel 97: the records of BIFF2 to BIFF5, which
//! are rewritten as the ones BIFF8 has for the same and then read by its
//! reader (`xls.rs`). They hold less: text is bytes in the file's code
//! page, a sheet has 16,384 rows, strings stand in their cells, and each
//! sheet lists the sheets its formulas go to.
//!
//! BIFF5 is a workbook of Excel 5.0 and 95, as Excel still writes it
//! ("Microsoft Excel 5.0/95 Workbook"), and is compared with what Excel
//! reads of it. BIFF2 to BIFF4 are single sheets of Excel 2.x to 4.0,
//! which Excel's File Block refuses to open unless it is told to, so they
//! are read by the published layout alone (OpenOffice.org's documentation
//! of the format).

use std::collections::{BTreeMap, HashMap};

use encoding_rs::Encoding;

use super::reader::Bytes;
use super::xls::{BEGIN, CONTINUE, END, Record, Wide, spans, substream};
use crate::Error;

/// The version of the records in `stream`, 2 to 5 or 8; `None` when it
/// does not start as a workbook or a sheet does.
pub(super) fn version(stream: &[u8]) -> Option<u8> {
    let mut r = Bytes(stream);
    let kind = r.u16()?;
    let size = r.u16()?;
    let version = r.u16()?;
    match kind {
        BEGIN => Some(if version == 0x0600 { 8 } else { 5 }),
        0x0009 if size >= 4 => Some(2),
        0x0209 if size >= 4 => Some(3),
        0x0409 if size >= 4 => Some(4),
        _ => None,
    }
}

/// A stream rewritten, and what of it could not be.
pub(super) struct Rewritten {
    pub stream: Vec<u8>,
    pub lost: Vec<&'static str>,
}

/// The records of `stream`, of a version before 8, as BIFF8's.
pub(super) fn rewrite(stream: &[u8], version: u8) -> Result<Rewritten, Error> {
    let old = Old {
        version,
        page: encoding_rs::WINDOWS_1252,
        tabs: Vec::new(),
        tab_places: HashMap::new(),
        links: vec![Link::default(), Link::default()],
        link_places: HashMap::new(),
        pairs: Vec::new(),
        pair_places: HashMap::new(),
        looks: HashMap::new(),
        formats: 0,
        first_font: None,
        fonts: 0,
        characters: 8,
        strings: Out::default(),
        count: 0,
        palette: Vec::new(),
        lost: Vec::new(),
    };
    if version == 5 {
        old.workbook(stream)
    } else {
        old.single(stream)
    }
}

/// Records being written.
#[derive(Default)]
struct Out(Vec<u8>);

/// The most bytes put into one record of a text that goes on in others.
const PIECE: usize = 8000;

impl Out {
    /// Writes a record; one longer than a record can be is left out.
    fn put(&mut self, kind: u16, data: &[u8]) {
        if let Ok(size) = u16::try_from(data.len()) {
            self.0.extend(kind.to_le_bytes());
            self.0.extend(size.to_le_bytes());
            self.0.extend(data);
        }
    }

    /// Writes `head` and then `units`, going on in further records as
    /// text does: each starts with the byte that says how wide it is.
    fn put_text(&mut self, kind: u16, head: &[u8], units: &[u16]) {
        let mut kind = kind;
        let mut data = head.to_vec();
        for unit in units {
            if data.len() >= PIECE {
                self.put(kind, &data);
                kind = CONTINUE;
                data = vec![1];
            }
            data.extend(unit.to_le_bytes());
        }
        self.put(kind, &data);
    }
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// BIFF8's characters: the byte that says they are two bytes wide, and
/// they themselves.
fn wide(text: &str) -> Vec<u8> {
    let mut out = vec![1];
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

/// The same after their number in two bytes.
fn long(text: &str) -> Vec<u8> {
    let count = text.encode_utf16().count() as u16;
    [&count.to_le_bytes()[..], &wide(text)].concat()
}

/// After their number in one, which leaves out what is past it.
fn short(text: &str) -> Vec<u8> {
    let mut units = units(text);
    units.truncate(255);
    let mut out = vec![units.len() as u8, 1];
    out.extend(units.into_iter().flat_map(u16::to_le_bytes));
    out
}

/// The encoding of a code page, by its number in the file.
fn encoding(page: u16) -> &'static Encoding {
    use encoding_rs as e;
    match page {
        866 => e::IBM866,
        874 => e::WINDOWS_874,
        932 => e::SHIFT_JIS,
        936 => e::GBK,
        949 => e::EUC_KR,
        950 => e::BIG5,
        1250 => e::WINDOWS_1250,
        1251 => e::WINDOWS_1251,
        1253 => e::WINDOWS_1253,
        1254 => e::WINDOWS_1254,
        1255 => e::WINDOWS_1255,
        1256 => e::WINDOWS_1256,
        1257 => e::WINDOWS_1257,
        1258 => e::WINDOWS_1258,
        10000 | 0x8000 => e::MACINTOSH,
        10007 => e::X_MAC_CYRILLIC,
        _ => e::WINDOWS_1252,
    }
}

/// What another workbook's cell held: the bytes BIFF8 has for it.
type Kept = Vec<u8>;

/// Another workbook, or this one (the first) or the add-ins (the second),
/// as a record of BIFF8's stands for them.
#[derive(Default)]
struct Link {
    target: String,
    sheets: Vec<String>,
    /// The bytes their names come to.
    size: usize,
    sheet_places: HashMap<String, u16>,
    /// Its names, each with what it stands for as BIFF8 has it.
    names: Vec<(String, Vec<u8>)>,
    name_places: HashMap<String, u32>,
    values: BTreeMap<u16, BTreeMap<(u16, u8), Kept>>,
}

const OWN: u16 = 0;
const ADD_INS: u16 = 1;
/// The most bytes the names of another workbook's sheets come to: one
/// record has to hold them.
const MAX_LINKED: usize = 60_000;

impl Link {
    fn sheet(&mut self, name: &str) -> Option<u16> {
        if let Some(place) = self.sheet_places.get(name) {
            return Some(*place);
        }
        let size = self.size + long(name).len();
        if size > MAX_LINKED {
            return None;
        }
        self.size = size;
        let place = self.sheets.len() as u16;
        self.sheets.push(name.to_owned());
        self.sheet_places.insert(name.to_owned(), place);
        Some(place)
    }

    /// The number of a name of its, from 1.
    fn name(&mut self, name: String, meaning: Vec<u8>) -> u32 {
        *self.name_places.entry(name).or_insert_with_key(|name| {
            self.names.push((name.clone(), meaning));
            self.names.len() as u32
        })
    }
}

/// What a sheet's list of the sheets its formulas go to has at a place.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// A sheet of this workbook, or all of it.
    Own(Option<u16>),
    AddIns,
    /// Another workbook's, by its link's place, and a sheet of it.
    Other(u16, Option<u16>),
    Unknown,
}

/// A sheet's list, or the workbook's: each entry with its names.
#[derive(Default)]
struct Places(Vec<(Place, Vec<u32>)>);

struct Old {
    version: u8,
    page: &'static Encoding,
    tabs: Vec<String>,
    /// The first tab of each name.
    tab_places: HashMap<String, u16>,
    links: Vec<Link>,
    link_places: HashMap<String, u16>,
    /// A link and its first and last sheet: what formulas name by number.
    pairs: Vec<(u16, i16, i16)>,
    pair_places: HashMap<(u16, i16, i16), u16>,
    /// The formats made for BIFF2's cells, which say theirs themselves.
    looks: HashMap<[u8; 3], u16>,
    formats: u16,
    /// The first font's record, and how many there are.
    first_font: Option<Vec<u8>>,
    fonts: u16,
    /// How many characters wide the sheet's columns are.
    characters: u16,
    strings: Out,
    count: u32,
    palette: Vec<[u8; 3]>,
    lost: Vec<&'static str>,
}

/// A name, whose formula is read once the sheets are known.
struct Name<'a> {
    flags: u16,
    text: String,
    /// The list's entry that is the sheet it is of, from 1.
    place: u16,
    tokens: &'a [u8],
    extra: &'a [u8],
}

/// The format of a cell without one of its own.
const CELL: u16 = 15;
/// The number formats every file has from here on are its own.
const FIRST_FORMAT: u16 = 164;

impl Old {
    fn text(&self, bytes: &[u8]) -> String {
        self.page.decode_without_bom_handling(bytes).0.into_owned()
    }

    /// Text after its length in one byte.
    fn short(&self, r: &mut Bytes) -> Option<String> {
        let count = usize::from(r.u8()?);
        Some(self.text(r.take(count)?))
    }

    fn lose(&mut self, what: &'static str) {
        if !self.lost.contains(&what) {
            self.lost.push(what);
        }
    }

    // The workbook.

    fn workbook(mut self, stream: &[u8]) -> Result<Rewritten, Error> {
        let mut globals = Out::default();
        let mut starts = Vec::new();
        let mut tabs = Vec::new();
        let mut places = Places::default();
        let mut names = Vec::new();
        self.find_page(stream)?;
        for record in substream(stream) {
            let mut r = Bytes(record.data);
            if record.kind == 0x0085 {
                let mut read = || Some((r.u32()?, r.u8()?, r.u8()?, self.short(&mut r)?));
                let Some((at, state, kind, name)) = read() else {
                    continue;
                };
                if kind == 6 {
                    self.lose("macros");
                }
                starts.push(at as usize);
                tabs.push((state, kind));
                if let Ok(place) = u16::try_from(self.tabs.len()) {
                    self.tab_places.entry(name.clone()).or_insert(place);
                }
                self.tabs.push(name);
            } else if record.kind == 0x0018 {
                // Kept in its place whatever it holds: they go by number.
                names.push(self.name(record.data));
            }
        }
        for record in substream(stream) {
            if self.place(&mut places, &record).is_none() {
                let _ = self.global(&record, &mut globals);
            }
        }
        for name in names {
            self.put_name(&mut globals, &places, name);
        }
        let spans = spans(&starts, stream);
        let sheets: Vec<Vec<u8>> = spans.into_iter().map(|s| self.sheet(s)).collect();
        Ok(self.together(globals, &tabs, sheets))
    }

    /// A file that is one sheet, whose records are the workbook's too.
    fn single(mut self, stream: &[u8]) -> Result<Rewritten, Error> {
        let mut r = Bytes(stream);
        if r.take(6).is_some() && r.u16() == Some(0x0100) {
            return Err(Error::Corrupt(
                "it is a workbook of Excel 4.0, which zcel does not read".into(),
            ));
        }
        self.find_page(stream)?;
        self.tabs.push("Sheet1".into());
        let mut globals = Out::default();
        let mut names = Vec::new();
        if self.version == 2 {
            // A style, then the format cells have without one of their own.
            globals.put(0x00E0, &format_record(0, 0, 0xFFF5, 0x20, 0, 0, [0; 3]));
            globals.put(0x00E0, &format_record(0, 0, 1, 0x20, 0, 0, [0; 3]));
            self.formats = 2;
        }
        let mut font: Option<Vec<u8>> = None;
        let mut code = 0;
        for record in one_sheet(stream) {
            let mut r = Bytes(record.data);
            // In BIFF2 a font's colour is in the record after it.
            if let Some(mut font) = font.take() {
                if record.kind == 0x0045
                    && let Some(color) = r.u16()
                {
                    font[4..6].copy_from_slice(&color.to_le_bytes());
                }
                globals.put(0x0031, &font);
            }
            let _ = (|| match record.kind {
                0x0031 | 0x0231 => {
                    font = Some(self.old_font(&mut r)?);
                    self.fonts = self.fonts.saturating_add(1);
                    Some(())
                }
                0x001E | 0x041E => {
                    if record.kind == 0x041E {
                        r.u16()?;
                    }
                    let text = self.short(&mut r)?;
                    let id = format_place(code);
                    code = code.saturating_add(1);
                    globals.put(0x041E, &[&id.to_le_bytes()[..], &long(&text)].concat());
                    Some(())
                }
                0x0018 | 0x0218 => {
                    names.push(self.name(record.data));
                    Some(())
                }
                0x0243 | 0x0443 => {
                    let format = self.old_format(&mut r)?;
                    globals.put(0x00E0, &format);
                    Some(())
                }
                // Protection is the sheet's.
                0x0012 | 0x0013 | 0x003D => None,
                _ => self.global(&record, &mut globals),
            })();
        }
        if let Some(font) = font {
            globals.put(0x0031, &font);
        }
        let places = Places::default();
        for name in names {
            self.put_name(&mut globals, &places, name);
        }
        let sheet = self.records(one_sheet(stream), &places, &mut globals);
        Ok(self.together(globals, &[(0, 0)], vec![sheet]))
    }

    /// Finds the code page, wherever it is said, and refuses a file that
    /// is encrypted.
    fn find_page(&mut self, stream: &[u8]) -> Result<(), Error> {
        for record in one_sheet(stream) {
            match record.kind {
                0x0042 => {
                    if let Some(page) = Bytes(record.data).u16() {
                        self.page = encoding(page);
                    }
                }
                0x002F => {
                    return Err(Error::UnsupportedEncryption(
                        "it is only obscured, as before Excel 97".into(),
                    ));
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The stream of the records written: the workbook's, then the sheets'.
    fn together(mut self, mut globals: Out, tabs: &[(u8, u8)], sheets: Vec<Vec<u8>>) -> Rewritten {
        // What Excel writes a note in, which was the same in every file.
        let font = Wide::default().u16(180).u16(0).u16(81).u16(400).u16(0);
        let font = [&font.0[..], &[0, 0, 1, 0], &short("Tahoma")].concat();
        globals.put(0x0031, &font);
        for (i, link) in std::mem::take(&mut self.links).into_iter().enumerate() {
            put_link(&mut globals, i, &link);
        }
        for pairs in self.pairs.chunks(10_000) {
            let mut data = Wide::default().u16(pairs.len() as u16);
            for &(link, first, last) in pairs {
                data = data.u16(link).u16(first as u16).u16(last as u16);
            }
            globals.put(0x0017, &data.0);
        }
        globals.put(0x00FC, &Wide::default().u32(self.count).u32(self.count).0);
        globals.0.append(&mut self.strings.0);

        let mut out = Out::default();
        out.put(BEGIN, &[0, 6, 5, 0]);
        out.0.append(&mut globals.0);
        let names: Vec<Vec<u8>> = self.tabs.iter().map(|name| short(name)).collect();
        // Each tab's record is ten bytes and its name, and the end's four.
        let heads: usize = names.iter().map(|name| 10 + name.len()).sum();
        let mut at = out.0.len() + heads + 4;
        for ((name, sheet), &(state, kind)) in names.iter().zip(&sheets).zip(tabs) {
            let head = Wide::default().u32(at as u32).u8(state).u8(kind).0;
            out.put(0x0085, &[&head[..], name].concat());
            at += sheet.len();
        }
        out.put(END, &[]);
        for mut sheet in sheets {
            out.0.append(&mut sheet);
        }
        Rewritten {
            stream: out.0,
            lost: self.lost,
        }
    }

    fn global(&mut self, record: &Record, out: &mut Out) -> Option<()> {
        let mut r = Bytes(record.data);
        let r = &mut r;
        match record.kind {
            // Alike in both, or newer ones Excel puts beside the old.
            0x0022 | 0x0012 | 0x0019 | 0x0013 | 0x003D | 0x000E | 0x0892 => {
                out.put(record.kind, record.data);
            }
            0x0092 => {
                let mut colors = *r;
                for _ in 0..colors.u16()? {
                    let Some(&[red, green, blue, _]) = colors.take(4) else {
                        break;
                    };
                    self.palette.push([red, green, blue]);
                }
                out.put(record.kind, record.data);
            }
            0x0031 => {
                let mut head = r.take(14)?.to_vec();
                // Black in the workbook's own font, and so in every text
                // that has it, is the colour of the theme's text.
                if *self.first_font.get_or_insert(record.data.to_vec()) == record.data
                    && head[4..6] == [8, 0]
                {
                    head[4..6].copy_from_slice(&0x7FFF_u16.to_le_bytes());
                }
                let name = self.short(r)?;
                out.put(record.kind, &[head, short(&name)].concat());
                self.fonts = self.fonts.saturating_add(1);
            }
            0x041E => {
                let id = r.take(2)?;
                let code = self.short(r)?;
                out.put(record.kind, &[id, &long(&code)].concat());
            }
            0x00E0 => out.put(record.kind, &newer_format(r)?),
            0x0293 => {
                let bits = r.u16()?;
                if bits & 0x8000 != 0 {
                    out.put(record.kind, record.data);
                } else {
                    let name = self.short(r)?;
                    out.put(
                        record.kind,
                        &[&bits.to_le_bytes()[..], &long(&name)].concat(),
                    );
                }
            }
            _ => {}
        }
        Some(())
    }

    // Names, and what formulas refer to.

    fn name<'a>(&self, data: &'a [u8]) -> Name<'a> {
        let read = || {
            let mut r = Bytes(data);
            let r = &mut r;
            let mut flags = 0;
            let mut place = 0;
            let (count, size) = if self.version == 2 {
                r.take(3)?;
                (r.u8()?, u16::from(r.u8()?))
            } else {
                flags = r.u16()?;
                r.u8()?;
                (r.u8()?, r.u16()?)
            };
            if self.version == 5 {
                place = r.u16()?;
                r.take(6)?;
            }
            let bytes = r.take(count.into())?;
            let mut text = self.text(bytes);
            // One of Excel's own is a number, but for the newest.
            if text == "_FilterDatabase" {
                text = "\u{D}".into();
            }
            if matches!(text.as_bytes(), [..0x20]) {
                flags |= 0x20;
            }
            let tokens = r.take(size.into())?;
            Some(Name {
                flags,
                text,
                place,
                tokens,
                extra: r.0,
            })
        };
        read().unwrap_or(Name {
            flags: 2,
            text: "?".into(),
            place: 0,
            tokens: &[],
            extra: &[],
        })
    }

    fn put_name(&mut self, out: &mut Out, places: &Places, name: Name) {
        let (tokens, extra) = self.formula(places, name.tokens, name.extra);
        let sheet = match places.at(name.place) {
            Some(Place::Own(Some(sheet))) => sheet + 1,
            _ => 0,
        };
        let text = short(&name.text);
        let mut head = Wide::default()
            .u16(name.flags)
            .u8(0)
            .u8(text[0])
            .u16(tokens.len() as u16)
            .u16(0)
            .u16(sheet)
            .u32(0)
            .0;
        head.extend(&text[1..]);
        let whole = [&head[..], &tokens, &extra].concat();
        if whole.len() <= usize::from(u16::MAX) {
            out.put(0x0018, &whole);
        } else {
            // Its number stays taken.
            out.put(0x0018, &[2, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b'?']);
        }
    }

    /// Reads a record of the list of sheets formulas go to, and what is
    /// kept of them; `None` for any other.
    fn place(&mut self, places: &mut Places, record: &Record) -> Option<()> {
        if !matches!(record.kind, 0x0017 | 0x0023 | 0x0059 | 0x005A) {
            return None;
        }
        let mut r = Bytes(record.data);
        let r = &mut r;
        let _ = (|| {
            match record.kind {
                0x0017 => {
                    let place = self.linked(r).unwrap_or(Place::Unknown);
                    places.0.push((place, Vec::new()));
                }
                0x0023 => {
                    let name = r.take(6).and_then(|_| self.short(r)).unwrap_or_default();
                    let meaning = name_meaning(places, r).unwrap_or_default();
                    let (place, names) = places.0.last_mut()?;
                    let link = match *place {
                        Place::AddIns => ADD_INS,
                        Place::Other(link, _) => link,
                        _ => OWN,
                    };
                    names.push(self.links[usize::from(link)].name(name, meaning));
                }
                0x005A => {
                    let Place::Other(link, Some(sheet)) = places.0.last()?.0 else {
                        return None;
                    };
                    let (last, first) = (r.u8()?, r.u8()?);
                    let row = r.u16()?;
                    for col in first..=last {
                        let kind = r.u8()?;
                        let mut value = vec![kind];
                        if kind == 2 {
                            value.extend(long(&self.short(r)?));
                        } else {
                            value.extend(r.take(8)?);
                        }
                        let link = &mut self.links[usize::from(link)];
                        let sheet = link.values.entry(sheet).or_default();
                        sheet.insert((row, col), value);
                    }
                }
                _ => {}
            }
            Some(())
        })();
        Some(())
    }

    /// What an entry of the list says: a sheet by its name, or by a
    /// character that stands for this one, this workbook or the add-ins.
    fn linked(&mut self, r: &mut Bytes) -> Option<Place> {
        let count = usize::from(r.u8()?);
        if r.0.first() == Some(&3) {
            // Not counted among them.
            r.u8()?;
            let name = self.text(r.take(count)?);
            return Some(Place::Own(Some(*self.tab_places.get(&name)?)));
        }
        let bytes = r.take(count)?;
        match bytes {
            [2 | 4, ..] => return Some(Place::Own(None)),
            b":" => return Some(Place::AddIns),
            [1, _, ..] => {}
            _ => return None,
        }
        let text = self.text(bytes);
        let (target, sheet) = match (text.rfind('['), text.rfind(']')) {
            (Some(open), Some(close)) if open < close => (
                format!("{}{}", &text[..open], &text[open + 1..close]),
                Some(&text[close + 1..]),
            ),
            _ => (text.clone(), None),
        };
        let link = match self.link_places.get(&target) {
            Some(link) => *link,
            None => {
                let link = u16::try_from(self.links.len()).ok()?;
                self.links.push(Link {
                    target: target.clone(),
                    ..Link::default()
                });
                self.link_places.insert(target, link);
                link
            }
        };
        let sheet = match sheet {
            Some(name) => Some(self.links[usize::from(link)].sheet(name)?),
            None => None,
        };
        Some(Place::Other(link, sheet))
    }

    /// The number BIFF8's formulas have for sheets of a link.
    fn pair(&mut self, link: u16, first: i16, last: i16) -> Option<u16> {
        let pair = (link, first, last);
        if let Some(place) = self.pair_places.get(&pair) {
            return Some(*place);
        }
        let place = u16::try_from(self.pairs.len()).ok()?;
        self.pairs.push(pair);
        self.pair_places.insert(pair, place);
        Some(place)
    }

    /// The same for the sheets a token names: with a number below 0 they
    /// are this workbook's, by their places.
    fn sheets(&mut self, places: &Places, r: &mut Bytes) -> Option<u16> {
        let index = r.i16()?;
        r.take(8)?;
        let (first, last) = (r.i16()?, r.i16()?);
        if index <= 0 {
            return self.pair(OWN, first, last);
        }
        match places.at(index as u16)? {
            Place::Own(Some(sheet)) => self.pair(OWN, sheet as i16, sheet as i16),
            Place::Other(link, Some(sheet)) => self.pair(link, sheet as i16, sheet as i16),
            _ => None,
        }
    }

    /// A formula's tokens and the arrays after them as BIFF8 has them.
    /// One that cannot be said becomes a token there is none of, which is
    /// then found to be no formula.
    fn formula(&mut self, places: &Places, tokens: &[u8], extra: &[u8]) -> (Vec<u8>, Vec<u8>) {
        if tokens.is_empty() {
            return (Vec::new(), Vec::new());
        }
        match self.tokens(places, tokens, extra) {
            Some((tokens, extra)) if tokens.len() <= usize::from(u16::MAX) => (tokens, extra),
            _ => (vec![0], Vec::new()),
        }
    }

    fn tokens(
        &mut self,
        places: &Places,
        tokens: &[u8],
        extra: &[u8],
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let first = self.version == 2;
        let mut r = Bytes(tokens);
        let r = &mut r;
        let mut extra = Bytes(extra);
        let mut out = Wide::default();
        let mut more = Vec::new();
        while !r.0.is_empty() {
            let token = r.u8()?;
            let kind = if token >= 0x40 {
                token & 0x1F | 0x20
            } else {
                token
            };
            match kind {
                // The cell that holds the formula, or its data table.
                0x01 | 0x02 => {
                    let row = r.u16()?;
                    let col = if first { r.u8()?.into() } else { r.u16()? };
                    out = out.u8(token).u16(row).u16(col);
                }
                0x03..=0x16 => out = out.u8(token),
                0x17 => {
                    let text = self.short(r)?;
                    out.0.push(token);
                    out.0.extend(short(&text));
                }
                0x19 => {
                    let what = r.u8()?;
                    let value = if first { r.u8()?.into() } else { r.u16()? };
                    match what {
                        // Where each choice starts, which nobody asks.
                        0x04 => {
                            let size = if first { 1 } else { 2 };
                            r.take(size * (usize::from(value) + 1))?;
                        }
                        0x10 | 0x40 | 0x41 => out = out.u8(token).u8(what).u16(value),
                        _ => {}
                    }
                }
                0x1C | 0x1D => out = out.u8(token).u8(r.u8()?),
                0x1E => out = out.u8(token).u16(r.u16()?),
                0x1F => out = out.u8(token).f64(r.f64()?),
                0x20 => {
                    r.take(if first { 6 } else { 7 })?;
                    self.array(&mut extra, &mut more)?;
                    out.0.push(token);
                    out.0.extend([0; 7]);
                }
                0x21 | 0x22 => {
                    out.0.push(token);
                    if kind == 0x22 {
                        out.0.push(r.u8()?);
                    }
                    let index = if self.version < 4 {
                        r.u8()?.into()
                    } else {
                        r.u16()?
                    };
                    out = out.u16(index);
                }
                0x23 => {
                    let index = r.u16()?;
                    r.take(match self.version {
                        2 => 5,
                        5 => 12,
                        _ => 8,
                    })?;
                    out = out.u8(token).u32(index.into());
                }
                0x24 | 0x2C => {
                    let (row, col) = (r.u16()?, r.u8()?);
                    out = cell(out.u8(token), row, col, kind == 0x2C);
                }
                0x25 | 0x2D => {
                    let area = [r.u16()?, r.u16()?];
                    out = cells(out.u8(token), area, [r.u8()?, r.u8()?], kind == 0x2D);
                }
                // What an area comes to, whose own tokens follow.
                0x26 => {
                    r.take(if first { 4 } else { 6 })?;
                    let count = usize::from(extra.u16()?);
                    extra.take(count * 6)?;
                }
                0x27 | 0x28 => {
                    r.take(if first { 4 } else { 6 })?;
                }
                0x29 | 0x2E | 0x2F => {
                    r.take(if first { 1 } else { 2 })?;
                }
                0x2A => {
                    r.take(3)?;
                    out.0.push(token);
                    out.0.extend([0; 4]);
                }
                0x2B => {
                    r.take(6)?;
                    out.0.push(token);
                    out.0.extend([0; 8]);
                }
                0x39 if self.version == 5 => {
                    let index = r.i16()?.unsigned_abs();
                    r.take(8)?;
                    let name = r.u16()?;
                    r.take(12)?;
                    let (place, names) = places.0.get(usize::from(index).checked_sub(1)?)?;
                    let of = |names: &[u32]| {
                        let at = usize::from(name).checked_sub(1)?;
                        names.get(at).copied()
                    };
                    let (link, name) = match *place {
                        Place::Own(_) => (OWN, name.into()),
                        Place::AddIns => (ADD_INS, of(names)?),
                        Place::Other(link, _) => (link, of(names)?),
                        Place::Unknown => return None,
                    };
                    out = out.u8(token).u16(self.pair(link, -2, -2)?).u32(name);
                }
                0x3A if self.version == 5 => {
                    let sheets = self.sheets(places, r)?;
                    let (row, col) = (r.u16()?, r.u8()?);
                    out = cell(out.u8(token).u16(sheets), row, col, false);
                }
                0x3B if self.version == 5 => {
                    let sheets = self.sheets(places, r)?;
                    let area = [r.u16()?, r.u16()?];
                    out = cells(out.u8(token).u16(sheets), area, [r.u8()?, r.u8()?], false);
                }
                0x3C | 0x3D if self.version == 5 => {
                    let sheets = self.sheets(places, r)?;
                    let (size, newer) = if kind == 0x3C { (3, 4) } else { (6, 8) };
                    r.take(size)?;
                    out = out.u8(token).u16(sheets);
                    out.0.extend(std::iter::repeat_n(0, newer));
                }
                _ => return None,
            }
        }
        Some((out.0, more))
    }

    /// An array constant.
    fn array(&self, r: &mut Bytes, out: &mut Vec<u8>) -> Option<()> {
        // How many there are, not the last one's place; 256 is 0.
        let (cols, rows) = (r.u8()?, r.u16()?);
        let last = [cols.wrapping_sub(1).into(), rows.wrapping_sub(1)];
        out.push(last[0] as u8);
        out.extend(last[1].to_le_bytes());
        for _ in 0..last.map(|n| usize::from(n) + 1).iter().product() {
            let kind = r.u8()?;
            out.push(kind);
            if kind == 2 {
                out.extend(long(&self.short(r)?));
            } else {
                out.extend(r.take(8)?);
            }
        }
        Some(())
    }

    // Formats.

    /// A font of BIFF2 to BIFF4 as BIFF8 has it.
    fn old_font(&self, r: &mut Bytes) -> Option<Vec<u8>> {
        let (size, flags) = (r.u16()?, r.u16()?);
        let color = if self.version == 2 { 0x7FFF } else { r.u16()? };
        let name = self.short(r)?;
        let mut out = Wide::default()
            .u16(size)
            .u16(flags)
            .u16(color)
            .u16(if flags & 1 != 0 { 700 } else { 400 })
            .u16(0)
            .u8(u8::from(flags & 4 != 0))
            .u8(0)
            .u8(0)
            .u8(0)
            .0;
        out.extend(short(&name));
        Some(out)
    }

    /// A format of BIFF3 or BIFF4.
    fn old_format(&self, r: &mut Bytes) -> Option<Vec<u8>> {
        let (font, number) = (r.u8()?, r.u8()?);
        let (bits, look, used);
        if self.version == 3 {
            let kind = r.u8()?;
            used = r.u8()? >> 2;
            let align = r.u16()?;
            bits = u16::from(kind & 7) | align & 0xFFF0;
            // At the foot of the cell, as there was no other place.
            look = align & 15 | 2 << 4;
        } else {
            let kind = r.u16()?;
            let align = r.u8()?;
            used = r.u8()? >> 2;
            bits = kind & 0xFFF7;
            look = u16::from(align & 0x3F) | u16::from(align >> 6) << 8;
        }
        let area = u32::from(r.u16()?);
        let lines = r.u32()?;
        // The numbers after the palette's stand for the window's colours.
        let color = |i: u32| match i & 31 {
            i @ 24.. => i + 40,
            i => i,
        };
        let side = |at: u32| (lines >> at & 7, color(lines >> (at + 3)));
        let fill = [area & 63, color(area >> 6), color(area >> 11)];
        let sides = [side(8), side(24), side(0), side(16)];
        let number = format_place(number.into());
        Some(put_format(
            [font.into(), number, bits, look],
            used,
            fill,
            sides,
        ))
    }

    /// The format of a cell of BIFF2, which says it in three bytes; one is
    /// made for each that differs.
    fn look(&mut self, r: &mut Bytes, globals: &mut Out) -> Option<u16> {
        let &[first, second, third] = r.take(3)? else {
            return None;
        };
        let key = [first & 0xC0, second, third];
        if let Some(place) = self.looks.get(&key) {
            return Some(*place);
        }
        // As many as the reader takes.
        if self.formats >= 4000 {
            return Some(1);
        }
        globals.put(
            0x00E0,
            &format_record(
                (second >> 6).into(),
                format_place((second & 63).into()),
                u16::from(first >> 6),
                u16::from(third & 7) | 0x20,
                0x3F,
                u32::from(third >> 7),
                [
                    u32::from(third >> 3 & 3),
                    u32::from(third >> 5 & 1),
                    u32::from(third >> 6 & 1),
                ],
            ),
        );
        let place = self.formats;
        self.formats += 1;
        self.looks.insert(key, place);
        Some(place)
    }

    // Sheets.

    fn sheet(&mut self, stream: &[u8]) -> Vec<u8> {
        let mut places = Places::default();
        for record in substream(stream) {
            let _ = self.place(&mut places, &record);
        }
        self.records(substream(stream), &places, &mut Out::default())
    }

    fn records<'a>(
        &mut self,
        records: impl Iterator<Item = Record<'a>>,
        places: &Places,
        globals: &mut Out,
    ) -> Vec<u8> {
        let mut out = Out::default();
        out.put(BEGIN, &[0, 6, 16, 0]);
        // The page's margins are not its headers' too, as nobody could ask
        // for that.
        out.put(0x089C, &[&[0; 28][..], &[4], &[0; 9]].concat());
        self.characters = 8;
        let mut notes = Vec::new();
        for record in records {
            let _ = self.record(&record, places, globals, &mut notes, &mut out);
        }
        // The texts of notes are of the boxes they are in.
        for (id, (row, col, text)) in (1..=u16::MAX).rev().zip(notes) {
            let units = units(&self.text(&text));
            let count = units.len().min(usize::from(u16::MAX));
            out.put(0x005D, &Wide::default().u32(0).u16(0x19).u16(id).0);
            let head = Wide::default()
                .f64(0.)
                .u16(0)
                .u16(count as u16)
                .u16(16)
                .u16(0);
            out.put(0x01B6, &head.0);
            out.put_text(CONTINUE, &[1], &units[..count]);
            // One font from its start, and where it ends.
            let runs = Wide::default().u16(0).u16(self.note_font()).u32(0);
            out.put(CONTINUE, &runs.u16(count as u16).u16(0).u32(0).0);
            let note = Wide::default().u16(row).u16(col).u16(0).u16(id).0;
            out.put(0x001C, &[note, long("")].concat());
        }
        out.put(END, &[]);
        out.0
    }

    /// Where a cell is and its format, as BIFF8 has them.
    fn head(&mut self, r: &mut Bytes, globals: &mut Out) -> Option<Wide> {
        let (row, col) = (r.u16()?, r.u16()?);
        let format = if self.version == 2 {
            self.look(r, globals)?
        } else {
            r.u16()?
        };
        Some(Wide::default().u16(row).u16(col).u16(format))
    }

    /// Puts a cell's text among the shared strings.
    fn string(&mut self, out: &mut Out, head: Wide, bytes: &[u8], runs: &[(u8, u8)]) {
        // The places of fonts count bytes, which may be half a character.
        let mut units = Vec::new();
        let mut places = Vec::new();
        let mut from = 0;
        for &(at, font) in runs {
            let at = usize::from(at).min(bytes.len());
            if at < from {
                continue;
            }
            units.extend(self.text(&bytes[from..at]).encode_utf16());
            places.extend((units.len() as u16).to_le_bytes());
            places.extend(u16::from(font).to_le_bytes());
            from = at;
        }
        units.extend(self.text(&bytes[from..]).encode_utf16());
        units.truncate(usize::from(u16::MAX));
        let mut text = Wide::default().u16(units.len() as u16);
        text = if places.is_empty() {
            text.u8(1)
        } else {
            text.u8(1 | 8).u16((places.len() / 4) as u16)
        };
        self.strings.put_text(CONTINUE, &text.0, &units);
        if !places.is_empty() {
            self.strings.put(CONTINUE, &places);
        }
        out.put(0x00FD, &head.u32(self.count).0);
        self.count += 1;
    }

    fn record<'a>(
        &mut self,
        record: &Record<'a>,
        places: &Places,
        globals: &mut Out,
        notes: &mut Vec<(u16, u16, Vec<u8>)>,
        out: &mut Out,
    ) -> Option<()> {
        let mut r: Bytes<'a> = Bytes(record.data);
        let r = &mut r;
        let kind = record.kind;
        let first = self.version == 2;
        match kind {
            // Alike in both.
            0x000C
            | 0x000D
            | 0x000F..=0x0013
            | 0x001D
            | 0x0026..=0x002B
            | 0x0041
            | 0x005D
            | 0x005F
            | 0x0063
            | 0x0080
            | 0x0081
            | 0x0083
            | 0x0084
            | 0x0090
            | 0x0099
            | 0x009B
            | 0x009D
            | 0x00A0
            | 0x00B0
            | 0x00BD
            | 0x00BE
            | 0x00DD
            | 0x0201
            | 0x0203
            | 0x0205
            | 0x0208
            | 0x0225
            | 0x0236
            | 0x027E => out.put(kind, record.data),
            0x00A1 if record.data.len() >= 34 => out.put(kind, record.data),
            // BIFF4's has no resolution, margins and copies.
            0x00A1 => {
                let head = r.take(12)?.to_vec();
                let rest = Wide::default().u32(0).f64(0.5).f64(0.5).u16(1).0;
                out.put(kind, &[head, rest].concat());
            }
            0x0014 | 0x0015 => {
                let text = self.short(r).unwrap_or_default();
                out.put(kind, &long(&text));
            }
            // Breaks, which go across the sheet.
            0x001A | 0x001B => {
                let last = if kind == 0x001A { u16::MAX } else { 255 };
                let places: Vec<u16> = (0..r.u16()?).map_while(|_| r.u16()).collect();
                for places in places.chunks(10_000) {
                    let mut data = Wide::default().u16(places.len() as u16);
                    for place in places {
                        data = data.u16(*place).u16(0).u16(last);
                    }
                    out.put(kind, &data.0);
                }
            }
            0x001C => {
                let (row, col, size) = (r.u16()?, r.u16()?, r.u16()?);
                let text = &r.0[..usize::from(size).min(r.0.len())];
                if row == u16::MAX {
                    // More of the one before.
                    notes.last_mut()?.2.extend(text);
                } else {
                    notes.push((row, col, text.to_vec()));
                }
            }
            0x009E => {
                let mut data = r.take(24)?.to_vec();
                for at in [4, 14] {
                    if data[at] == 6 {
                        let text = self.text(r.take(data[at + 6].into())?);
                        let text = short(&text);
                        data[at + 6] = text[0];
                        data.extend(&text[1..]);
                    }
                }
                out.put(kind, &data);
            }
            0x023E => {
                let head = r.take(6)?.to_vec();
                self.window(out, head, r)?;
            }
            0x003E => {
                let mut flags = 0;
                for bit in 0..5 {
                    flags |= u16::from(r.u8()? != 0) << bit;
                }
                let places = r.take(4)?;
                flags |= u16::from(r.u8()? != 0) << 5 | 0x680;
                self.window(out, [&flags.to_le_bytes()[..], places].concat(), r)?;
            }

            // Cells.
            0x0204 | 0x00D6 | 0x0004 => {
                let head = self.head(r, globals)?;
                let size = if kind == 0x0004 {
                    r.u8()?.into()
                } else {
                    r.u16()?
                };
                let text = r.take(size.into())?;
                let mut runs = Vec::new();
                if kind == 0x00D6 {
                    let count = r.u8()?;
                    runs.extend((0..count).map_while(|_| Some((r.u8()?, r.u8()?))));
                }
                self.string(out, head, text, &runs);
            }
            0x0001 if first => {
                let head = self.head(r, globals)?;
                out.put(0x0201, &head.0);
            }
            0x0002 if first => {
                let head = self.head(r, globals)?;
                out.put(0x0203, &head.f64(r.u16()?.into()).0);
            }
            0x0003 if first => {
                let head = self.head(r, globals)?;
                out.put(0x0203, &head.f64(r.f64()?).0);
            }
            0x0005 if first => {
                let head = self.head(r, globals)?;
                out.put(0x0205, &head.u8(r.u8()?).u8(r.u8()?).0);
            }
            0x0006 | 0x0206 | 0x0406 => {
                let mut head = self.head(r, globals)?.0;
                head.extend(r.take(8)?);
                let size = match self.version {
                    2 => {
                        r.u8()?;
                        r.u8()?.into()
                    }
                    5 => {
                        r.take(6)?;
                        r.u16()?
                    }
                    _ => {
                        r.u16()?;
                        r.u16()?
                    }
                };
                head.extend([0; 6]);
                let tokens = r.take(size.into())?;
                self.put_formula(out, 0x0006, head, places, tokens, r.0);
            }
            0x0207 | 0x0007 => {
                let size = if kind == 0x0007 {
                    r.u8()?.into()
                } else {
                    r.u16()?
                };
                let units = units(&self.text(r.take(size.into())?));
                let head = Wide::default().u16(units.len() as u16).u8(1);
                out.put_text(0x0207, &head.0, &units);
            }
            0x0221 | 0x0021 => {
                let mut head = r.take(6)?.to_vec();
                let size = match self.version {
                    2 => {
                        r.u8()?;
                        r.u8()?.into()
                    }
                    5 => {
                        r.take(6)?;
                        r.u16()?
                    }
                    _ => {
                        r.u16()?;
                        r.u16()?
                    }
                };
                head.extend([0; 6]);
                let tokens = r.take(size.into())?;
                self.put_formula(out, 0x0221, head, places, tokens, r.0);
            }
            0x04BC if self.version == 5 => {
                let head = r.take(8)?.to_vec();
                let size = r.u16()?;
                let tokens = r.take(size.into())?;
                self.put_formula(out, kind, head, places, tokens, r.0);
            }
            // Data tables of one input and of two.
            0x0036 | 0x0037 if first => {
                let range = r.take(6)?.to_vec();
                r.u8()?;
                let row = r.u8()? != 0;
                let two = kind == 0x0037;
                let flags = if two { 8 } else { u16::from(row) << 2 };
                let mut data = range;
                data.extend(flags.to_le_bytes());
                data.extend(r.take(if two { 8 } else { 4 })?);
                data.resize(16, 0);
                out.put(0x0236, &data);
            }

            // Rows and columns.
            0x0055 => {
                self.characters = r.u16()?;
                out.put(kind, record.data);
            }
            0x007D => {
                let (first, last, width) = (r.u16()?, r.u16()?, r.u16()?);
                let (format, mut flags) = (r.u16()?, r.u16()?);
                // Nothing says a width was given rather than the usual one:
                // one was where there is no other reason for the record, or
                // it is not near the usual, which has some space more than
                // its number of characters.
                let usual = u32::from(self.characters) * 256;
                let looks = format != CELL || flags & 0x1700 != 0;
                if !looks || !(usual..usual + 512).contains(&width.into()) {
                    flags |= 2;
                }
                let data = Wide::default().u16(first).u16(last).u16(width);
                out.put(kind, &data.u16(format).u16(flags).u16(0).0);
            }
            0x0008 if first => {
                let row = r.u16()?;
                r.take(4)?;
                let height = r.u16()?;
                r.u16()?;
                let own = r.u8()? != 0;
                r.u16()?;
                let format = if own { self.look(r, globals) } else { None };
                let flags =
                    0x100 | u16::from(format.is_some()) << 7 | u16::from(height & 0x8000 == 0) << 6;
                let data = Wide::default()
                    .u16(row)
                    .u32(0)
                    .u16(height)
                    .u32(0)
                    .u16(flags)
                    .u16(format.unwrap_or(0));
                out.put(0x0208, &data.0);
            }
            0x0024 if first => {
                let (from, to, width) = (r.u8()?, r.u8()?, r.u16()?);
                let data = Wide::default()
                    .u16(from.into())
                    .u16(to.into())
                    .u16(width)
                    .u16(1)
                    .u32(0);
                out.put(0x007D, &data.0);
            }
            0x0025 if first => {
                let height = r.u16()? & 0x7FFF;
                out.put(0x0225, &Wide::default().u16(0).u16(height).0);
            }
            _ => {}
        }
        Some(())
    }

    /// The number of the font put after the file's own, which formats and
    /// texts count without a number 4.
    fn note_font(&self) -> u16 {
        self.fonts.saturating_add(u16::from(self.fonts >= 4))
    }

    fn put_formula(
        &mut self,
        out: &mut Out,
        kind: u16,
        mut head: Vec<u8>,
        places: &Places,
        tokens: &[u8],
        extra: &[u8],
    ) {
        let (mut tokens, mut extra) = self.formula(places, tokens, extra);
        // A cell stays with its value when its formula grew too long.
        if tokens.len() + extra.len() > 60_000 {
            (tokens, extra) = (vec![0], Vec::new());
        }
        head.extend((tokens.len() as u16).to_le_bytes());
        head.extend(tokens);
        head.extend(extra);
        out.put(kind, &head);
    }

    /// The sheet's window. The colour of its lines is a mixed one, and one
    /// of the palette's in BIFF8.
    fn window(&self, out: &mut Out, mut head: Vec<u8>, r: &mut Bytes) -> Option<()> {
        let &[red, green, blue, _] = r.take(4)? else {
            return None;
        };
        // Set when they have the usual colour.
        let usual = head[0] & 0x20 != 0;
        let color = [red, green, blue];
        let place = self.palette.iter().position(|c| *c == color);
        let place = match place.filter(|_| !usual) {
            Some(place) => place as u16 + 8,
            None => 64,
        };
        head.extend(Wide::default().u16(place).u16(0).u32(0).0);
        out.put(0x023E, &head);
        Some(())
    }
}

/// The records of a file of one sheet.
fn one_sheet(stream: &[u8]) -> impl Iterator<Item = Record<'_>> {
    super::xls::Records(stream)
        .skip(1)
        .take_while(|record| record.kind != END)
}

impl Places {
    fn at(&self, place: u16) -> Option<Place> {
        let at = usize::from(place).checked_sub(1)?;
        self.0.get(at).map(|(place, _)| *place)
    }
}

/// The number a format of BIFF2 to BIFF4 has here: there they went by
/// their places in the file.
fn format_place(place: u16) -> u16 {
    if place == 0 {
        0
    } else {
        FIRST_FORMAT.saturating_add(place)
    }
}

/// The bits of a reference that say its row and its column move.
fn moves(row: u16) -> u16 {
    row & 0xC000
}

/// A row as BIFF8 has it: the two bits above it are its column's there.
/// One counted from the formula's cell may be before it.
fn row_of(row: u16, offset: bool) -> u16 {
    if offset && row & 0x8000 != 0 && row & 0x2000 != 0 {
        row | 0xC000
    } else {
        row & 0x3FFF
    }
}

fn cell(out: Wide, row: u16, col: u8, offset: bool) -> Wide {
    out.u16(row_of(row, offset))
        .u16(u16::from(col) | moves(row))
}

fn cells(out: Wide, rows: [u16; 2], cols: [u8; 2], offset: bool) -> Wide {
    let mut places = rows.map(|row| row_of(row, offset));
    // The last row of the sheet is the last of the newer one.
    if places == [0, 0x3FFF] && !(offset && rows[1] & 0x8000 != 0) {
        places[1] = u16::MAX;
    }
    out.u16(places[0])
        .u16(places[1])
        .u16(u16::from(cols[0]) | moves(rows[0]))
        .u16(u16::from(cols[1]) | moves(rows[1]))
}

/// What a name of another workbook stands for there, after its text: the
/// cells BIFF8 says, by the place of their sheet in the link; `None` for
/// anything else.
fn name_meaning(places: &Places, r: &mut Bytes) -> Option<Vec<u8>> {
    r.u16()?;
    let kind = r.u8()?;
    let ends = match kind {
        0x3A => 1,
        0x3B => 2,
        _ => return None,
    };
    let index = u16::try_from(r.i16()?).ok()?;
    r.take(12)?;
    let Place::Other(_, Some(sheet)) = places.at(index)? else {
        return None;
    };
    let mut out = Wide::default().u16(sheet).u16(sheet);
    for _ in 0..ends {
        out = out.u16(r.u16()? & 0x3FFF);
    }
    for _ in 0..ends {
        out = out.u16(r.u8()?.into());
    }
    Some([&[kind][..], &out.0].concat())
}

/// BIFF8's record of another workbook, its names and its values.
fn put_link(out: &mut Out, place: usize, link: &Link) {
    let count = link.sheets.len() as u16;
    let head = match place as u16 {
        OWN => vec![0, 0, 1, 4],
        ADD_INS => vec![1, 0, 1, 0x3A],
        _ => {
            let mut head = count.to_le_bytes().to_vec();
            head.extend(long(&link.target));
            for sheet in &link.sheets {
                head.extend(long(sheet));
            }
            head
        }
    };
    out.put(0x01AE, &head);
    for (name, meaning) in &link.names {
        let size = (meaning.len() as u16).to_le_bytes();
        out.put(
            0x0023,
            &[&[0; 6][..], &short(name), &size, meaning].concat(),
        );
    }
    for (sheet, cells) in &link.values {
        out.put(0x0059, &Wide::default().u16(0).u16(*sheet).0);
        let mut cells = cells.iter().peekable();
        while let Some((&(row, first), value)) = cells.next() {
            let mut last = first;
            let mut data = value.clone();
            while let Some((&(_, col), value)) =
                cells.next_if(|((r, c), _)| *r == row && last.checked_add(1) == Some(*c))
            {
                last = col;
                data.extend(value);
            }
            let head = [last, first, row.to_le_bytes()[0], row.to_le_bytes()[1]];
            out.put(0x005A, &[&head[..], &data].concat());
        }
    }
}

/// BIFF5's format record as BIFF8's.
fn newer_format(r: &mut Bytes) -> Option<Vec<u8>> {
    let (font, number, bits, look) = (r.u16()?, r.u16()?, r.u16()?, r.u16()?);
    let (area, lines) = (r.u32()?, r.u32()?);
    let fill = [area >> 16 & 63, area & 127, area >> 7 & 127];
    let sides = [
        (lines >> 3 & 7, lines >> 16 & 127),
        (lines >> 6 & 7, lines >> 23 & 127),
        (lines & 7, lines >> 9 & 127),
        (area >> 22 & 7, area >> 25 & 127),
    ];
    // The bits of the look above its direction say which are its own.
    let used = (look >> 10) as u8;
    Some(put_format(
        [font, number, bits, look & 0x3FF],
        used,
        fill,
        sides,
    ))
}

/// BIFF8's format record, from the font, the number format, the bits and
/// the alignment as BIFF5 has it, which parts are the format's own, the
/// pattern with its two colours, and the lines left, right, above and
/// below with theirs.
fn put_format(
    [font, number, bits, look]: [u16; 4],
    used: u8,
    [pattern, front, back]: [u32; 3],
    [left, right, top, bottom]: [(u32, u32); 4],
) -> Vec<u8> {
    let rotation = match look >> 8 & 3 {
        1 => 255,
        2 => 90,
        3 => 180,
        _ => 0,
    };
    Wide::default()
        .u16(font)
        .u16(number)
        .u16(bits)
        .u8(look as u8)
        .u8(rotation)
        .u8(0)
        .u8(used << 2)
        .u32(left.0 | right.0 << 4 | top.0 << 8 | bottom.0 << 12 | left.1 << 16 | right.1 << 23)
        .u32(top.1 | bottom.1 << 7 | pattern << 26)
        .u16((front | back << 7) as u16)
        .0
}

/// The same for a cell of BIFF2: thin lines in black, and a shade.
fn format_record(
    font: u16,
    number: u16,
    bits: u16,
    look: u16,
    used: u8,
    shaded: u32,
    [sides, top, bottom]: [u32; 3],
) -> Vec<u8> {
    let line = |on: u32| (on & 1, if on & 1 != 0 { 64 } else { 0 });
    put_format(
        [font, number, bits, look],
        used,
        // The shade is of dots.
        [if shaded != 0 { 17 } else { 0 }, 64, 65],
        [line(sides), line(sides >> 1), line(top), line(bottom)],
    )
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, HAlign};

    use super::*;

    fn at(cell: &str) -> CellRef {
        cell.parse().unwrap()
    }

    fn short(text: &[u8]) -> Vec<u8> {
        [&[text.len() as u8], text].concat()
    }

    /// A sheet as Excel 2, 3 or 4 wrote it, by the published layout: no
    /// Excel that writes one, or opens it as it is set up, was at hand.
    fn sheet(version: u8) -> Vec<u8> {
        let mut out = Out::default();
        let new = Wide::default;
        match version {
            2 => out.put(0x0009, &[2, 0, 0x10, 0]),
            3 => out.put(0x0209, &[0, 0, 0x10, 0, 0, 0]),
            _ => out.put(0x0409, &[0, 0, 0x10, 0, 0, 0]),
        }
        out.put(0x0042, &1252_u16.to_le_bytes());
        // Arial, and bold in red.
        for (flags, color) in [(0, 0x7FFF), (1, 10)] {
            let head = new().u16(200).u16(flags);
            if version == 2 {
                out.put(0x0031, &[head.0, short(b"Arial")].concat());
                out.put(0x0045, &new().u16(color).0);
            } else {
                out.put(0x0231, &[head.u16(color).0, short(b"Arial")].concat());
            }
        }
        for code in [&b"General"[..], b"0.000"] {
            if version == 4 {
                out.put(0x041E, &[&[0, 0], &short(code)[..]].concat());
            } else {
                out.put(0x001E, &short(code));
            }
        }
        // The second format: the bold font, `0.000`, to the right, with a
        // thin line above.
        for (font, number, align, line) in [(0, 0, 0, 0), (1, 1, 3, 1)] {
            let head = new().u8(font).u8(number);
            match version {
                3 => out.put(0x0243, &head.u8(1).u8(0xFC).u16(align).u16(0).u32(line).0),
                4 => out.put(
                    0x0443,
                    &head.u16(1).u8(align as u8).u8(0xFC).u16(0).u32(line).0,
                ),
                _ => {}
            }
        }
        let rate = new().f64(0.25).0;
        let rate = [&[0x1F], &rate[..]].concat();
        let size = rate.len() as u8;
        if version == 2 {
            out.put(0x0018, &[&[0, 0, 0, 4, size], &b"Rate"[..], &rate].concat());
        } else {
            let head = [0, 0, 0, 4, size, 0];
            out.put(0x0218, &[&head, &b"Rate"[..], &rate].concat());
        }
        let cell = |row: u16, col: u16, format: u16| {
            let head = new().u16(row).u16(col);
            match (version, format) {
                (2, 0) => head.u8(0x40).u8(0).u8(0),
                (2, _) => head.u8(0x40).u8(1 | 1 << 6).u8(3 | 0x20),
                _ => head.u16(format),
            }
        };
        let kind = |kind: u16| if version == 2 { kind } else { kind | 0x200 };
        out.put(kind(3), &cell(0, 0, 0).f64(1.5).0);
        out.put(kind(3), &cell(1, 0, 1).f64(2.5).0);
        let label = if version == 2 {
            short(b"caf\xE9 \x80")
        } else {
            [&[6, 0], &b"caf\xE9 \x80"[..]].concat()
        };
        out.put(kind(4), &[cell(2, 0, 0).0, label].concat());
        // =SUM(A1:A2)*Rate, whose result is as the file says.
        let wide = version == 4;
        let mut tokens = vec![0x25, 0, 0xC0, 1, 0xC0, 0, 0, 0x42, 1, 4];
        tokens.extend(wide.then_some(0));
        tokens.extend([0x43, 1, 0]);
        tokens.extend(vec![0; if version == 2 { 5 } else { 8 }]);
        tokens.push(5);
        let head = cell(3, 0, 0).f64(1.);
        let size = tokens.len() as u8;
        let head = if version == 2 {
            head.u8(0).u8(size)
        } else {
            head.u16(0).u16(size.into())
        };
        let formula = [6, 0x206, 0x406][usize::from(version) - 2];
        out.put(formula, &[head.0, tokens].concat());
        out.put(0x001C, &[&[1, 0, 0, 0, 5, 0], &b"hello"[..]].concat());
        out.put(END, &[]);
        out.0
    }

    fn load(bytes: &[u8]) -> Result<Book, Error> {
        let package = super::super::convert(bytes)?.expect("an .xls workbook");
        assert_eq!(package.lost, [""; 0]);
        Ok(crate::read_package(package.bytes, None)?.book)
    }

    #[test]
    fn sheets_older_than_excel_5_are_read_by_their_layout() {
        for version in 2..=4 {
            let book = load(&sheet(version)).unwrap();
            let s = book.first_sheet();
            let input = |cell: &str| book.input(s, at(cell)).unwrap_or_default();
            assert_eq!(input("A1"), "1.5", "{version}");
            assert_eq!(input("A3"), "café €", "{version}");
            assert_eq!(input("A4"), "=SUM(A1:A2)*Rate", "{version}");
            let style = book.style_at(s, at("A2"));
            assert!(style.bold, "{version}");
            assert_eq!(style.h_align, HAlign::Right, "{version}");
            assert!(style.borders.top.is_some(), "{version}");
            assert!(!book.style_at(s, at("A1")).bold, "{version}");
            let format = book.format_at(s, at("A2")).unwrap();
            assert_eq!(format.code(), "0.000", "{version}");
            let notes = book.notes(s).unwrap();
            assert_eq!(notes[&at("A2")].text, "hello", "{version}");
        }
    }

    #[test]
    fn what_cannot_be_read_of_an_older_file_is_said() {
        // A workbook of Excel 4.0, which holds sheets another way.
        let mut book = sheet(4);
        book[6..8].copy_from_slice(&[0, 1]);
        assert!(matches!(load(&book), Err(Error::Corrupt(_))));
        // One with a password.
        let mut locked = sheet(3);
        let mut pass = Out::default();
        pass.put(0x002F, &[1, 2, 3, 4]);
        locked.splice(10..10, pass.0);
        assert!(matches!(
            load(&locked),
            Err(Error::UnsupportedEncryption(_))
        ));
    }

    /// The bytes written are not many times those read: each of these asks
    /// for what the format can say in the fewest.
    #[test]
    fn what_is_written_grows_as_what_is_read_does() {
        let sheet = |records: &dyn Fn(&mut Out)| {
            let mut out = Out::default();
            out.put(BEGIN, &[0, 5, 5, 0]);
            records(&mut out);
            out.put(END, &[]);
            let size = out.0.len();
            let new = rewrite(&out.0, 5).unwrap();
            assert!(new.stream.len() < size * 12 + 1000);
        };
        sheet(&|out| (0..50_000).for_each(|_| out.put(0x0085, &[0; 7])));
        sheet(&|out| (0..50_000).for_each(|_| out.put(0x0018, &[])));
        sheet(&|out| (0..50_000).for_each(|_| out.put(0x0031, &[0; 15])));
        sheet(&|out| {
            for i in 0..50_000_u32 {
                let name = format!("\u{1}[{i}]{i}");
                out.put(0x0017, &short(name.as_bytes()));
            }
        });
    }
}
