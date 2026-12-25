//! Recently opened files: a short list kept in the user's configuration
//! directory and shown under File > Open Recent.

use std::path::{Path, PathBuf};

use gpui::{Action, App, Menu, MenuItem, actions};

/// Opens one of the recent files.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct OpenRecent {
    pub path: PathBuf,
}

actions!(zcel, [ClearRecent]);

const MAX_RECENT: usize = 10;

/// Where zcel keeps its own files: the platform's configuration
/// directory, under `zcel`.
#[cfg(not(test))]
pub fn config_dir() -> Option<PathBuf> {
    // `ZCEL_CONFIG_DIR` puts it elsewhere, so that a run made to check
    // something neither sees nor leaves another run's recovery copies.
    if let Some(dir) = std::env::var_os("ZCEL_CONFIG_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let home = PathBuf::from(home);
    let dir = if cfg!(target_os = "macos") {
        home.join("Library")
            .join("Application Support")
            .join("zcel")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or(home)
            .join("zcel")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("zcel")
    };
    Some(dir)
}

/// Tests open and save files as a person does, and must not touch the
/// lists, settings and recovery copies of the person running them, nor
/// those `ZCEL_CONFIG_DIR` names.
#[cfg(test)]
pub fn config_dir() -> Option<PathBuf> {
    Some(crate::test_folder::config())
}

/// The person's home folder, which holds their Documents.
#[cfg(not(test))]
pub fn home_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home))
}

/// In tests a folder of the test's own: Save As offers Documents.
#[cfg(test)]
pub fn home_dir() -> Option<PathBuf> {
    Some(crate::test_folder::home())
}

fn recent_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("recent.txt"))
}

/// The recent files, newest first.
pub fn recent_files() -> Vec<PathBuf> {
    let Some(file) = recent_file() else {
        return Vec::new();
    };
    std::fs::read_to_string(file)
        .map(|text| {
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .map(PathBuf::from)
                .take(MAX_RECENT)
                .collect()
        })
        .unwrap_or_default()
}

fn write_recent(paths: &[PathBuf]) {
    let Some(file) = recent_file() else {
        return;
    };
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text: String = paths.iter().map(|p| format!("{}\n", p.display())).collect();
    let _ = std::fs::write(file, text);
}

/// Puts `path` at the top of the list (and tells the platform, for its
/// own recent-documents menus), then refreshes every window's menus.
pub fn remember(path: &Path, cx: &mut App) {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut paths = recent_files();
    paths.retain(|p| *p != path);
    paths.insert(0, path.clone());
    paths.truncate(MAX_RECENT);
    write_recent(&paths);
    cx.add_recent_document(&path);
    super::refresh_menus(cx);
}

/// Empties the list.
pub fn clear(cx: &mut App) {
    write_recent(&[]);
    super::refresh_menus(cx);
}

/// The File > Open Recent submenu.
pub fn menu(paths: &[PathBuf]) -> MenuItem {
    let mut items: Vec<MenuItem> = paths
        .iter()
        .map(|p| {
            let name = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            MenuItem::action(name, OpenRecent { path: p.clone() })
        })
        .collect();
    if items.is_empty() {
        items.push(MenuItem::action("No Recent Files", ClearRecent));
    } else {
        items.push(MenuItem::separator());
        items.push(MenuItem::action("Clear Menu", ClearRecent));
    }
    MenuItem::submenu(Menu {
        disabled: false,
        name: "Open Recent".into(),
        items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tests_keep_out_of_the_persons_own_files() {
        let (dir, home) = (config_dir().unwrap(), home_dir().unwrap());
        for own in [&dir, &home, &crate::workbook::templates::folder().unwrap()] {
            assert!(own.starts_with(std::env::temp_dir()), "{}", own.display());
        }
        assert!(recent_file().unwrap().starts_with(&dir));
        // Each test has its own, which goes when the test's thread ends.
        let (other, there) = std::thread::spawn(|| {
            write_recent(&[PathBuf::from("Book.xlsx")]);
            assert_eq!(recent_files(), [PathBuf::from("Book.xlsx")]);
            let dir = config_dir().unwrap();
            let there = dir.exists();
            (dir, there)
        })
        .join()
        .unwrap();
        assert!(there && other != dir && !other.exists());
        assert!(dir.exists() && recent_files().is_empty());
    }
}
