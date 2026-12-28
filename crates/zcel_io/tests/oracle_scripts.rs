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

#[test]
fn every_excel_is_started_by_own_excel() {
    let starts = |name: &str, code: &str| {
        let code = code.to_lowercase();
        let ways = [
            "-comobject excel.application",
            "-comobject 'excel.application",
            "-comobject \"excel.application",
            // Another way to start one, and two to take somebody else's.
            "fromprogid(",
            "getactiveobject",
            "bindtomoniker",
        ];
        name != "own-excel.ps1" && ways.iter().any(|way| code.contains(way))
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
#[test]
fn what_takes_the_screen_asks_first() {
    let takes = |name: &str, code: &str| {
        let lower = code.to_lowercase();
        let ways = [
            "sendkeys",
            "keybd_event",
            "-alerts",
            ".dialogs(",
            ".dialogs.item(",
        ];
        let on_screen = ways.iter().any(|way| lower.contains(way));
        let asks = code.contains("Show-OwnExcel") || code.contains("Assert-OnScreen");
        on_screen && !asks && name != "own-excel.ps1"
    };
    assert_eq!(that(takes), [""; 0]);
}

/// Without its spaces, so that no way of setting it out is missed.
fn packed(code: &str) -> String {
    code.to_lowercase().split_whitespace().collect()
}

/// A hidden Excel with its alerts on asks its questions on the desktop.
/// `Show-OwnExcel -Alerts` turns them on, once it may take the screen, and
/// nothing else does.
#[test]
fn no_script_turns_the_alerts_on() {
    let on = |name: &str, code: &str| {
        let sets = packed(code)
            .split("displayalerts=")
            .skip(1)
            .any(|to| !to.starts_with("$false"));
        name != "own-excel.ps1" && sets
    };
    assert_eq!(that(on), [""; 0]);
    let shared = shared();
    assert_eq!(packed(&shared).matches("displayalerts=$true").count(), 1);
    let show = function(&shared, "Show-OwnExcel");
    let (asks, sets) = (show.find("Assert-OnScreen"), show.find("$true }"));
    assert!(asks.is_some() && asks < sets, "{show}");
}

fn shared() -> String {
    let own = |(name, code): (String, String)| (name == "own-excel.ps1").then_some(code);
    scripts().into_iter().find_map(own).unwrap()
}

/// A function of a script, to the brace that ends it.
fn function<'a>(code: &'a str, name: &str) -> &'a str {
    let from = code.find(&format!("function {name}")).expect(name);
    let to = code[from..].find("\n}").expect(name);
    &code[from..from + to]
}

/// Every Excel has a guard, which ends it when its time is up, when its
/// script has gone or when it shows a window, and is in the ledger before
/// anything is asked of it. `test-own-excel.ps1` tries that with Excel.
#[test]
fn every_excel_is_watched_and_in_the_ledger() {
    let shared = shared();
    let start = function(&shared, "Start-OwnExcel");
    let order: Vec<usize> = [
        "$Seconds = ",
        "Write-Ledger 'started'",
        "window-guard.ps1",
        "$ready.WaitOne(",
        "$x.Visible = $false",
    ]
    .iter()
    .map(|part| start.find(part).unwrap_or_else(|| panic!("no {part}")))
    .collect();
    assert!(order.is_sorted(), "{order:?}");
    assert!(function(&shared, "Stop-OwnExcel").contains("Write-Ledger 'stopped'"));
    // And no script goes without: the time may be longer or shorter, and
    // not none. The guard is nobody's else to start.
    let without = |name: &str, code: &str| {
        let none = packed(code)
            .split("start-ownexcel-seconds")
            .skip(1)
            .any(|time| time.starts_with(['0', '-']));
        let own = matches!(
            name,
            "own-excel.ps1" | "window-guard.ps1" | "test-own-excel.ps1"
        );
        none || !own && code.contains("window-guard.ps1")
    };
    assert_eq!(that(without), [""; 0]);
}

/// An Excel is shown by `Show-OwnExcel` alone, which asks first or knows
/// that it stands on a private desktop, and puts its window back.
#[test]
fn an_excel_is_shown_by_own_excel_alone() {
    let shows = |name: &str, code: &str| {
        let code = packed(code);
        let own = |start: &str| -> Vec<String> {
            let parts: Vec<&str> = code.split(start).collect();
            let before = parts[..parts.len() - 1].iter();
            before
                .filter_map(|part| part.rsplit('$').next())
                .map(|variable| format!("${}.visible=", variable.trim_start_matches("script:")))
                .collect()
        };
        let mut sets = own("=start-ownexcel");
        sets.extend(own("=start-offscreenexcel"));
        let on = |set: &String| {
            let mut to = code.split(set.as_str()).skip(1);
            to.any(|to| !to.starts_with("$false"))
        };
        name != "own-excel.ps1" && sets.iter().any(on)
    };
    assert_eq!(that(shows), [""; 0]);
}

/// The one Excel the guard lets show a window unasked is on a desktop
/// `rundesk.ps1` made, by a name nothing else gives; and the guard's
/// allowance is for that name, on a desktop that is not on the screen.
#[test]
fn a_private_desktop_is_the_only_allowance() {
    let shared = shared();
    let start = function(&shared, "Start-OwnExcel");
    assert!(
        start.contains(r"-cnotmatch '^zcelgal\d+$') { throw"),
        "{start}"
    );
    let show = packed(function(&shared, "Show-OwnExcel"));
    assert!(
        show.contains("if(-not$own.desktop){assert-onscreen}"),
        "{show}"
    );
    let all = scripts();
    let named = |wanted: &str| &all.iter().find(|(name, _)| name == wanted).unwrap().1;
    let guard = named("window-guard.ps1");
    assert!(guard.contains(r#"name == allowed && Regex.IsMatch(name, "^zcelgal[0-9]+$")"#));
    assert!(guard.contains("out input, 4, out needed) && input == 0"));
    assert!(named("rundesk.ps1").contains("$name = 'zcelgal' + $PID"));
    // One made elsewhere would be another way to show an Excel, which the
    // guard ends.
    let makes = |_: &str, code: &str| code.to_lowercase().contains("createdesktop");
    assert_eq!(that(makes), ["rundesk.ps1"]);
}

/// What `rundesk.ps1` is given for its script is read as arguments before it
/// is run as PowerShell: a `;` in it once began a second command, a file
/// Windows then asked about on the desktop of whoever was at the machine.
/// `test-rundesk.ps1` tries what it refuses.
#[test]
fn arguments_for_a_private_desktop_run_nothing() {
    let all = scripts();
    let (_, code) = all.iter().find(|(name, _)| name == "rundesk.ps1").unwrap();
    let order: Vec<usize> = [
        "Parser]::ParseInput(\"& $what $ScriptArgs\"",
        "-notin $allowed",
        "'more than one command'",
        "CreateDesktop($name",
        "::Start($cmd",
    ]
    .iter()
    .map(|part| code.find(part).unwrap_or_else(|| panic!("no {part}")))
    .collect();
    assert!(order.is_sorted(), "{order:?}");
}

/// The Excel a script starts is stopped however the script ends, and one
/// that may hold several stops whatever is left.
#[test]
fn every_excel_is_stopped_in_the_end() {
    let forgets = |name: &str, code: &str| {
        // The second starts one through the first and hands it on.
        let starts = code.matches("= Start-OwnExcel").count()
            + code.matches("= Start-OffscreenExcel").count();
        let ends: String = ["finally {", "trap {"]
            .iter()
            .flat_map(|end| code.split(end).skip(1))
            .collect();
        let all = ends.contains("Stop-AllOwnExcel");
        let one = ends.contains("Stop-OwnExcel");
        name != "own-excel.ps1" && starts > 0 && !(all || one && starts == 1)
    };
    assert_eq!(that(forgets), [""; 0]);
}
