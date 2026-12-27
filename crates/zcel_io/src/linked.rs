//! The image files pictures link to. A workbook may name any place, so only
//! files on this computer's drives are read: one on a server or on the web
//! is not asked for, as opening a workbook must not tell anybody of it. A
//! server's folder with a drive letter is on a server all the same; the
//! drive the workbook itself was opened from is not asked anything new.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::Picture;

use crate::links::{IsDisk, Reach, drive_of, led_away, reach};

/// The most a linked file may hold; a larger one is not read.
const MOST: u64 = 64 << 20;

/// The most all the linked files of a workbook may hold: it can name the
/// same few, or large ones there are on every computer, any number of
/// times.
const ROOM: u64 = 512 << 20;

/// The files one workbook's pictures link to.
pub(crate) struct Linked<'a> {
    /// The folder the workbook is in.
    folder: &'a Path,
    /// What the files still to be read may hold together.
    room: u64,
    is_disk: IsDisk,
}

impl<'a> Linked<'a> {
    pub(crate) fn new(folder: &'a Path, is_disk: IsDisk) -> Self {
        Self {
            folder,
            room: ROOM,
            is_disk,
        }
    }

    /// The image in the file `target` names, a relationship's target. One
    /// that is no whole path is looked for in the workbook's folder.
    pub(crate) fn picture(&mut self, target: &str) -> Option<Picture> {
        let path = path_of(&decoded(target), self.folder)?;
        let drive = |path: &Path| drive_of(&path.to_string_lossy());
        if let Some(letter) = drive(&path)
            && drive(self.folder) != Some(letter)
            && !(self.is_disk)(letter)
        {
            return None;
        }
        // A folder or file on the way may be a link to another computer.
        if led_away(&path, self.is_disk).is_some() {
            return None;
        }
        let most = MOST.min(self.room);
        // Before it is opened, which waits for ever on some that are no
        // files.
        let file = std::fs::metadata(&path).ok()?;
        if !file.is_file() || file.len() > most {
            return None;
        }
        let mut bytes = Vec::new();
        let file = std::fs::File::open(&path).ok()?;
        // It may grow as it is read.
        file.take(most + 1).read_to_end(&mut bytes).ok()?;
        let size = bytes.len() as u64;
        self.room = self.room.saturating_sub(size);
        if size > most {
            return None;
        }
        Picture::from_bytes(bytes, None)
    }
}

/// The path on this computer a target names, if it is on it.
fn path_of(target: &str, folder: &Path) -> Option<PathBuf> {
    let on_drive = |s: &str| {
        let b = s.as_bytes();
        b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/')
    };
    let scheme = target
        .get(..8)
        .filter(|s| s.eq_ignore_ascii_case("file:///"));
    let named = if scheme.is_some() {
        &target[8..]
    } else {
        target
    };
    // Later colons name streams and the like, not files.
    if on_drive(named) {
        // Nor is a device a file (`C:\CON`).
        let plain = cfg!(windows) && reach(named) == Reach::Here;
        return plain.then(|| PathBuf::from(named));
    }
    if scheme.is_some() {
        let plain = !cfg!(windows) && !named.starts_with(['/', '\\']);
        return plain.then(|| PathBuf::from(format!("/{named}")));
    }
    if named.is_empty() || named.starts_with(['/', '\\', '#']) || named.contains(':') {
        return None;
    }
    let named = named.replace('\\', "/");
    if cfg!(windows) && reach(&format!("C:/{named}")) != Reach::Here {
        return None;
    }
    Some(folder.join(named))
}

/// `text` with its `%20`s and the like as what they stand for.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%')
            .then(|| text.get(i + 1..i + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_on_this_computer_are_looked_for() {
        let folder = Path::new("books");
        let at = |target: &str| path_of(&decoded(target), folder);
        assert_eq!(at("a%20b.png"), Some(folder.join("a b.png")));
        assert_eq!(at("..\\media/a.png"), Some(folder.join("../media/a.png")));
        for elsewhere in [
            "http://example.com/a.png",
            "https://example.com/a.png",
            "file://server/share/a.png",
            "file:////server/share/a.png",
            "file:///\\\\server\\share\\a.png",
            "file:///%5C%5Cserver%5Cshare%5Ca.png",
            "\\\\server\\share\\a.png",
            "//server/share/a.png",
            "%2F%2Fserver/a.png",
            "\\\\?\\UNC\\server\\a.png",
            "\\\\.\\pipe\\a",
            "a.png:stream",
            "#a",
            "",
        ] {
            assert_eq!(at(elsewhere), None, "{elsewhere}");
        }
        // Devices to Windows, and files like others elsewhere.
        for device in ["nul.png", "pictures/COM1"] {
            let file = (!cfg!(windows)).then(|| folder.join(device));
            assert_eq!(at(device), file, "{device}");
        }
        let whole = at("file:///C:\\pictures\\a.png");
        let slashed = at("file:///C:/pictures/a.png");
        if cfg!(windows) {
            assert_eq!(whole, Some(PathBuf::from("C:\\pictures\\a.png")));
            assert_eq!(slashed, Some(PathBuf::from("C:/pictures/a.png")));
        } else {
            assert_eq!(whole, None);
            assert_eq!(at("file:///home/a.png"), Some(PathBuf::from("/home/a.png")));
        }
    }

    #[test]
    fn all_a_workbook_links_to_is_limited_together() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = Vec::new();
        let image = image::RgbaImage::new(3, 3);
        image
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(dir.path().join("a.png"), &png).unwrap();
        let size = png.len() as u64;
        let mut linked = Linked::new(dir.path(), crate::links::is_own_disk);
        linked.room = 2 * size + 1;
        let mut read = |target: &str| linked.picture(target).is_some();
        assert!(read("a.png"));
        assert!(read("./a.png"), "the same by another name");
        assert!(!read("././a.png"));
        assert!(!read("."), "a folder");
        assert_eq!(linked.room, 1);
    }

    /// The folder of a test stands for one on a server: what tells is what
    /// its drive is said to be.
    #[cfg(windows)]
    #[test]
    fn a_drive_that_is_none_of_this_computers_is_a_server() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        image::RgbaImage::new(3, 3).save(&file).unwrap();
        let target = format!("file:///{}", file.display());
        let read = |target: &str, folder: &Path, is_disk: IsDisk| {
            Linked::new(folder, is_disk).picture(target).is_some()
        };
        // From a workbook elsewhere.
        assert_ne!(drive_of(&target[8..]), Some('Q'));
        let elsewhere = Path::new(r"Q:\books");
        assert!(read(&target, elsewhere, |_| true));
        assert!(!read(&target, elsewhere, |_| false));
        // From one opened from that drive, by either way of naming it.
        assert!(read(&target, dir.path(), |_| false));
        assert!(read("a.png", dir.path(), |_| false));
        assert!(read(&target.to_lowercase(), dir.path(), |_| false));
    }
}
