//! What reading a link's path would touch, told from its text alone. A
//! path comes from whoever made the file, and on Windows merely opening
//! one that names another computer signs the person in there: the
//! computer learns their name and gets a proof of their password that can
//! be guessed at. So it has to be known before anything is opened.

use std::path::{Component, Path, PathBuf};

/// Where a path leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reach {
    /// A drive or folder of this computer, or one the person has mapped.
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
        return Reach::Here;
    }
    // `\??\` is another way to say `\\?\`.
    if path.starts_with(r"\??\") {
        return Reach::Nowhere;
    }
    Reach::Unknown
}

/// The most links on a disk that one path is followed through.
const MOST_LINKS: u32 = 40;

/// The other computer a path of this one ends on, where a folder or file
/// on the way is a link that leads there: one may come with the workbook,
/// in a folder somebody sent. The links are read, and not followed off the
/// computer. An empty name is of one that is not known.
pub fn led_away(path: &Path) -> Option<String> {
    let mut left = MOST_LINKS;
    real(path, &mut left).err()
}

fn real(path: &Path, left: &mut u32) -> Result<PathBuf, String> {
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
        if let Some(host) = computer_of(&target.to_string_lossy()) {
            return Err(host);
        }
        // A whole path takes the place of what came before.
        so_far.pop();
        so_far = real(&so_far.join(target), left)?;
    }
    Ok(so_far)
}

/// The computer a link's target is on, if on another.
fn computer_of(target: &str) -> Option<String> {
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
            // Else a drive or a volume of this computer.
            unc.filter(|r| r.ends_with(slash)).map(|_| &rest[4..])?
        }
        None => {
            let two = target.chars().take(2).filter(|c| slash(*c)).count() == 2;
            two.then(|| &target[2..])?
        }
    };
    Some(rest.split(slash).next().unwrap_or_default().to_owned())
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
            ] {
                assert_eq!(computer_of(target).as_deref(), host, "{target}");
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let plain = dir.path().join("x.xlsx");
        std::fs::write(&plain, "x").unwrap();
        assert_eq!(led_away(&plain), None);
        assert_eq!(led_away(&dir.path().join("none/../x.xlsx")), None);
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
                assert_eq!(led_away(&path).as_deref(), Some("no-such-computer"));
            }
            for (link, host) in &asked {
                symlink_file(format!(r"\\{host}\share\x.xlsx"), link).unwrap();
                assert_eq!(led_away(link).as_ref(), Some(host));
            }
            assert!(started.elapsed().as_secs() < 30, "nobody was asked");
            let near = dir.path().join("near.xlsx");
            symlink_file("x.xlsx", &near).unwrap();
            assert_eq!(led_away(&near), None);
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
        for path in [r"C:\a b\x.xlsx", "d:/a/x.xlsx", "/home/x/y.xlsx"] {
            assert_eq!(reach(path), Reach::Here, "{path}");
        }
        for path in ["https://example.com/x.xlsx", "HTTP://example.com/x.xlsx"] {
            assert_eq!(reach(path), Reach::Web, "{path}");
        }
        for path in ["x.xlsx", r"sub\x.xlsx", "C:x.xlsx", r"\share\x.xlsx", ""] {
            assert_eq!(reach(path), Reach::Unknown, "{path}");
        }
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
