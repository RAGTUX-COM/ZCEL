//! The image files pictures link to. A workbook may name any place, so only
//! files on this computer's drives are read: one on a server or on the web
//! is not asked for, as opening a workbook must not tell anybody of it.

use std::path::{Path, PathBuf};

use zcel_core::Picture;

/// The most a linked file may hold; a larger one is not read.
const MOST: u64 = 64 << 20;

/// The image in the file `target` names, a relationship's target. One that
/// is no whole path is looked for in `folder`, the workbook's.
pub(crate) fn picture(target: &str, folder: Option<&Path>) -> Option<Picture> {
    let path = path_of(&decoded(target), folder)?;
    let file = std::fs::metadata(&path).ok()?;
    if !file.is_file() || file.len() > MOST {
        return None;
    }
    Picture::from_bytes(std::fs::read(&path).ok()?, None)
}

/// The path on this computer a target names, if it is on it.
fn path_of(target: &str, folder: Option<&Path>) -> Option<PathBuf> {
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
        let plain = cfg!(windows) && !named[2..].contains(':');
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
    Some(folder?.join(named))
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
        let at = |target: &str| path_of(&decoded(target), Some(folder));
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
}
