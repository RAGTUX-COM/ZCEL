//! Whose a workbook's file is while it is open, told as Excel tells it.
//!
//! Excel keeps the file open so that others can read it and not write it,
//! and leaves an owner file beside it: `~$Book.xlsx`, hidden, of 165 bytes,
//! which holds the name of who has the workbook. The next Excel cannot open
//! the workbook for writing, reads the name and offers it read-only. Watched
//! in Excel 16.0.20625:
//!
//! - .xlsx, .xlsm, .xltx, .xltm, .xlsb and .ods files get an owner file;
//!   .xls and text files are only kept open;
//! - it is made to go with the process that made it, so that a crash leaves
//!   none; one can still be left where a computer or its network went;
//! - one nobody holds does not keep Excel from the workbook. Excel leaves it
//!   there, and zcel takes its place;
//! - one somebody holds does, even with the workbook itself free.
//!
//! macOS and Linux have no such way of keeping a file from others. There
//! zcel locks the file, which only programs that ask for it notice, and an
//! owner file there already is taken to be its owner's, unless it has the
//! name of the user, who left it.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use encoding_rs::WINDOWS_1252;

use crate::on_disk;
use crate::{Error, Expected, Format, Prepared, Written};

/// The owner file: a byte with the length of the name, the name in the
/// system's code page and spaces to 55 bytes; then the same in UTF-16, the
/// length in two bytes.
const LEN: usize = 165;
const WIDE: usize = 55;
/// The most letters of a name it has room for.
const MAX_NAME: usize = 54;

fn to_bytes(user: &str) -> [u8; LEN] {
    let mut bytes = [0; LEN];
    // As far as it goes without half a letter.
    let mut units = 0;
    let name: String = user
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= MAX_NAME
        })
        .collect();
    let narrow: Vec<u8> = name
        .chars()
        .map(|c| match WINDOWS_1252.encode(c.encode_utf8(&mut [0; 4])) {
            (byte, _, false) => byte[0],
            _ => b'?',
        })
        .collect();
    bytes[0] = narrow.len() as u8;
    bytes[1..WIDE].fill(b' ');
    bytes[1..=narrow.len()].copy_from_slice(&narrow);
    let wide: Vec<u16> = name.encode_utf16().collect();
    bytes[WIDE] = wide.len() as u8;
    let room = bytes[WIDE + 2..].as_chunks_mut::<2>().0;
    for (unit, to) in wide.into_iter().chain(std::iter::repeat(0x20)).zip(room) {
        *to = unit.to_le_bytes();
    }
    bytes
}

/// Whether `c` cannot be seen, breaks a line or turns the writing round:
/// what has no place in text of somebody else's making that a question shows.
pub fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{feff}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}')
}

/// The name in an owner file, `None` in what is none or names nobody.
fn name_in(bytes: &[u8]) -> Option<String> {
    if bytes.len() != LEN {
        return None;
    }
    let wide = usize::from(u16::from_le_bytes([bytes[WIDE], bytes[WIDE + 1]]));
    let name = if (1..=MAX_NAME).contains(&wide) {
        let units = bytes[WIDE + 2..].as_chunks::<2>().0.iter().take(wide);
        let units: Vec<u16> = units.map(|u| u16::from_le_bytes(*u)).collect();
        String::from_utf16_lossy(&units)
    } else {
        let narrow = usize::from(bytes[0]).min(MAX_NAME);
        WINDOWS_1252.decode(&bytes[1..=narrow]).0.into_owned()
    };
    // Whoever wrote it, it is shown on one line and as it reads.
    let name = name.replace(is_unseen, " ");
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Where the owner file of the workbook at `path` is, for the kinds of
/// files that have one.
fn owner_path(path: &Path) -> Option<PathBuf> {
    if matches!(Format::from_path(path).ok()?, Format::Csv | Format::Xls) {
        return None;
    }
    let mut name = std::ffi::OsString::from("~$");
    name.push(path.file_name()?);
    Some(path.with_file_name(name))
}

/// Who the owner file of the workbook at `path` names.
fn owner_of(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let owner = owner_path(path)?;
    // Not a link, which could lead to another computer, nor a pipe, which
    // would not end.
    if !std::fs::symlink_metadata(&owner).ok()?.is_file() {
        return None;
    }
    let file = File::open(owner).ok()?;
    file.take(LEN as u64 + 1).read_to_end(&mut bytes).ok()?;
    name_in(&bytes)
}

/// What came of asking for a workbook's file.
#[derive(Debug)]
pub enum Taken {
    /// It is the one's who asked until every copy of this has gone.
    Held(Held),
    /// Another program has it: whose, if that is known.
    InUse(Option<String>),
    /// It can be read and not written, whoever has it.
    ReadOnly,
    /// There is no such file, or none that can be kept.
    Not,
}

/// A workbook's file kept from others, with its owner file. The file is
/// free and the owner file gone once the last copy of this is dropped.
#[derive(Debug, Clone)]
pub struct Held(Arc<Mutex<Hold>>);

#[derive(Debug)]
struct Hold {
    path: PathBuf,
    file: Option<File>,
    _owner: Option<Owner>,
}

impl PartialEq for Held {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Held {
    /// Takes the file at `path` for `user`.
    pub fn take(path: &Path, user: &str) -> Taken {
        // The file itself, so that all who open it by any path meet there.
        let Ok(path) = std::fs::canonicalize(path) else {
            return Taken::Not;
        };
        let file = match system::keep(&path) {
            Ok(file) => file,
            Err(Refused::InUse) => return Taken::InUse(owner_of(&path)),
            Err(Refused::ReadOnly) => return Taken::ReadOnly,
            Err(Refused::Not) => return Taken::Not,
        };
        let owner = match owner_path(&path).map(|to| Owner::make(to, user)) {
            Some(Err(Refused::InUse)) => return Taken::InUse(owner_of(&path)),
            // A folder nobody may write to has none.
            Some(Err(_)) | None => None,
            Some(Ok(owner)) => Some(owner),
        };
        Taken::Held(Self(Arc::new(Mutex::new(Hold {
            path,
            file: Some(file),
            _owner: owner,
        }))))
    }

    fn hold(&self) -> MutexGuard<'_, Hold> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether `path` leads to the file held, by the name it is held under.
    /// Another name of the same file (a hard link) does not: saving gives
    /// the name saved to a new file, and leaves the other with the old one.
    pub fn is_at(&self, path: &Path) -> bool {
        std::fs::canonicalize(path).map_or(true, |real| real == self.hold().path)
    }

    /// Writes `file` in place of the one held, or of the one at `path` when
    /// that is another name of it, as [`Prepared::write_over`] does. The file
    /// is let go of only while the two are exchanged.
    pub fn write(
        &self,
        file: &Prepared,
        path: &Path,
        expected: Expected,
    ) -> Result<Written, Error> {
        let mut hold = self.hold();
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| hold.path.clone());
        let written = on_disk::replace(&path, &file.bytes, expected, || hold.file = None);
        hold.keep();
        written
    }

    /// Opens the file again if it could not be after a save, because a
    /// program that looks at every new file had it. Whether it is kept.
    pub fn keep(&self) -> bool {
        self.hold().keep()
    }
}

impl Hold {
    fn keep(&mut self) -> bool {
        if self.file.is_none() {
            self.file = system::keep(&self.path).ok();
        }
        self.file.is_some()
    }
}

enum Refused {
    InUse,
    ReadOnly,
    Not,
}

/// An owner file, which goes when this does.
#[derive(Debug)]
struct Owner {
    _file: File,
    #[cfg(not(windows))]
    path: PathBuf,
}

impl Owner {
    fn make(path: PathBuf, user: &str) -> Result<Self, Refused> {
        use std::io::Write;
        system::clear(&path, user)?;
        let mut file = system::create(&path).map_err(|_| Refused::Not)?;
        let written = file.write_all(&to_bytes(user));
        let owner = Self {
            _file: file,
            #[cfg(not(windows))]
            path,
        };
        written.map(|()| owner).map_err(|_| Refused::Not)
    }
}

#[cfg(not(windows))]
impl Drop for Owner {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(windows)]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io::{Error, ErrorKind};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::time::Duration;

    use super::{LEN, Refused};

    const SHARE_READ: u32 = 0x1;
    const READ_WRITE_DELETE: u32 = 0x8000_0000 | 0x4000_0000 | 0x0001_0000;
    const HIDDEN: u32 = 0x2;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;

    /// How often a file that is busy is tried, and how long after each
    /// other.
    const TRIES: u32 = 4;
    const BETWEEN: Duration = Duration::from_millis(100);

    fn is_in_use(e: &Error) -> bool {
        const SHARING_VIOLATION: i32 = 32;
        const LOCK_VIOLATION: i32 = 33;
        matches!(e.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
    }

    /// Opens the file for writing, others for reading only, as Excel has
    /// its workbooks. One that is busy is tried again: a program that only
    /// looks at a new file (a virus scanner, an index) is done in a moment.
    pub(super) fn keep(path: &Path) -> Result<File, Refused> {
        for again in (0..TRIES).rev() {
            let opened = OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(SHARE_READ)
                .open(path);
            match opened {
                Ok(file) => return Ok(file),
                Err(e) if is_in_use(&e) && again > 0 => {
                    std::thread::sleep(BETWEEN);
                }
                Err(e) if is_in_use(&e) => return Err(Refused::InUse),
                Err(e) if e.kind() == ErrorKind::PermissionDenied => {
                    return Err(match File::open(path) {
                        Ok(_) => Refused::ReadOnly,
                        Err(_) => Refused::Not,
                    });
                }
                Err(_) => break,
            }
        }
        Err(Refused::Not)
    }

    /// Removes an owner file nobody holds any more. What is no owner file is
    /// left where it is.
    pub(super) fn clear(path: &Path, _user: &str) -> Result<(), Refused> {
        let Ok(there) = std::fs::symlink_metadata(path) else {
            return Ok(());
        };
        if !there.is_file() || there.len() != LEN as u64 {
            return Err(Refused::Not);
        }
        for again in (0..TRIES).rev() {
            match std::fs::remove_file(path) {
                Err(e) if is_in_use(&e) && again > 0 => std::thread::sleep(BETWEEN),
                Err(e) if is_in_use(&e) => return Err(Refused::InUse),
                Err(_) => break,
                Ok(()) => return Ok(()),
            }
        }
        Err(Refused::Not)
    }

    /// Makes an owner file, which Windows removes once it is closed, by a
    /// crash too.
    pub(super) fn create(path: &Path) -> std::io::Result<File> {
        let file = OpenOptions::new()
            .access_mode(READ_WRITE_DELETE)
            .write(true)
            .create_new(true)
            .share_mode(SHARE_READ)
            .attributes(HIDDEN)
            .custom_flags(DELETE_ON_CLOSE)
            .open(path)?;
        // Excel's is not for the index either, which no open can say.
        if let Some(path) = path.to_str() {
            use winsafe::co::FILE_ATTRIBUTE as Attribute;
            let attributes =
                Attribute::HIDDEN | Attribute::ARCHIVE | Attribute::NOT_CONTENT_INDEXED;
            let _ = winsafe::SetFileAttributes(path, attributes);
        }
        Ok(file)
    }
}

#[cfg(not(windows))]
mod system {
    use std::fs::{File, OpenOptions, TryLockError};
    use std::io::ErrorKind;
    use std::path::Path;

    use super::{LEN, Refused, name_in};

    pub(super) fn keep(path: &Path) -> Result<File, Refused> {
        let opened = OpenOptions::new().read(true).write(true).open(path);
        let file = opened.map_err(|e| match e.kind() {
            ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => Refused::ReadOnly,
            ErrorKind::ResourceBusy => Refused::InUse,
            _ => Refused::Not,
        })?;
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => Err(Refused::InUse),
            // Some network drives have no locks.
            Ok(()) | Err(TryLockError::Error(_)) => Ok(file),
        }
    }

    pub(super) fn clear(path: &Path, user: &str) -> Result<(), Refused> {
        let Ok(there) = std::fs::symlink_metadata(path) else {
            return Ok(());
        };
        if !there.is_file() || there.len() != LEN as u64 {
            return Err(Refused::Not);
        }
        let own = std::fs::read(path).ok().and_then(|bytes| name_in(&bytes));
        if own != name_in(&super::to_bytes(user)) {
            return Err(Refused::InUse);
        }
        std::fs::remove_file(path).map_err(|_| Refused::Not)
    }

    pub(super) fn create(path: &Path) -> std::io::Result<File> {
        OpenOptions::new().write(true).create_new(true).open(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "Excel User";

    fn a_file(name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, b"first").unwrap();
        (dir, path)
    }

    fn held(path: &Path, user: &str) -> Held {
        match Held::take(path, user) {
            Taken::Held(held) => held,
            other => panic!("{other:?}"),
        }
    }

    fn who_has(path: &Path) -> Option<String> {
        match Held::take(path, "somebody else") {
            Taken::InUse(by) => by,
            other => panic!("{other:?}"),
        }
    }

    /// As Excel writes it, but for the name.
    #[test]
    fn an_owner_file_is_byte_for_byte_excels() {
        let bytes = to_bytes("Zoë");
        let mut excel = vec![3, b'Z', b'o', 0xEB];
        excel.resize(55, b' ');
        excel.extend([3, 0, b'Z', 0, b'o', 0, 0xEB, 0]);
        while excel.len() < 165 {
            excel.extend([b' ', 0]);
        }
        assert_eq!(bytes.as_slice(), excel);
        assert_eq!(name_in(&bytes).as_deref(), Some("Zoë"));
    }

    #[test]
    fn names_of_all_kinds_are_read_back() {
        for name in ["Excel User", "山田 太郎", "Ж", "🦀 crab"] {
            assert_eq!(name_in(&to_bytes(name)).as_deref(), Some(name));
        }
        let long = "é".repeat(60);
        assert_eq!(name_in(&to_bytes(&long)), Some("é".repeat(54)));
        // Not half of the last letter.
        let crabs = format!("a{}", "🦀".repeat(30));
        let read = name_in(&to_bytes(&crabs)).unwrap();
        assert_eq!(read, format!("a{}", "🦀".repeat(26)));
        assert_eq!(name_in(&to_bytes("")), None);
        assert_eq!(name_in(b"no owner file"), None);
        // What is no name is shown as none, or on one line.
        assert_eq!(name_in(&[0xFF; LEN]).map(|n| n.len()), Some(108));
        assert_eq!(name_in(&to_bytes("a\nb")).as_deref(), Some("a b"));
        // Nor does one turn the question round it, or hide a part of itself.
        let sly = "Bob\u{202e}\u{2066}\u{200b}\u{2028}x";
        assert_eq!(name_in(&to_bytes(sly)).as_deref(), Some("Bob    x"));
    }

    #[test]
    fn a_file_is_one_s_until_it_is_let_go_of() {
        let (dir, path) = a_file("Book.xlsx");
        let owner = dir.path().join("~$Book.xlsx");
        let ours = held(&path, USER);
        assert!(owner.exists());
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        // Anybody can read it.
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            assert!(std::fs::write(&path, b"other").is_err());
            assert!(std::fs::remove_file(&path).is_err());
            // Hidden, to be archived and not indexed, as Excel's.
            let owner = std::fs::metadata(&owner).unwrap();
            assert_eq!(owner.file_attributes(), 0x2 | 0x20 | 0x2000);
        }
        let other_window = ours.clone();
        assert_eq!(ours, other_window);
        drop(ours);
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        drop(other_window);
        assert!(!owner.exists());
        held(&path, "somebody else");
    }

    #[test]
    fn a_save_keeps_the_file_from_others() {
        let (dir, path) = a_file("Book.xlsx");
        let ours = held(&path, USER);
        let file = Prepared {
            bytes: b"second".to_vec(),
            left_out: Vec::new(),
            damaged: Vec::new(),
            missed: Default::default(),
            settled: Default::default(),
        };
        let seen = Expected::Seen(crate::Stamp::of(&path));
        let written = ours.write(&file, &path, seen).unwrap();
        assert!(matches!(written, Written::Done { kept: true, .. }));
        assert!(ours.keep());
        assert_eq!(std::fs::read(&path).unwrap(), b"second");
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        // One that is not written stays held too.
        let written = ours.write(&file, &path, Expected::Seen(None)).unwrap();
        assert!(matches!(written, Written::Changed(_)));
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        drop(ours);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    /// Saving to one of two names of a file is of that name, whichever the
    /// file is held under.
    #[test]
    fn a_file_with_two_names_is_written_under_the_one_asked_for() {
        let (dir, path) = a_file("Book.xlsx");
        let second = dir.path().join("Second.xlsx");
        // A disk may have no such thing.
        if std::fs::hard_link(&path, &second).is_err() {
            eprintln!("no hard link could be made: the case was not run");
            return;
        }
        let ours = held(&path, USER);
        assert!(ours.is_at(&path) && !ours.is_at(&second));
        let file = Prepared {
            bytes: b"second".to_vec(),
            left_out: Vec::new(),
            damaged: Vec::new(),
            missed: Default::default(),
            settled: Default::default(),
        };
        ours.write(&file, &second, Expected::Anything).unwrap();
        assert_eq!(std::fs::read(&second).unwrap(), b"second");
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        held(&second, USER);
    }

    /// The name is read out of a file only.
    #[test]
    fn a_name_is_not_read_through_a_link() {
        let (dir, path) = a_file("Book.xlsx");
        let elsewhere = dir.path().join("elsewhere");
        std::fs::write(&elsewhere, to_bytes("Somebody")).unwrap();
        let owner = dir.path().join("~$Book.xlsx");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&elsewhere, &owner);
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&elsewhere, &owner);
        if linked.is_err() {
            eprintln!("no symbolic link could be made: the case was not run");
            return;
        }
        assert_eq!(owner_of(&path), None);
        // Nor is what it leads to taken for a leftover.
        drop(held(&path, USER));
        assert!(elsewhere.exists() && owner.symlink_metadata().is_ok());
    }

    /// Text and .xls files have none in Excel either.
    #[test]
    fn a_text_file_is_held_without_an_owner_file() {
        for name in ["Book.csv", "Book.txt", "Book.xls"] {
            let (dir, path) = a_file(name);
            let _ours = held(&path, USER);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
            assert_eq!(who_has(&path), None);
        }
    }

    /// Where a computer went with a workbook open.
    #[test]
    fn an_owner_file_left_behind_is_replaced_and_goes() {
        let (dir, path) = a_file("Book.xlsx");
        let owner = dir.path().join("~$Book.xlsx");
        // Of somebody else's only Windows can tell that nobody holds it.
        let left_by = if cfg!(windows) { "Left Behind" } else { USER };
        std::fs::write(&owner, to_bytes(left_by)).unwrap();
        let ours = held(&path, USER);
        assert_eq!(who_has(&path).as_deref(), Some(USER));
        drop(ours);
        assert!(!owner.exists());
    }

    /// Somebody may give a workbook of theirs such a name.
    #[test]
    fn what_is_no_owner_file_is_left_alone() {
        let (dir, path) = a_file("Book.xlsx");
        let owner = dir.path().join("~$Book.xlsx");
        std::fs::write(&owner, b"a workbook").unwrap();
        let ours = held(&path, USER);
        assert_eq!(who_has(&path), None);
        drop(ours);
        assert_eq!(std::fs::read(&owner).unwrap(), b"a workbook");
    }

    /// As Excel: whoever holds an owner file has the workbook, though they
    /// do not keep it open.
    #[cfg(windows)]
    #[test]
    fn an_owner_file_somebody_holds_counts() {
        let (dir, path) = a_file("Book.xlsx");
        let owner = Owner::make(dir.path().join("~$Book.xlsx"), "Holds It");
        assert_eq!(who_has(&path).as_deref(), Some("Holds It"));
        drop(owner);
        held(&path, USER);
    }

    #[test]
    fn a_file_that_cannot_be_written_is_read_only() {
        let (dir, path) = a_file("Book.xlsx");
        let set = |on: bool| {
            let mut rights = std::fs::metadata(&path).unwrap().permissions();
            rights.set_readonly(on);
            std::fs::set_permissions(&path, rights).unwrap();
        };
        set(true);
        // Whoever may do anything, as root, can write it.
        if cfg!(windows) {
            assert!(matches!(Held::take(&path, USER), Taken::ReadOnly));
        }
        set(false);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(matches!(
            Held::take(&dir.path().join("none.xlsx"), USER),
            Taken::Not
        ));
    }
}
