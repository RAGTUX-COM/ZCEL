//! The zip package an xlsx file is, opened once for everything loading
//! reads from it. The file is read into memory a single time, each part is
//! inflated at most once, and the archive is refused when it is larger
//! than any workbook zcel can hold, which is what a zip bomb looks like.
//!
//! The limits are checked against the sizes the archive declares when it
//! is opened, and again against the bytes each entry actually inflates
//! to, since a crafted archive can declare anything. An entry that inflates
//! to more than it declares is a damaged part, of which nothing past that
//! is read.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::io::{BufRead, BufReader, Cursor, Read};
use std::path::Path;
use std::rc::Rc;

use zip::ZipArchive;

use crate::Error;
use crate::layout::elements;
use crate::package::damage::{self, Reading};
use crate::package::mend::{Mended, mend};
use crate::package::resolve;

/// Most entries a package may have. A workbook has a part per sheet,
/// drawing, chart, table and comment list and a few more for the book;
/// even very large ones stay in the thousands.
pub const MAX_ENTRIES: usize = 100_000;

/// Most bytes the entries of a package may inflate to, all together. A
/// sheet that fills this much XML holds far more cells than the book can
/// keep in memory.
pub const MAX_UNCOMPRESSED: u64 = 4 << 30;

/// Highest ratio of an entry's inflated size to its compressed size, for
/// entries larger than [`RATIO_FLOOR`]. Real worksheet XML compresses
/// between 3 and 30 times; deflate tops out near 1,032, which is where
/// zip bombs sit.
pub const MAX_RATIO: u64 = 400;

/// Entries that inflate to no more than this are not held to
/// [`MAX_RATIO`]: a small part of repeated markup can compress very well,
/// and cannot exhaust memory however well it compresses.
pub const RATIO_FLOOR: u64 = 32 << 20;

/// Most bytes read again from parts that several others name where a file
/// of Excel's has one for each: a worksheet several of the workbook's
/// sheets name, the drawing of several sheets, the state of several
/// controls. Excel opens such a file and gives each sheet the cells, but a
/// small one could ask for any number of them.
pub const MAX_REPEATED: u64 = 32 << 20;

/// Which limit a package went past (see [`Error::PackageTooLarge`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageLimit {
    /// It has this many entries, more than [`MAX_ENTRIES`].
    Entries(usize),
    /// Its entries inflate to more than [`MAX_UNCOMPRESSED`] bytes.
    Uncompressed,
    /// This entry inflates to more than [`MAX_RATIO`] times its size.
    Ratio(String),
    /// This part and others before it are read again for more of those that
    /// name them than `MAX_REPEATED` bytes make.
    Repeated(String),
}

impl fmt::Display for PackageLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entries(n) => write!(
                f,
                "the file holds {n} parts, more than the {MAX_ENTRIES} zcel opens"
            ),
            Self::Uncompressed => write!(
                f,
                "the file unpacks to more than {} GB, more than zcel opens",
                MAX_UNCOMPRESSED >> 30
            ),
            Self::Ratio(name) => write!(
                f,
                "{name} unpacks to more than {MAX_RATIO} times its packed size, \
                 which is how a zip bomb looks"
            ),
            Self::Repeated(name) => write!(
                f,
                "{name} is the content of so many sheets or objects that they \
                 hold more than zcel opens"
            ),
        }
    }
}

/// An opened package.
pub(crate) struct Archive {
    zip: RefCell<ZipArchive<Cursor<Vec<u8>>>>,
    /// Entry indexes by name lowercased with `/` separators, for parts a
    /// relationship names in another case.
    folded: HashMap<String, usize>,
    /// Parts read as text so far, by their place in the archive, since a
    /// file can name one in many cases; `None` for one that is not UTF-8.
    texts: RefCell<HashMap<usize, Option<Rc<str>>>>,
    /// Parts whose text was not UTF-8 throughout and was read with the
    /// bad sequences replaced.
    repaired: RefCell<BTreeSet<String>>,
    /// Parts the package has that could not be read at all: the entry
    /// does not inflate, or a reader found it is not XML.
    unreadable: RefCell<BTreeSet<String>>,
    /// Parts that are damaged, of which what is before the damage was read.
    damaged: RefCell<BTreeSet<String>>,
    /// Parts a reader that says itself which are damaged read as they
    /// streamed by.
    streamed: RefCell<HashSet<usize>>,
    /// Worksheets whose cells were read already, as they are without the
    /// rows of their `<sheetData>`, which is all the other readers need.
    skeletons: RefCell<HashMap<usize, Rc<str>>>,
    /// The parts [`Self::read_shared`] gave out.
    shared: RefCell<HashSet<usize>>,
    /// Bytes inflated so far.
    inflated: Cell<u64>,
    /// Those of parts that had been read already.
    repeated: Cell<u64>,
    /// The first limit an entry went past while inflating.
    exceeded: RefCell<Option<PackageLimit>>,
    sheets: OnceCell<Option<Vec<(String, String)>>>,
    /// Parts made anew by [`Self::mend`], by name as `folded` has it.
    made: OnceCell<HashMap<String, Rc<str>>>,
}

/// `bytes` as text, and whether all of it was UTF-8. The byte order mark
/// some programs start a part with is no part of it: the places in the text
/// that the XML reader gives do not count it. Where it is not UTF-8,
/// each bad sequence becomes U+FFFD, as `String::from_utf8_lossy` has
/// it, but for surrogates written as three bytes each: a pair of them
/// is the character they stand for, and a lone one is a single U+FFFD.
pub(crate) fn lenient(mut bytes: Vec<u8>) -> (String, bool) {
    match bytes[..] {
        [0xEF, 0xBB, 0xBF, ..] => drop(bytes.drain(..3)),
        [0xFF, 0xFE, ..] => return from_utf16(&bytes[2..], u16::from_le_bytes),
        [0xFE, 0xFF, ..] => return from_utf16(&bytes[2..], u16::from_be_bytes),
        _ => {}
    }
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => return (text, true),
        Err(e) => e.into_bytes(),
    };
    // The surrogate three bytes at the start of `b` encode, if any.
    let surrogate = |b: &[u8]| -> Option<u32> {
        match b {
            [0xED, second @ 0xA0..=0xBF, third @ 0x80..=0xBF, ..] => {
                Some(0xD000 | (u32::from(*second & 0x3F) << 6) | u32::from(*third & 0x3F))
            }
            _ => None,
        }
    };
    let mut out = String::with_capacity(bytes.len());
    let mut rest = &bytes[..];
    loop {
        let error = match std::str::from_utf8(rest) {
            Ok(text) => {
                out.push_str(text);
                break;
            }
            Err(error) => error,
        };
        let (good, bad) = rest.split_at(error.valid_up_to());
        out.push_str(std::str::from_utf8(good).unwrap_or_default());
        let skip = match (surrogate(bad), bad.get(3..).and_then(surrogate)) {
            (Some(high @ 0xD800..=0xDBFF), Some(low @ 0xDC00..=0xDFFF)) => {
                let scalar = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                out.push(char::from_u32(scalar).unwrap_or(char::REPLACEMENT_CHARACTER));
                6
            }
            (Some(_), _) => {
                out.push(char::REPLACEMENT_CHARACTER);
                3
            }
            (None, _) => {
                out.push(char::REPLACEMENT_CHARACTER);
                error.error_len().unwrap_or(bad.len())
            }
        };
        rest = &bad[skip.min(bad.len())..];
    }
    (out, false)
}

/// The same of a part in UTF-16, the other encoding XML may always be in,
/// which says itself that it is in UTF-8 from here on: a save writes it so.
fn from_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> (String, bool) {
    let units = bytes.as_chunks().0.iter().map(|&two| unit(two));
    let mut whole = bytes.len().is_multiple_of(2);
    let mut text: String = char::decode_utf16(units)
        .map(|c| {
            whole &= c.is_ok();
            c.unwrap_or(char::REPLACEMENT_CHARACTER)
        })
        .collect();
    let end = text.find("?>").filter(|_| text.starts_with("<?xml"));
    let says = end.and_then(|end| text[..end].to_ascii_lowercase().find("utf-16"));
    if let Some(at) = says {
        text.replace_range(at..at + "utf-16".len(), "UTF-8");
    }
    (text, whole)
}

/// A package that is not one, or a part of it that cannot be read.
pub(crate) fn zip_error(e: zip::result::ZipError) -> Error {
    Error::Xlsx(e.to_string())
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Self, Error> {
        Self::from_bytes(std::fs::read(path)?)
    }

    /// Opens the package held in `bytes`, refusing one past the limits.
    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Result<Self, Error> {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(zip_error)?;
        check_declared(&zip)?;
        let folded = zip
            .file_names()
            .enumerate()
            .filter_map(|(i, name)| Some((fold(&name.ok()?), i)))
            .collect();
        Ok(Self {
            zip: RefCell::new(zip),
            folded,
            texts: RefCell::default(),
            repaired: RefCell::default(),
            unreadable: RefCell::default(),
            damaged: RefCell::default(),
            streamed: RefCell::default(),
            skeletons: RefCell::default(),
            shared: RefCell::default(),
            inflated: Cell::new(0),
            repeated: Cell::new(0),
            exceeded: RefCell::new(None),
            sheets: OnceCell::new(),
            made: OnceCell::new(),
        })
    }

    /// The names of every entry.
    pub(crate) fn entry_names(&self) -> Vec<String> {
        let zip = self.zip.borrow();
        let names = zip.file_names().flatten();
        names.map(|n| n.into_owned()).collect()
    }

    /// Fails if an entry went past a limit while inflating. Readers that
    /// met it saw the part as missing, so loading must not carry on.
    pub(crate) fn check(&self) -> Result<(), Error> {
        match self.exceeded.borrow().clone() {
            Some(limit) => Err(Error::PackageTooLarge(limit)),
            None => Ok(()),
        }
    }

    /// Makes anew the parts that say where the others are, where one is
    /// damaged or missing: every reader is given those from here on, and
    /// loading names the parts. Called before anything is read.
    pub(crate) fn mend(&self) -> Mended {
        let names = self.entry_names();
        let mended = mend(
            &names,
            |name| self.read_entry(name),
            |name| self.damaged.borrow().contains(name) || self.unreadable.borrow().contains(name),
            &[],
        );
        for (name, _) in &mended.parts {
            match names.iter().find(|n| n.eq_ignore_ascii_case(name)) {
                None => self.note_unreadable(name),
                Some(there) => self.note_damaged(there),
            }
        }
        let made = mended.parts.iter();
        let made = made.map(|(name, xml)| (fold(name), Rc::from(&**xml)));
        let _ = self.made.set(made.collect());
        mended
    }

    /// The names of all entries.
    pub(crate) fn names(&self) -> Vec<String> {
        let zip = self.zip.borrow();
        zip.file_names()
            .filter_map(|name| Some(name.ok()?.into_owned()))
            .collect()
    }

    /// Where in the archive the entry `name` is: the same for every way of
    /// writing its name, so what is kept of a part is kept by this.
    pub(crate) fn index_of(&self, name: &str) -> Option<usize> {
        self.zip
            .borrow()
            .index_for_name(name)
            .or_else(|| self.folded.get(&fold(name)).copied())
    }

    /// Calls `read` with the entry's inflated bytes as they stream out,
    /// and returns what it returns; `None` if there is no such entry.
    pub(crate) fn stream<T>(
        &self,
        name: &str,
        read: impl FnOnce(&mut dyn BufRead) -> T,
    ) -> Option<T> {
        let index = self.index_of(name)?;
        let mut zip = self.zip.borrow_mut();
        let file = zip.by_index(index).ok()?;
        let entry = Limited {
            declared: file.size(),
            compressed: file.compressed_size(),
            name: file.name().map(|n| n.into_owned()).unwrap_or_default(),
            inner: file,
            read: 0,
            again: self.skeletons.borrow().contains_key(&index),
            archive: self,
        };
        let mut reader = BufReader::with_capacity(64 << 10, entry);
        Some(read(&mut reader))
    }

    /// The part as text: for a worksheet whose cells were read, without
    /// them. `None` if there is no such part or it cannot be read. Text
    /// that is not UTF-8 throughout is read with each bad sequence
    /// replaced (see [`lenient`]), and the part is among
    /// [`Self::repaired`]: Excel itself writes a lone surrogate into an
    /// equation at times, and a part with one is not a part to drop.
    pub(crate) fn read_entry(&self, name: &str) -> Option<Rc<str>> {
        if let Some(made) = self.made.get().filter(|made| !made.is_empty())
            && let Some(xml) = made.get(&fold(name))
        {
            return Some(xml.clone());
        }
        let index = self.index_of(name)?;
        if let Some(xml) = self.skeletons.borrow().get(&index) {
            return Some(xml.clone());
        }
        if let Some(text) = self.texts.borrow().get(&index) {
            return text.clone();
        }
        let read = self.stream(name, |r| {
            let mut bytes = Vec::new();
            r.read_to_end(&mut bytes).ok()?;
            Some(lenient(bytes))
        });
        let text = match read {
            // The entry is there, and not even its start can be read; or it
            // has no bytes that inflate.
            None | Some(None) => {
                self.note_unreadable(name);
                None
            }
            Some(Some((text, whole))) => {
                if !whole {
                    self.repaired.borrow_mut().insert(name.to_owned());
                }
                self.readable(name, text).map(Rc::from)
            }
        };
        self.texts.borrow_mut().insert(index, text.clone());
        text
    }

    /// The part as text, for one that Excel writes anew for each sheet or
    /// object naming it. One named again is read again, as Excel does, but
    /// counts towards [`MAX_REPEATED`]: what is made of it is made for each
    /// that names it.
    pub(crate) fn read_shared(&self, name: &str) -> Option<Rc<str>> {
        let text = self.read_entry(name)?;
        if !self.shared.borrow_mut().insert(self.index_of(name)?) {
            self.repeat(name, text.len() as u64).ok()?;
        }
        Some(text)
    }

    /// Counts `bytes` of the part `name` as read again.
    pub(crate) fn repeat(&self, name: &str, bytes: u64) -> std::io::Result<()> {
        let repeated = self.repeated.get().saturating_add(bytes);
        self.repeated.set(repeated);
        if repeated > MAX_REPEATED {
            return Err(self.exceed(PackageLimit::Repeated(name.to_owned())));
        }
        Ok(())
    }

    /// `text`, all of the part `name`, as the readers are given it: where
    /// it is damaged, what can be read stands in for it (see [`damage`]),
    /// and loading says so.
    fn readable(&self, name: &str, text: String) -> Option<String> {
        match damage::read(name, &text) {
            Reading::Whole => Some(text),
            Reading::Cut(cut) => {
                self.damaged.borrow_mut().insert(name.to_owned());
                Some(cut)
            }
            Reading::Empty(empty) => {
                self.note_unreadable(name);
                Some(empty)
            }
            Reading::Nothing => {
                self.note_unreadable(name);
                None
            }
        }
    }

    /// Records that a part was read as it streamed by, and whether it was
    /// whole.
    pub(crate) fn note_streamed(&self, name: &str, whole: bool) {
        self.streamed.borrow_mut().extend(self.index_of(name));
        if !whole {
            self.note_damaged(name);
        }
    }

    /// Records that a part read as it streamed by ended before its end.
    pub(crate) fn note_damaged(&self, name: &str) {
        self.damaged.borrow_mut().insert(name.to_owned());
    }

    /// Reads through the parts no reader asked for, to say which of them
    /// are damaged: a save keeps them as they are. Of those that are not
    /// XML, such as pictures and macros, it is whether they unpack to what
    /// was packed, whoever read them.
    pub(crate) fn check_unread(&self) {
        for name in self.entry_names() {
            if !damage::is_xml(&name) {
                if self.index_of(&name).is_some_and(|i| !self.unpacks(i)) {
                    self.note_unreadable(&name);
                }
                continue;
            }
            let read = self.index_of(&name).is_none_or(|index| {
                self.texts.borrow().contains_key(&index)
                    || self.streamed.borrow().contains(&index)
                    || self.skeletons.borrow().contains_key(&index)
            });
            if !read {
                let text = self.stream(&name, |r| {
                    let mut bytes = Vec::new();
                    r.read_to_end(&mut bytes).ok()?;
                    Some(lenient(bytes).0)
                });
                match text.flatten() {
                    Some(text) => drop(self.readable(&name, text)),
                    None => self.note_unreadable(&name),
                }
            }
        }
    }

    /// Whether the entry at `index` unpacks whole. It is no reading of what
    /// it holds, and does not count towards the limits: the sizes entries
    /// declare were held to them, and none gives more than it declares.
    fn unpacks(&self, index: usize) -> bool {
        let mut zip = self.zip.borrow_mut();
        let entry = zip.by_index(index);
        entry.is_ok_and(|mut entry| std::io::copy(&mut entry, &mut std::io::sink()).is_ok())
    }

    /// The parts of which only what is before the damage was read, by
    /// name.
    pub(crate) fn damaged(&self) -> Vec<String> {
        let unreadable = self.unreadable.borrow();
        let damaged = self.damaged.borrow();
        damaged.difference(&unreadable).cloned().collect()
    }

    /// All parts that are damaged or could not be read, by name.
    pub(crate) fn not_whole(&self) -> Vec<String> {
        let unreadable = self.unreadable.borrow();
        self.damaged.borrow().union(&unreadable).cloned().collect()
    }

    /// Records that part `name`, which the package has, could not be
    /// read, so that loading says so instead of leaving out what it
    /// holds without a word.
    pub(crate) fn note_unreadable(&self, name: &str) {
        self.unreadable.borrow_mut().insert(name.to_owned());
    }

    /// The parts read with bad text replaced, by name.
    pub(crate) fn repaired(&self) -> Vec<String> {
        self.repaired.borrow().iter().cloned().collect()
    }

    /// The parts that could not be read, by name.
    pub(crate) fn unreadable(&self) -> Vec<String> {
        self.unreadable.borrow().iter().cloned().collect()
    }

    /// Records what a worksheet is without its cells, once they are read,
    /// for the readers that come after.
    pub(crate) fn set_skeleton(&self, name: &str, xml: String) {
        if let Some(index) = self.index_of(name)
            && let Some(xml) = self.readable(name, xml)
        {
            self.skeletons.borrow_mut().insert(index, xml.into());
        }
    }

    /// Each sheet's name and the entry holding it, in tab order, from the
    /// workbook part and its relationships.
    pub(crate) fn sheet_entries(&self) -> Option<Vec<(String, String)>> {
        self.sheets
            .get_or_init(|| {
                let workbook = self.read_entry("xl/workbook.xml")?;
                let rels = self.read_entry("xl/_rels/workbook.xml.rels")?;
                // Of several with one id the first counts, as in a save.
                let mut targets: HashMap<String, String> = HashMap::new();
                for mut a in elements(&rels, "Relationship") {
                    if let (Some(id), Some(target)) = (a.remove("Id"), a.remove("Target")) {
                        targets.entry(id).or_insert(target);
                    }
                }
                let mut entries = Vec::new();
                for mut sheet in elements(&workbook, "sheet") {
                    let Some(name) = sheet.remove("name") else {
                        continue;
                    };
                    // The relationship id attribute is namespaced, usually `r:id`.
                    let Some(target) = sheet
                        .iter()
                        .find(|(k, _)| k.ends_with(":id"))
                        .and_then(|(_, id)| targets.get(id))
                    else {
                        continue;
                    };
                    entries.push((name, resolve("xl", target)));
                }
                Some(entries)
            })
            .clone()
    }

    fn exceed(&self, limit: PackageLimit) -> std::io::Error {
        let message = limit.to_string();
        self.exceeded.borrow_mut().get_or_insert(limit);
        std::io::Error::other(message)
    }
}

/// A name as [`Archive::folded`] keys it.
pub(crate) fn fold(name: &str) -> String {
    name.replace('\\', "/").to_ascii_lowercase()
}

/// Refuses an archive whose declared entries go past the limits, before
/// anything is inflated.
pub(crate) fn check_declared<R: Read + std::io::Seek>(zip: &ZipArchive<R>) -> Result<(), Error> {
    if zip.len() > MAX_ENTRIES {
        return Err(Error::PackageTooLarge(PackageLimit::Entries(zip.len())));
    }
    let mut total: u64 = 0;
    for i in 0..zip.len() {
        let Ok(entry) = zip.by_index_data(i) else {
            continue;
        };
        let size = entry.size();
        total = total.saturating_add(size);
        if total > MAX_UNCOMPRESSED {
            return Err(Error::PackageTooLarge(PackageLimit::Uncompressed));
        }
        if over_ratio(size, entry.compressed_size()) {
            let name = entry.name().map(|n| n.into_owned()).unwrap_or_default();
            return Err(Error::PackageTooLarge(PackageLimit::Ratio(name)));
        }
    }
    Ok(())
}

/// Checks the zip archive in `bytes`, if it is one, against the limits.
pub(crate) fn check_bytes(bytes: &[u8]) -> Result<(), Error> {
    match ZipArchive::new(Cursor::new(bytes)) {
        Ok(zip) => check_declared(&zip),
        Err(_) => Ok(()),
    }
}

fn over_ratio(size: u64, compressed: u64) -> bool {
    size > RATIO_FLOOR && size > compressed.saturating_mul(MAX_RATIO)
}

/// An entry being inflated, held to the limits byte by byte.
struct Limited<'a, R> {
    inner: R,
    name: String,
    declared: u64,
    compressed: u64,
    read: u64,
    /// A worksheet whose cells were read already.
    again: bool,
    archive: &'a Archive,
}

impl<R: Read> Read for Limited<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        let added = n as u64;
        self.read += added;
        let total = self.archive.inflated.get() + added;
        self.archive.inflated.set(total);
        if self.read > self.declared {
            // The zip reader stops there itself.
            let message = "the part is larger than the file says";
            return Err(std::io::Error::other(message));
        }
        if total > MAX_UNCOMPRESSED {
            return Err(self.archive.exceed(PackageLimit::Uncompressed));
        }
        if self.again {
            self.archive.repeat(&self.name, added)?;
        }
        if over_ratio(self.read, self.compressed) {
            return Err(self.archive.exceed(PackageLimit::Ratio(self.name.clone())));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in entries {
            out.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(bytes).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn text_that_is_not_utf8_is_read_with_the_bad_replaced() {
        assert_eq!(
            lenient(b"plain \xc3\xa9".to_vec()),
            ("plain é".to_owned(), true)
        );
        // A lone surrogate, as Excel wrote one, is one replacement.
        let (text, whole) = lenient(b"<m:t>\xed\xb1\x93</m:t>".to_vec());
        assert_eq!((text.as_str(), whole), ("<m:t>\u{fffd}</m:t>", false));
        // A pair of them is the character they stand for.
        let (text, whole) = lenient(b"a\xed\xa0\xb5\xed\xb1\x93b".to_vec());
        assert_eq!((text.as_str(), whole), ("a\u{1d453}b", false));
        // Anything else that is no UTF-8, cut off at the end too.
        let (text, _) = lenient(b"a\xffb\xe2\x82".to_vec());
        assert_eq!(text, "a\u{fffd}b\u{fffd}");
        let (text, _) = lenient(b"\xed\xa0".to_vec());
        assert_eq!(text, "\u{fffd}\u{fffd}");
    }

    #[test]
    fn a_part_that_is_not_utf8_is_read_and_said_to_be_repaired() {
        let archive = Archive::from_bytes(zip_of(&[
            ("a.xml", b"<a>\xed\xb1\x93</a>"),
            ("b.xml", b"<b/>"),
        ]))
        .unwrap();
        assert_eq!(
            archive.read_entry("a.xml").as_deref(),
            Some("<a>\u{fffd}</a>")
        );
        assert_eq!(archive.read_entry("b.xml").as_deref(), Some("<b/>"));
        assert_eq!(archive.read_entry("c.xml"), None);
        assert_eq!(archive.repaired(), ["a.xml"]);
        assert!(archive.unreadable().is_empty());
    }

    #[test]
    fn a_worksheet_is_not_read_again_without_end() {
        let sheet = vec![b' '; 5 << 20];
        let archive = Archive::from_bytes(zip_of(&[("sheet.xml", &sheet)])).unwrap();
        let read = || {
            archive.stream("sheet.xml", |r| r.read_to_end(&mut Vec::new()).is_ok());
            archive.set_skeleton("sheet.xml", String::new());
            archive.check()
        };
        for _ in 0..7 {
            read().unwrap();
        }
        assert!(matches!(
            read(),
            Err(Error::PackageTooLarge(PackageLimit::Repeated(name))) if name == "sheet.xml"
        ));
    }

    #[test]
    fn reads_parts_once_and_finds_them_in_any_case() {
        let bytes = zip_of(&[
            ("xl/workbook.xml", b"<workbook/>"),
            ("xl/Other.xml", b"<x/>"),
        ]);
        let archive = Archive::from_bytes(bytes).unwrap();
        assert_eq!(
            archive.read_entry("xl/workbook.xml").as_deref(),
            Some("<workbook/>")
        );
        assert_eq!(archive.read_entry("xl/other.xml").as_deref(), Some("<x/>"));
        assert_eq!(archive.read_entry("xl/missing.xml"), None);
        let inflated = archive.inflated.get();
        archive.read_entry("xl/workbook.xml");
        assert_eq!(archive.inflated.get(), inflated, "the part was kept");
        archive.check().unwrap();
    }

    #[test]
    fn a_part_named_in_many_cases_is_inflated_once() {
        let archive = Archive::from_bytes(zip_of(&[("xl/part.xml", b"<part/>")])).unwrap();
        for name in ["xl/part.xml", "xl/Part.xml", "XL\\PART.xml", "xl/PART.XML"] {
            assert_eq!(archive.read_entry(name).as_deref(), Some("<part/>"));
        }
        assert_eq!(archive.inflated.get(), 7);
    }

    #[test]
    fn a_part_shared_by_many_is_not_given_out_without_end() {
        let part = [b"<a>".as_slice(), &vec![b' '; 5 << 20], b"</a>"].concat();
        let archive = Archive::from_bytes(zip_of(&[("a.xml", &part)])).unwrap();
        for _ in 0..7 {
            assert!(archive.read_shared("a.xml").is_some());
        }
        archive.check().unwrap();
        assert!(archive.read_shared("A.xml").is_none());
        assert!(archive.check().is_err());
    }

    #[test]
    fn refuses_too_many_entries() {
        let names: Vec<String> = (0..=MAX_ENTRIES).map(|i| format!("p{i}")).collect();
        let entries: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b""[..])).collect();
        let err = Archive::from_bytes(zip_of(&entries)).err().unwrap();
        assert!(matches!(
            err,
            Error::PackageTooLarge(PackageLimit::Entries(n)) if n == MAX_ENTRIES + 1
        ));
        assert!(err.to_string().contains("parts"), "{err}");
    }

    #[test]
    fn refuses_an_entry_that_compresses_like_a_bomb() {
        // Zeros deflate about a thousand times over.
        let zeros = vec![0u8; (RATIO_FLOOR + (1 << 20)) as usize];
        let err = Archive::from_bytes(zip_of(&[("xl/worksheets/sheet1.xml", &zeros)]))
            .err()
            .unwrap();
        assert_eq!(
            err.to_string(),
            "xl/worksheets/sheet1.xml unpacks to more than 400 times its packed size, \
             which is how a zip bomb looks"
        );
        // Below the floor the same ratio is fine.
        let small = vec![0u8; 1 << 20];
        Archive::from_bytes(zip_of(&[("a.xml", &small)])).unwrap();
    }

    /// The archive with the inflated size its central directory declares
    /// for every entry replaced by `size`, and the compressed size by
    /// `compressed` when given, keeping the data as it is.
    fn declaring(mut bytes: Vec<u8>, size: u32, compressed: Option<u32>) -> Vec<u8> {
        let mut i = 0;
        while i + 46 <= bytes.len() {
            // Local headers hold the sizes 4 bytes earlier than central
            // directory entries do.
            let at = match bytes[i..i + 4] {
                [0x50, 0x4b, 0x03, 0x04] => i + 14,
                [0x50, 0x4b, 0x01, 0x02] => i + 16,
                _ => {
                    i += 1;
                    continue;
                }
            };
            if let Some(compressed) = compressed {
                bytes[at + 4..at + 8].copy_from_slice(&compressed.to_le_bytes());
            }
            bytes[at + 8..at + 12].copy_from_slice(&size.to_le_bytes());
            i += 30;
        }
        bytes
    }

    #[test]
    fn holds_entries_to_what_they_declare_while_inflating() {
        let text = "<sst>".to_owned() + &"<si><t>x</t></si>".repeat(1000) + "</sst>";
        let bytes = declaring(
            zip_of(&[("xl/sharedStrings.xml", text.as_bytes())]),
            100,
            None,
        );
        let archive = Archive::from_bytes(bytes).unwrap();
        assert_eq!(archive.read_entry("xl/sharedStrings.xml"), None);
        // A bit changed in it looks the same, so it is damage to that part.
        archive.check().unwrap();
        assert_eq!(archive.unreadable(), ["xl/sharedStrings.xml"]);
        assert!(archive.inflated.get() <= 100);
    }

    #[test]
    fn refuses_a_total_past_the_limit_from_declared_sizes() {
        // Five entries each declaring a gigabyte, holding almost nothing.
        let entries: Vec<(String, Vec<u8>)> = (0..5)
            .map(|i| (format!("p{i}.xml"), vec![b'x'; 10]))
            .collect();
        let refs: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let bytes = declaring(zip_of(&refs), 1 << 30, Some(1 << 27));
        let err = Archive::from_bytes(bytes).err().unwrap();
        assert!(matches!(
            err,
            Error::PackageTooLarge(PackageLimit::Uncompressed)
        ));
        assert_eq!(
            err.to_string(),
            "the file unpacks to more than 4 GB, more than zcel opens"
        );
    }
}
