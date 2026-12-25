//! What reading a link's path would touch, told from its text alone. A
//! path comes from whoever made the file, and on Windows merely opening
//! one that names another computer signs the person in there: the
//! computer learns their name and gets a proof of their password that can
//! be guessed at. So it has to be known before anything is opened.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf, Prefix};

/// Where a path leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    /// A drive or folder of this computer, as far as the text tells: a
    /// letter may stand for another one's folder ([`is_own_disk`]).
    Here,
    /// Another computer, by the name the path gives it.
    Computer(String),
    /// An address on the web.
    Web,
    /// It is not said which folder the file is in.
    Unknown,
    /// No file a workbook could be in: a device, a pipe, a part of a file.
    Nowhere,
}

/// Names that mean a device in every folder on Windows, with or without
/// an ending.
const DEVICES: [&str; 7] = ["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"];

fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part);
    let stem = stem.trim_end_matches(' ').to_lowercase();
    let numbered = ["com", "lpt"].iter().any(|kind| {
        stem.strip_prefix(kind).is_some_and(|n| {
            let mut chars = n.chars();
            let is_number = chars
                .next()
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'));
            is_number && chars.next().is_none()
        })
    });
    numbered || DEVICES.contains(&stem.as_str())
}

/// Whether Windows could have a file or folder of this name.
fn is_name(part: &str) -> bool {
    let odd = |c: char| c.is_control() || "<>:\"|?*".contains(c);
    !part.contains(odd) && !is_device(part)
}

/// Whether a computer could be called this, and a person read it for what
/// it is: no marks that turn the writing round or do not show.
fn is_host(name: &str) -> bool {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '$');
    name.len() <= 255 && name.chars().all(plain)
}

/// Where `path` leads, as Windows reads it: two slashes of either kind
/// name a computer.
pub fn reach(path: &str) -> Reach {
    if super::is_web(path) {
        return Reach::Web;
    }
    let slash = |c: char| matches!(c, '/' | '\\');
    if path.contains('\0') || path.len() > 32_000 {
        return Reach::Nowhere;
    }
    let mut ahead = path.chars();
    let (first, second) = (ahead.next(), ahead.next());
    if first.is_some_and(slash) && second.is_some_and(slash) {
        // `\\?\` and `\\.\` too, whose names are no computers': they lead
        // to devices, and by a longer way to other computers.
        let mut parts = path[2..].split(slash).filter(|p| !p.is_empty());
        let (Some(host), Some(share)) = (parts.next(), parts.next()) else {
            return Reach::Nowhere;
        };
        let pipe = ["pipe", "mailslot", "ipc$"];
        if matches!(host, "?" | ".")
            || path[2..].starts_with(slash)
            || pipe.iter().any(|p| share.eq_ignore_ascii_case(p))
            || !is_host(host)
            || !is_name(share)
            || !parts.all(is_name)
        {
            return Reach::Nowhere;
        }
        return Reach::Computer(host.to_owned());
    }
    if first.is_some_and(|c| c.is_ascii_alphabetic()) && second == Some(':') {
        // `C:x.xlsx` is in whichever folder of the drive was last used.
        if !path[2..].starts_with(slash) {
            return Reach::Unknown;
        }
        return if path[2..].split(slash).all(is_name) {
            Reach::Here
        } else {
            Reach::Nowhere
        };
    }
    if path.starts_with('/') {
        return match rooted(path) {
            Cow::Owned(whole) => reach(&whole),
            Cow::Borrowed(_) if cfg!(windows) => Reach::Unknown,
            Cow::Borrowed(_) => Reach::Here,
        };
    }
    // `\??\` is another way to say `\\?\`.
    if path.starts_with(r"\??\") {
        return Reach::Nowhere;
    }
    Reach::Unknown
}

/// `path` with the drive or the other computer's folder Windows takes it
/// to be on when it begins with one slash and names neither: the one this
/// program is in. That may be another computer's as well. Any other path
/// stays as it is, and so does every path elsewhere than on Windows.
pub fn rooted(path: &str) -> Cow<'_, str> {
    if !cfg!(windows) || !path.starts_with('/') {
        return path.into();
    }
    rooted_in(path, std::env::current_dir().ok().as_deref())
}

fn rooted_in<'a>(path: &'a str, folder: Option<&Path>) -> Cow<'a, str> {
    let bare = path.starts_with('/') && !path[1..].starts_with(['/', '\\']);
    let start = folder.and_then(|folder| folder.components().next());
    let Some(Component::Prefix(start)) = start.filter(|_| bare) else {
        return path.into();
    };
    match start.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            format!("{}:{path}", char::from(letter)).into()
        }
        Prefix::UNC(host, share) | Prefix::VerbatimUNC(host, share) => format!(
            r"\\{}\{}{path}",
            host.to_string_lossy(),
            share.to_string_lossy()
        )
        .into(),
        _ => path.into(),
    }
}

/// Tells whether a drive's letter stands for a disk of this computer:
/// [`is_own_disk`], or what a test says.
pub type IsDisk = fn(char) -> bool;

/// Whether the drive `letter` is a disk of this computer, and not a
/// folder of another one's mapped or substituted to a letter. Windows
/// says so without asking that computer. Of a letter that stands for
/// nothing there is nobody to ask.
#[cfg(windows)]
pub fn is_own_disk(letter: char) -> bool {
    use winsafe::co::DRIVE;
    let kind = winsafe::GetDriveType(Some(&format!("{letter}:\\")));
    [
        DRIVE::FIXED,
        DRIVE::REMOVABLE,
        DRIVE::CDROM,
        DRIVE::RAMDISK,
        DRIVE::NO_ROOT_DIR,
    ]
    .contains(&kind)
}

/// Only Windows has drives by letters.
#[cfg(not(windows))]
pub fn is_own_disk(_: char) -> bool {
    true
}

/// The letter of the drive a path is on, a capital, if it names one.
pub fn drive_of(path: &str) -> Option<char> {
    let mut ahead = path.chars();
    let letter = ahead.next().filter(char::is_ascii_alphabetic)?;
    (ahead.next() == Some(':')).then(|| letter.to_ascii_uppercase())
}

/// The most links on a disk that one path is followed through.
const MOST_LINKS: u32 = 40;

/// The other computer a path of this one ends on, where a folder or file
/// on the way is a link that leads there: one may come with the workbook,
/// in a folder somebody sent. The links are read, and not followed off the
/// computer. An empty name is of one that is not known, and `Z:` of one
/// known by the drive it is mapped to, unless `path` is on that drive.
pub fn led_away(path: &Path, is_disk: IsDisk) -> Option<String> {
    let mut left = MOST_LINKS;
    let own = drive_of(&path.to_string_lossy());
    let near = |drive: char| own == Some(drive) || is_disk(drive);
    real(path, &mut left, &near).err()
}

fn real(path: &Path, left: &mut u32, near: &dyn Fn(char) -> bool) -> Result<PathBuf, String> {
    let mut so_far = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                so_far.pop();
                continue;
            }
            Component::CurDir => continue,
            _ => so_far.push(part),
        }
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        let is_link = std::fs::symlink_metadata(&so_far).is_ok_and(|m| m.is_symlink());
        if !is_link {
            continue;
        }
        *left = left.checked_sub(1).ok_or_else(String::new)?;
        let target = std::fs::read_link(&so_far).map_err(|_| String::new())?;
        if let Some(host) = computer_of(&target.to_string_lossy(), near) {
            return Err(host);
        }
        // A whole path takes the place of what came before.
        so_far.pop();
        so_far = real(&so_far.join(target), left, near)?;
    }
    Ok(so_far)
}

/// The computer a link's target is on, if on another. `near` says which
/// drives are not.
fn computer_of(target: &str, near: &dyn Fn(char) -> bool) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let slash = |c: char| matches!(c, '/' | '\\');
    let long = [r"\\?\", r"\??\", r"\\.\"]
        .iter()
        .find_map(|start| target.strip_prefix(start));
    let rest = match long {
        Some(rest) => {
            let unc = rest
                .get(..4)
                .filter(|r| r.to_ascii_lowercase().starts_with("unc"));
            match unc.filter(|r| r.ends_with(slash)) {
                Some(_) => &rest[4..],
                None if drive_of(rest).is_some() => return mapped(rest, near),
                None if rest.to_ascii_lowercase().starts_with("volume{") => return None,
                // By the system's own names, which lead anywhere.
                None => return Some(String::new()),
            }
        }
        None => {
            let two = target.chars().take(2).filter(|c| slash(*c)).count() == 2;
            if !two {
                return mapped(target, near);
            }
            &target[2..]
        }
    };
    Some(rest.split(slash).next().unwrap_or_default().to_owned())
}

/// The drive `path` names, if it is none of this computer's.
fn mapped(path: &str, near: &dyn Fn(char) -> bool) -> Option<String> {
    let drive = drive_of(path).filter(|d| !near(*d))?;
    Some(format!("{drive}:"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_on_the_disk_that_leads_to_another_computer_is_seen() {
        if cfg!(windows) {
            for (target, host) in [
                (r"\\nas\share\x.xlsx", Some("nas")),
                (r"\\?\UNC\nas\share", Some("nas")),
                (r"\??\unc\nas\share", Some("nas")),
                (r"//nas/share", Some("nas")),
                (r"\\?\C:\a", None),
                (r"\\?\Volume{0f}\a", None),
                (r"D:\a", None),
                (r"..\a", None),
                (r"z:\a", Some("Z:")),
                (r"\\?\Z:\a", Some("Z:")),
                (r"\??\Z:\a", Some("Z:")),
                (r"\\?\GLOBALROOT\Device\Mup\nas\share", Some("")),
            ] {
                let near = |drive| drive != 'Z';
                assert_eq!(computer_of(target, &near).as_deref(), host, "{target}");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("x.xlsx");
        std::fs::write(&plain, "x").unwrap();
        assert_eq!(led_away(&plain, is_own_disk), None);
        let round = dir.path().join("none/../x.xlsx");
        assert_eq!(led_away(&round, is_own_disk), None);
        // Making a link takes a right on Windows not everybody has.
        #[cfg(windows)]
        {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            let away = dir.path().join("away.xlsx");
            // Looking for a computer that is not there takes seconds. So
            // many are named that asking for them cannot pass for a busy
            // machine.
            let asked: Vec<_> = (0..30)
                .map(|n| (dir.path().join(format!("{n}.xlsx")), format!("no-such-{n}")))
                .collect();
            if symlink_file(r"\\no-such-computer\share\x.xlsx", &away).is_err() {
                eprintln!("links on the disk not tested: no right to make one");
                return;
            }
            let folder = dir.path().join("folder");
            symlink_dir(r"\\no-such-computer\share", &folder).unwrap();
            let twice = dir.path().join("twice.xlsx");
            symlink_file("away.xlsx", &twice).unwrap();
            let started = std::time::Instant::now();
            for path in [away, folder.join("deep").join("x.xlsx"), twice] {
                assert_eq!(
                    led_away(&path, is_own_disk).as_deref(),
                    Some("no-such-computer")
                );
            }
            for (link, host) in &asked {
                symlink_file(format!(r"\\{host}\share\x.xlsx"), link).unwrap();
                assert_eq!(led_away(link, is_own_disk).as_ref(), Some(host));
            }
            assert!(started.elapsed().as_secs() < 30, "nobody was asked");
            let near = dir.path().join("near.xlsx");
            symlink_file("x.xlsx", &near).unwrap();
            assert_eq!(led_away(&near, is_own_disk), None);
            // A drive that is mapped, from another and from itself.
            let mapped = dir.path().join("mapped.xlsx");
            symlink_file(r"Q:\x.xlsx", &mapped).unwrap();
            assert_eq!(led_away(&mapped, |d| d != 'Q').as_deref(), Some("Q:"));
            assert_eq!(led_away(&mapped, |_| true), None);
        }
    }

    #[test]
    fn the_disk_the_system_is_on_is_its_own() {
        assert_eq!(drive_of(r"z:\x.xlsx"), Some('Z'));
        assert_eq!(drive_of(r"\\nas\share"), None);
        assert_eq!(drive_of("/home/x"), None);
        if cfg!(windows) {
            let system = std::env::var("SystemDrive").unwrap();
            assert!(is_own_disk(drive_of(&system).unwrap()));
        }
    }

    #[test]
    fn a_path_says_which_computer_it_leads_to() {
        for path in [
            r"\\nas\share\Budget.xlsx",
            r"//nas/share/Budget.xlsx",
            r"\/nas\share/deep\Budget.xlsx",
            r"/\nas/share/Budget.xlsx",
            r"\\nas\\share\Budget.xlsx",
        ] {
            assert_eq!(reach(path), Reach::Computer("nas".into()), "{path}");
        }
        for (path, host) in [
            (r"\\10.0.0.7\c$\x.xlsx", "10.0.0.7"),
            (
                r"\\files.example.com@SSL\dav\x.xlsx",
                "files.example.com@SSL",
            ),
            (r"\\localhost\c$\x.xlsx", "localhost"),
        ] {
            assert_eq!(reach(path), Reach::Computer(host.into()), "{path}");
        }
        for path in [r"C:\a b\x.xlsx", "d:/a/x.xlsx"] {
            assert_eq!(reach(path), Reach::Here, "{path}");
        }
        for path in ["https://example.com/x.xlsx", "HTTP://example.com/x.xlsx"] {
            assert_eq!(reach(path), Reach::Web, "{path}");
        }
        for path in ["x.xlsx", r"sub\x.xlsx", "C:x.xlsx", r"\share\x.xlsx", ""] {
            assert_eq!(reach(path), Reach::Unknown, "{path}");
        }
    }

    /// A path without a drive is on that of the folder the program is in,
    /// whichever computer has it.
    #[test]
    fn a_path_without_a_drive_is_where_the_program_is() {
        let path = "/home/x/y.xlsx";
        if !cfg!(windows) {
            assert_eq!(rooted(path), path);
            assert_eq!(reach(path), Reach::Here);
            return;
        }
        assert_eq!(reach(path), reach(&rooted(path)));
        for (folder, whole, leads) in [
            (r"C:\a", "C:/home/x/y.xlsx", Reach::Here),
            (r"\\?\Z:\", "Z:/home/x/y.xlsx", Reach::Here),
            (
                r"\\nas\share\a",
                r"\\nas\share/home/x/y.xlsx",
                Reach::Computer("nas".into()),
            ),
            (
                r"\\?\UNC\nas\share\a",
                r"\\nas\share/home/x/y.xlsx",
                Reach::Computer("nas".into()),
            ),
        ] {
            let found = rooted_in(path, Some(Path::new(folder)));
            assert_eq!(found, whole, "{folder}");
            assert_eq!(reach(&found), leads, "{folder}");
        }
        assert_eq!(reach("/a/nul.xlsx"), Reach::Nowhere);
        // Whole already, or on no drive that is known.
        for path in ["C:/x.xlsx", "//nas/share/x.xlsx", r"/\nas/share", "x.xlsx"] {
            assert_eq!(rooted_in(path, Some(Path::new(r"C:\a"))), path);
        }
        assert_eq!(rooted_in(path, None), path);
    }

    #[test]
    fn devices_pipes_and_streams_are_nowhere() {
        for path in [
            r"\\.\pipe\x.xlsx",
            r"\\?\UNC\nas\share\x.xlsx",
            r"\\?\C:\x.xlsx",
            r"\\?\GLOBALROOT\Device\Mup\nas\share\x.xlsx",
            r"\\./UNC/nas/share/x.xlsx",
            r"//?/UNC/nas/share/x.xlsx",
            r"\??\UNC\nas\share\x.xlsx",
            r"\\nas\pipe\x.xlsx",
            r"\\nas",
            r"\\\nas\share\x.xlsx",
            r"\\nas:80\share\x.xlsx",
            "\\\\nas\u{202e}moc.elpmaxe\\share\\x.xlsx",
            r"C:\CON",
            r"C:\a\nul.xlsx",
            r"C:\a\Com1 .xlsx",
            r"C:\a\lpt³.xlsx",
            r"C:\a\x.xlsx:stream.xlsx",
            r"C:\a\aux\x.xlsx",
            "C:\\a\\\u{1b}x.xlsx",
            "/home/\0.xlsx",
        ] {
            assert_eq!(reach(path), Reach::Nowhere, "{path}");
        }
        assert_eq!(
            reach(&format!(r"C:\{}.xlsx", "x".repeat(40_000))),
            Reach::Nowhere
        );
        // Names that only begin like them.
        for path in [r"C:\Console\Company.xlsx", r"C:\com10\nully.xlsx"] {
            assert_eq!(reach(path), Reach::Here, "{path}");
        }
    }
}
