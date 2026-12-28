//! A workbook's file on the disk: how one state of it is told from another,
//! so that a save knows when somebody else has written it, and how a new
//! one takes its place.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::Error;

/// What tells one state of a file from another without reading it: how long
/// it is and when it was last written. A file written again within the clock
/// of its disk (100 nanoseconds on NTFS, two seconds on FAT) and as long as
/// before looks the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    /// The file's, or `None` when it is not there or cannot be asked.
    pub fn of(path: &Path) -> Option<Self> {
        let file = std::fs::metadata(path).ok()?;
        Some(Self {
            len: file.len(),
            modified: file.modified().ok(),
        })
    }

    /// As a line of text, for [`Self::from_line`].
    pub fn to_line(self) -> String {
        let since = self
            .modified
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        match since {
            Some(at) => format!("{} {} {}", self.len, at.as_secs(), at.subsec_nanos()),
            None => self.len.to_string(),
        }
    }

    pub fn from_line(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        let len = parts.next()?.parse().ok()?;
        let modified = match (parts.next(), parts.next()) {
            (Some(secs), Some(nanos)) => {
                let since = Duration::new(secs.parse().ok()?, nanos.parse().ok()?);
                Some(UNIX_EPOCH.checked_add(since)?)
            }
            _ => None,
        };
        Some(Self { len, modified })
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
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = match real.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let mut temp = beside(dir)?;
    temp.write_all(bytes)?;
    temp.flush()?;
    release();
    if let (Expected::Seen(seen), Some(now)) = (expected, Stamp::of(&real))
        && seen != Some(now)
    {
        return Ok(Written::Changed(now));
    }
    let kept = put_in_place(temp.into_temp_path(), &real)?;
    // One that is not as long is not the one just written.
    let stamp = Stamp::of(&real).map(|now| Stamp {
        len: bytes.len() as u64,
        ..now
    });
    Ok(Written::Done { stamp, kept })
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
    if !path.exists() {
        temp.persist(path).map_err(|e| Error::Io(e.error))?;
        return Ok(true);
    }
    let exchanged = exchange(&temp, path);
    if exchanged == Exchanged::Done {
        // It has gone under the other name, so there is nothing to remove.
        let _ = temp.keep();
        return Ok(true);
    }
    temp.persist(path).map_err(|e| Error::Io(e.error))?;
    Ok(exchanged == Exchanged::NotKnown)
}

#[cfg(windows)]
#[derive(Debug, PartialEq, Eq)]
enum Exchanged {
    Done,
    Failed,
    /// The disk knows no such thing, and so no rights to lose either.
    NotKnown,
}

/// Puts the file at `new` in place of the one at `path`, which is what it was
/// when that fails.
#[cfg(windows)]
fn exchange(new: &Path, path: &Path) -> Exchanged {
    const INVALID_FUNCTION: u32 = 1;
    const NOT_SUPPORTED: u32 = 50;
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
        let _ = std::fs::remove_file(&aside);
        return Exchanged::Failed;
    };
    let done = winsafe::ReplaceFile(to, from, Some(old), winsafe::co::REPLACEFILE::default());
    if done.is_err() && !path.exists() {
        let _ = std::fs::rename(&aside, path);
        return Exchanged::Failed;
    }
    let _ = std::fs::remove_file(&aside);
    match done.map_err(|e| e.raw()) {
        Ok(()) => Exchanged::Done,
        Err(INVALID_FUNCTION | NOT_SUPPORTED) => Exchanged::NotKnown,
        Err(_) => Exchanged::Failed,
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
        assert_eq!(Stamp::from_line("C:\\books"), None);
        assert_eq!(Stamp::of(&path.with_extension("gone")), None);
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
