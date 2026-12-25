//! The scripts under `tools/` that drive Excel keep to what
//! `tools/oracle/windows/own-excel.ps1` is there for: an Excel of their
//! own, stopped by them and no other, nothing printed, and nothing put on
//! the screen of whoever is at the machine unless they said so. No script
//! is run here: their text is read.

use std::path::{Path, PathBuf};

fn scripts() -> Vec<(String, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "ps1") {
                out.push(path);
            }
        }
    }
    let tools = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools");
    let mut paths = Vec::new();
    walk(&tools, &mut paths);
    assert!(paths.len() > 80, "{} scripts", paths.len());
    paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            // What a script does, without what it says of itself.
            let text = std::fs::read_to_string(&path).unwrap();
            let code: Vec<&str> = text
                .lines()
                .filter(|line| !line.trim_start().starts_with('#'))
                .collect();
            (name, code.join("\n"))
        })
        .collect()
}

/// The scripts for which `is` holds, by name.
fn that(is: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let all = scripts().into_iter();
    all.filter(|(name, code)| is(name, code))
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn no_script_prints() {
    let prints = |_: &str, code: &str| {
        let code = code.to_lowercase();
        code.contains(".printout") || code.contains(".printpreview")
    };
    assert_eq!(that(prints), [""; 0]);
}

/// `open-check.ps1` starts one in a job of its own, for each file.
#[test]
fn every_excel_is_started_by_own_excel() {
    let starts = |name: &str, code: &str| {
        let own = matches!(name, "own-excel.ps1" | "open-check.ps1");
        !own && code.to_lowercase().contains("-comobject excel.application")
    };
    assert_eq!(that(starts), [""; 0]);
}

/// `Stop-OwnExcel` closes the workbooks of the Excel it is given and has
/// it quit; given none, it can only end the process.
#[test]
fn the_excel_to_stop_is_named() {
    let unnamed = |name: &str, code: &str| {
        name != "own-excel.ps1"
            && code
                .split("Stop-OwnExcel")
                .skip(1)
                .any(|after| !after.trim_start_matches(' ').starts_with('$'))
    };
    assert_eq!(that(unnamed), [""; 0]);
}

/// No Excel is found by its name, which another's has too.
#[test]
fn no_process_is_stopped_by_name() {
    let by_name = |_: &str, code: &str| {
        let code = code.to_lowercase();
        [
            "stop-process -name",
            "taskkill",
            "get-process excel",
            "get-process -name",
        ]
        .iter()
        .any(|way| code.contains(way))
    };
    assert_eq!(that(by_name), [""; 0]);
}

/// Keys go to the window in front, and a hidden Excel's questions and
/// dialogs stand on the desktop: a script that sends keys, turns the
/// alerts on or shows a dialog says so first (`Show-OwnExcel`,
/// `Assert-OnScreen`), which refuses unless `ZCEL_ORACLE_ON_SCREEN` is 1.
/// `open-check.ps1` answers the questions it is there to see.
#[test]
fn what_takes_the_screen_asks_first() {
    let takes = |name: &str, code: &str| {
        let lower = code.to_lowercase();
        let ways = [
            "sendkeys",
            "keybd_event",
            "displayalerts = $true",
            ".dialogs(",
            ".dialogs.item(",
        ];
        let on_screen = ways.iter().any(|way| lower.contains(way));
        let asks = code.contains("Show-OwnExcel") || code.contains("Assert-OnScreen");
        on_screen && !asks && !matches!(name, "own-excel.ps1" | "open-check.ps1")
    };
    assert_eq!(that(takes), [""; 0]);
}
