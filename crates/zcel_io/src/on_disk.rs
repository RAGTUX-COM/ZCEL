//! A workbook's file on the disk: how one state of it is told from another,
//! so that a save knows when somebody else has written it, and how a new
//! one takes its place.

use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use crate::Error;

/// What tells one state of a file from another: how long it is and when it
/// was last written. Stamps are equal when those are. A file written again
/// within the clock of its disk (100 nanoseconds on NTFS, two seconds on FAT)
/// and as long as before looks the same.
#[derive(Debug, Clone, Copy)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    /// The SHA-256 of what is in it, when it was read or written here. It
    /// tells a file that was only given another time, as a program that
    /// copies files to a server does it, from one with other content.
    content: Option<[u8; 32]>,
}

impl PartialEq for Stamp {
    fn eq(&self, other: &Self) -> bool {
        (self.len, self.modified) == (other.len, other.modified)
    }
}

impl Eq for Stamp {}

/// What came of looking at a file again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// It is as it was, or has gone.
    Same,
    /// It holds what it did, with another time.
    Touched(Stamp),
    /// Somebody has written it, or it cannot be told that nobody has.
    Changed(Stamp),
}

impl Stamp {
    /// The file's, or `None` when it is not there or cannot be asked.
    pub fn of(path: &Path) -> Option<Self> {
        let file = std::fs::metadata(path).ok()?;
        Some(Self {
            len: file.len(),
            modified: file.modified().ok(),
            content: None,
        })
    }

    /// The same, once the file was found to hold `bytes`.
    #[must_use]
    pub fn holding(self, bytes: &[u8]) -> Self {
        let whole = self.len == bytes.len() as u64;
        Self {
            content: whole.then(|| Sha256::digest(bytes).into()),
            ..self
        }
    }

    /// The file at `path` beside what it was when `seen`. It is read only
    /// when its time alone is another.
    pub fn look(seen: Option<Self>, path: &Path) -> Look {
        let Some(now) = Self::of(path) else {
            return Look::Same;
        };
        let Some(seen) = seen else {
            return Look::Changed(now);
        };
        if seen == now {
            return Look::Same;
        }
        if seen.content.is_some() && seen.len == now.len && digest_of(path) == seen.content {
            let content = seen.content;
            return Look::Touched(Self { content, ..now });
        }
        Look::Changed(now)
    }

    /// As a line of text, for [`Self::from_line`].
    pub fn to_line(self) -> String {
        let since = self
            .modified
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        let mut line = match since {
            Some(at) => format!("{} {} {}", self.len, at.as_secs(), at.subsec_nanos()),
            None => format!("{} - -", self.len),
        };
        if let Some(content) = self.content {
            line.push(' ');
            for byte in content {
                let _ = write!(line, "{byte:02x}");
            }
        }
        line
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        let len = parts.next()?.parse().ok()?;
        let modified = match (parts.next(), parts.next()) {
            (Some("-"), _) | (None, _) => None,
            (Some(secs), Some(nanos)) => {
                let nanos = nanos.parse().ok().filter(|n| *n < 1_000_000_000)?;
                let since = Duration::new(secs.parse().ok()?, nanos);
                Some(UNIX_EPOCH.checked_add(since)?)
            }
            (Some(_), None) => return None,
        };
        let content = parts.next().and_then(from_hex);
        Some(Self {
            len,
            modified,
            content,
        })
    }
}

fn from_hex(text: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    let digits = text.as_bytes().as_chunks::<2>();
    if digits.0.len() != bytes.len() || !digits.1.is_empty() {
        return None;
    }
    for (to, pair) in bytes.iter_mut().zip(digits.0) {
        *to = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(bytes)
}

fn digest_of(path: &Path) -> Option<[u8; 32]> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut sum = Sha256::new();
    let mut part = vec![0; 1 << 16];
    loop {
        match file.read(&mut part) {
            Ok(0) => return Some(sum.finalize().into()),
            Ok(n) => sum.update(&part[..n]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

/// What a file is to be for a new one to take its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected {
    Anything,
    /// This one, or none that is known of. One that has gone does not
    /// matter: nothing is written over.
    Seen(Option<Stamp>),
}

/// What became of a file that was to be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Written {
    Done {
        /// The file as it was written.
        stamp: Option<Stamp>,
        /// Whether what the file before had besides its content is the new
        /// one's: its access rights, named streams, attributes and the time
        /// it was made. Without them the new file has those of its folder.
        kept: bool,
    },
    /// Nothing was: the file there is another than the one expected, and
    /// this is it.
    Changed(Stamp),
}

/// Writes `bytes` to a temporary file beside `path` and puts it in its
/// place, so `path` is either untouched or complete. A file that is not the
/// one `expected` by the time the new one is ready is left alone. A symbolic
/// link stays one: the file it leads to is replaced. `release` is called when
/// all is ready, for whoever keeps the file open to let go of it.
pub(crate) fn replace(
    path: &Path,
    bytes: &[u8],
    expected: Expected,
    release: impl FnOnce(),
) -> Result<Written, Error> {
    let real = real_path(path);
    let dir = match real.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let mut temp = beside(dir)?;
    temp.write_all(bytes)?;
    // On the disk before it takes the other's place: the names may be there
    // sooner than what is in the files, and a computer that loses its power
    // between the two would have neither. A server says only now that it has
    // no room.
    match temp.as_file().sync_all() {
        Err(e) if !matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => {
            return Err(e.into());
        }
        _ => {}
    }
    release();
    if let Expected::Seen(seen) = expected
        && let Look::Changed(now) = Stamp::look(seen, &real)
    {
        return Ok(Written::Changed(now));
    }
    let kept = put_in_place(temp.into_temp_path(), &real)?;
    // One that is not as long is not the one just written. When a server
    // does not say its time, what is in it still tells it from another.
    let written = Stamp {
        len: bytes.len() as u64,
        modified: Stamp::of(&real).and_then(|now| now.modified),
        content: None,
    };
    let stamp = Some(written.holding(bytes));
    Ok(Written::Done { stamp, kept })
}

/// The file a path leads to, whole, so that Windows takes a long one. Of one
/// that is not there yet, its folder's.
fn real_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path)
        .ok()
        .or_else(|| {
            let dir = path.parent().filter(|dir| !dir.as_os_str().is_empty())?;
            Some(std::fs::canonicalize(dir).ok()?.join(path.file_name()?))
        })
        .unwrap_or_else(|| path.to_path_buf())
}

fn beside(dir: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix(".zcel-")
        .suffix(".tmp")
        .tempfile_in(dir)
}

/// Has Windows exchange the files, as Excel does, which keeps the access
/// rights, streams, attributes and creation time of the one replaced. A
/// disk that cannot do that gets the new file under the old one's name.
#[cfg(windows)]
fn put_in_place(temp: tempfile::TempPath, path: &Path) -> Result<bool, Error> {
    exchange_or_rename(temp, path, |to, from, old| {
        winsafe::ReplaceFile(to, from, Some(old), winsafe::co::REPLACEFILE::default())
            .map_err(|e| e.raw())
    })
}

/// [`put_in_place`] by `replace_file`, which is given the file to replace,
/// the new one and the name the old one gets, and gives Windows's error.
#[cfg(windows)]
fn exchange_or_rename(
    temp: tempfile::TempPath,
    path: &Path,
    replace_file: impl Fn(&str, &str, &str) -> Result<(), u32>,
) -> Result<bool, Error> {
    if !path.exists() {
        temp.persist(path).map_err(|e| Error::Io(e.error))?;
        return Ok(true);
    }
    let exchanged = exchange(&temp, path, replace_file);
    if let Exchanged::Done = exchanged {
        // It has gone under the other name, so there is nothing to remove.
        let _ = temp.keep();
        return Ok(true);
    }
    let renamed = temp.persist(path);
    if let Exchanged::Aside(old) = &exchanged {
        match &renamed {
            Ok(()) => remove(old),
            // The one state with no file under its name. It is said where
            // the one there was has gone.
            Err(e) => {
                return Err(Error::Io(std::io::Error::other(format!(
                    "{}. If {} is gone, the file as it was before is {}",
                    e.error,
                    path.display(),
                    old.display()
                ))));
            }
        }
    }
    renamed.map_err(|e| Error::Io(e.error))?;
    Ok(matches!(exchanged, Exchanged::NotKnown))
}

#[cfg(windows)]
#[derive(Debug)]
enum Exchanged {
    Done,
    /// The file is what it was.
    Failed,
    /// The disk knows no such thing, and so no rights to lose either.
    NotKnown,
    /// It has another name, this one, and could not be given its own back.
    Aside(PathBuf),
}

/// How often what another program is in the way of is tried, and how long
/// after each other: one that looks at every file written (a virus scanner,
/// an index, a program that copies files to a server) is done in a moment.
#[cfg(windows)]
const TRIES: u32 = 12;
#[cfg(windows)]
const BETWEEN: Duration = Duration::from_millis(50);

/// Puts the file at `new` in place of the one at `path`.
#[cfg(windows)]
fn exchange(
    new: &Path,
    path: &Path,
    replace_file: impl Fn(&str, &str, &str) -> Result<(), u32>,
) -> Exchanged {
    const INVALID_FUNCTION: u32 = 1;
    const ACCESS_DENIED: u32 = 5;
    const SHARING_VIOLATION: u32 = 32;
    const LOCK_VIOLATION: u32 = 33;
    const NOT_SUPPORTED: u32 = 50;
    const UNABLE_TO_REMOVE_REPLACED: u32 = 1175;
    const UNABLE_TO_MOVE_REPLACEMENT: u32 = 1176;
    const UNABLE_TO_MOVE_REPLACEMENT_2: u32 = 1177;
    let Some(dir) = path.parent() else {
        return Exchanged::Failed;
    };
    // Without a name for the old file, an exchange that fails half way
    // leaves none at `path`.
    // It is not one that goes by itself: it may be all there is of the file.
    let aside = beside(dir).map(tempfile::NamedTempFile::into_temp_path);
    let Some(aside) = aside.ok().and_then(|aside| aside.keep().ok()) else {
        return Exchanged::Failed;
    };
    let (Some(to), Some(from), Some(old)) = (path.to_str(), new.to_str(), aside.to_str()) else {
        remove(&aside);
        return Exchanged::Failed;
    };
    for again in (0..TRIES).rev() {
        let Err(error) = replace_file(to, from, old) else {
            remove(&aside);
            return Exchanged::Done;
        };
        // Something is at `path`: the old file, as long as the other name
        // has only what was made to have it.
        let there = path.exists();
        let moved = std::fs::metadata(&aside).is_ok_and(|m| m.len() > 0);
        if (there && moved) || (!there && !give_back(&aside, path)) {
            return Exchanged::Aside(aside);
        }
        match error {
            ACCESS_DENIED
            | SHARING_VIOLATION
            | LOCK_VIOLATION
            | UNABLE_TO_REMOVE_REPLACED
            | UNABLE_TO_MOVE_REPLACEMENT
            | UNABLE_TO_MOVE_REPLACEMENT_2
                if again > 0 =>
            {
                std::thread::sleep(BETWEEN);
            }
            INVALID_FUNCTION | NOT_SUPPORTED => {
                remove(&aside);
                return Exchanged::NotKnown;
            }
            _ => break,
        }
    }
    remove(&aside);
    Exchanged::Failed
}

/// Gives the file set aside its name again.
#[cfg(windows)]
fn give_back(aside: &Path, path: &Path) -> bool {
    (0..TRIES).any(|n| {
        if n > 0 {
            std::thread::sleep(BETWEEN);
        }
        std::fs::rename(aside, path).is_ok()
    })
}

/// Removes what is of no more use, also when another program looks at it
/// just now.
#[cfg(windows)]
fn remove(path: &Path) {
    for _ in 0..TRIES {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => std::thread::sleep(BETWEEN),
            _ => return,
        }
    }
}

/// A replaced file keeps its permissions rather than the temporary file's
/// private ones.
#[cfg(not(windows))]
fn put_in_place(temp: tempfile::TempPath, path: &Path) -> Result<bool, Error> {
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&temp, meta.permissions());
    }
    temp.persist(path).map_err(|e| Error::Io(e.error))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with(name: &str, content: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(name);
        std::fs::write(&path, content).unwrap();
        (dir, path)
    }

    fn files(dir: &tempfile::TempDir) -> usize {
        std::fs::read_dir(dir.path()).unwrap().count()
    }

    #[test]
    fn a_file_changed_since_is_left_alone() {
        let (dir, path) = folder_with("Book.xlsx", b"mine");
        let read = Stamp::of(&path);
        std::fs::write(&path, b"somebody else's").unwrap();
        let now = Stamp::of(&path).unwrap();
        let written = replace(&path, b"new", Expected::Seen(read), || ()).unwrap();
        assert_eq!(written, Written::Changed(now));
        // Nor is one that was not there when it was looked for.
        let written = replace(&path, b"new", Expected::Seen(None), || ()).unwrap();
        assert_eq!(written, Written::Changed(now));
        assert_eq!(std::fs::read(&path).unwrap(), b"somebody else's");
        // Expected as it is, it is replaced, and what is there then is what
        // the next save expects.
        let written = replace(&path, b"new", Expected::Seen(Some(now)), || ()).unwrap();
        let Written::Done { stamp, kept } = written else {
            panic!("not written");
        };
        assert!(kept);
        assert_eq!(stamp, Stamp::of(&path));
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        // One that has gone is made again.
        std::fs::remove_file(&path).unwrap();
        let written = replace(&path, b"again", Expected::Seen(stamp), || ()).unwrap();
        assert!(matches!(written, Written::Done { .. }));
        assert_eq!(std::fs::read(&path).unwrap(), b"again");
        assert_eq!(files(&dir), 1);
    }

    #[test]
    fn a_stamp_is_the_same_read_back() {
        let (_dir, path) = folder_with("Book.xlsx", b"1234");
        let stamp = Stamp::of(&path).unwrap();
        assert_eq!(Stamp::from_line(&stamp.to_line()), Some(stamp));
        let no_time = Stamp {
            modified: None,
            ..stamp
        };
        assert_eq!(Stamp::from_line(&no_time.to_line()), Some(no_time));
        for stamp in [stamp, no_time] {
            let known = stamp.holding(b"1234");
            assert!(known.content.is_some());
            let back = Stamp::from_line(&known.to_line()).unwrap();
            assert_eq!((back, back.content), (known, known.content));
        }
        // What a crash cut short, or somebody wrote, is no time.
        for line in ["12 34", "12 34 4000000000", "12 99999999999999999999 0"] {
            assert_eq!(Stamp::from_line(line), None, "{line}");
        }
        assert_eq!(Stamp::from_line("C:\\books"), None);
        assert_eq!(Stamp::of(&path.with_extension("gone")), None);
    }

    /// A program that copies files to a server may give one another time.
    #[test]
    fn a_file_given_another_time_is_the_same_file() {
        let (_dir, path) = folder_with("Book.xlsx", b"mine");
        let Written::Done { stamp, .. } =
            replace(&path, b"mine", Expected::Anything, || ()).unwrap()
        else {
            panic!("not written");
        };
        assert_eq!(Stamp::look(stamp, &path), Look::Same);
        let touch = |path: &Path| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(1_000_000_000))
                .unwrap();
        };
        touch(&path);
        let Look::Touched(now) = Stamp::look(stamp, &path) else {
            panic!("only its time is another");
        };
        assert_eq!(Stamp::look(Some(now), &path), Look::Same);
        // It still tells what is in the file.
        std::fs::write(&path, b"ours").unwrap();
        assert!(matches!(Stamp::look(Some(now), &path), Look::Changed(_)));
        std::fs::write(&path, b"mine").unwrap();
        touch(&path);
        let written = replace(&path, b"new", Expected::Seen(stamp), || ()).unwrap();
        assert!(matches!(written, Written::Done { .. }));
        // One whose content nobody knows is another.
        let unread = Stamp::of(&path);
        touch(&path);
        assert!(matches!(Stamp::look(unread, &path), Look::Changed(_)));
        assert!(matches!(Stamp::look(None, &path), Look::Changed(_)));
    }

    #[test]
    fn a_new_file_with_a_long_path_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let mut long = dir.path().to_path_buf();
        while long.as_os_str().len() < 300 {
            long.push("a folder with a long name, as some have");
        }
        std::fs::create_dir_all(&long).unwrap();
        let path = long.join("Book.xlsx");
        for bytes in [b"first".as_slice(), b"second"] {
            replace(&path, bytes, Expected::Anything, || ()).unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
    }

    /// What `ReplaceFile` is documented to leave behind with each of its
    /// errors, made here by hand.
    #[cfg(windows)]
    #[test]
    fn an_exchange_that_fails_half_way_leaves_a_whole_file() {
        let new_file = |dir: &tempfile::TempDir| {
            let mut temp = beside(dir.path()).unwrap();
            temp.write_all(b"new").unwrap();
            temp.into_temp_path()
        };
        for error in [5, 32, 1175, 1176, 1177, 1] {
            let (dir, path) = folder_with("Book.xlsx", b"old");
            let kept = exchange_or_rename(new_file(&dir), &path, |to, _, old| {
                if error == 1177 {
                    // The old file has its other name already.
                    std::fs::rename(to, old).unwrap();
                }
                Err(error)
            });
            assert_eq!(kept.unwrap(), error == 1, "{error}");
            assert_eq!(std::fs::read(&path).unwrap(), b"new", "{error}");
            assert_eq!(files(&dir), 1, "{error}");
        }
        // Tried again, it may work.
        let (dir, path) = folder_with("Book.xlsx", b"old");
        let tries = std::cell::Cell::new(0);
        let kept = exchange_or_rename(new_file(&dir), &path, |to, from, old| {
            tries.set(tries.get() + 1);
            std::fs::rename(to, old).unwrap();
            if tries.get() < 3 {
                return Err(1177);
            }
            std::fs::rename(from, to).unwrap();
            Ok(())
        });
        assert!(kept.unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(files(&dir), 1);

        // Neither file can be given the name: the old one stays, and where
        // it is is said.
        let (dir, path) = folder_with("Book.xlsx", b"old");
        let failed = exchange_or_rename(new_file(&dir), &path, |to, _, old| {
            std::fs::rename(to, old).unwrap();
            // What has the name now, by the time it is looked for.
            std::fs::create_dir(to).unwrap();
            std::fs::write(Path::new(to).join("inside"), b"").unwrap();
            Err(1177)
        });
        assert!(failed.is_err());
        let olds = std::fs::read_dir(dir.path()).unwrap().flatten();
        let olds = olds.filter(|f| std::fs::read(f.path()).is_ok_and(|b| b == b"old"));
        assert_eq!(olds.count(), 1, "the old file is still there");
    }

    /// A virus scanner or an index that has the file open for a moment.
    #[cfg(windows)]
    #[test]
    fn a_file_looked_at_for_a_moment_is_replaced_with_its_streams() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, path) = folder_with("Book.xlsx", b"old");
        let stream = dir.path().join("Book.xlsx:note");
        let streams = std::fs::write(&stream, b"kept").is_ok();
        const SHARE_READ: u32 = 1;
        let looks = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ)
            .open(&path)
            .unwrap();
        let looking = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(looks);
        });
        let written = replace(&path, b"new", Expected::Anything, || ()).unwrap();
        looking.join().unwrap();
        assert!(matches!(written, Written::Done { kept: true, .. }));
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        if streams {
            assert_eq!(std::fs::read(&stream).unwrap(), b"kept");
        }
        assert_eq!(files(&dir), 1);
    }

    /// Excel's saves keep these too.
    #[cfg(windows)]
    #[test]
    fn a_save_keeps_streams_attributes_and_the_time_a_file_was_made() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const HIDDEN: u32 = 0x2;
        const ARCHIVE: u32 = 0x20;
        const TEMPORARY: u32 = 0x100;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Book.xlsx");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .attributes(HIDDEN)
            .open(&path)
            .unwrap();
        let stream = dir.path().join("Book.xlsx:note");
        // A disk without streams has none to lose.
        let streams = std::fs::write(&stream, b"kept").is_ok();
        let made = std::fs::metadata(&path).unwrap().creation_time();
        // NTFS gives a file its predecessor's time for 15 seconds, however it
        // was replaced, so the time says little here; the others do.
        let written = replace(&path, b"new", Expected::Anything, || ()).unwrap();
        assert!(matches!(written, Written::Done { kept: true, .. }));
        let after = std::fs::metadata(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(after.creation_time(), made);
        assert_eq!(after.file_attributes() & HIDDEN, HIDDEN);
        assert_eq!(after.file_attributes() & TEMPORARY, 0);
        assert_eq!(after.file_attributes() & ARCHIVE, ARCHIVE);
        if streams {
            assert_eq!(std::fs::read(&stream).unwrap(), b"kept");
        }
        assert_eq!(files(&dir), 1);
    }

    #[test]
    fn a_save_through_a_symbolic_link_replaces_the_file_it_leads_to() {
        let (dir, path) = folder_with("Book.xlsx", b"old");
        let link = dir.path().join("Link.xlsx");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&path, &link);
        #[cfg(not(windows))]
        let linked = std::os::unix::fs::symlink(&path, &link);
        // Windows lets only some make one.
        if linked.is_err() {
            eprintln!("no symbolic link could be made: the case was not run");
            return;
        }
        replace(&link, b"new", Expected::Anything, || ()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert!(link.symlink_metadata().unwrap().is_symlink());
    }

    /// Somebody who has the file open keeps it, and nothing is left beside.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_holds_is_not_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        let (dir, path) = folder_with("Book.xlsx", b"old");
        const SHARE_READ: u32 = 1;
        let held = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(SHARE_READ)
            .open(&path)
            .unwrap();
        assert!(replace(&path, b"new", Expected::Anything, || ()).is_err());
        drop(held);
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        assert_eq!(files(&dir), 1);
    }
}
