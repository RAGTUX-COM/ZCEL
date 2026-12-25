//! Features against each other: every command of the ribbon, of its
//! menus and of the menu bar, run on books that hold what the features
//! make (tables, charts, PivotTables, slicers, shapes, form controls,
//! rules, notes), in each state a lane tested alone: sheets grouped, a
//! protected sheet, a workbook marked final, a cell being edited, the
//! page views, split and frozen panes. What each must keep is checked on
//! the bytes of a save.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use gpui::{Action, Entity, TestAppContext, VisualTestContext, px, size};
use zcel_core::{Book, CellRange, CellRef, SheetViewMode};

use super::*;
use crate::ribbon::content;
use crate::ribbon::model::{Context as Selection, Kind, Run};
use crate::state::GridState;

/// A file among zcel_io's fixtures.
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../zcel_io/tests/fixtures")
        .join(name)
}

/// A file of the test's own: the tests of a run each have a thread.
fn scratch(name: &str) -> PathBuf {
    let thread = format!("{:?}", std::thread::current().id());
    let thread: String = thread.chars().filter(char::is_ascii_digit).collect();
    let dir =
        std::env::temp_dir().join(format!("zcel-integration-{}-{thread}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// A book in a headless window, the grid with the keyboard and every
/// contextual tab shown. The window is small, to be drawn quickly: the
/// commands are run by their actions, not by a click.
fn open(cx: &mut TestAppContext, book: Book) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.bind_keys(key_bindings());
        super::draw_prompts(cx);
    });
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
    vcx.simulate_resize(size(px(800.), px(500.)));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    wb.update(vcx, |wb, cx| {
        wb.ribbon.forced = vec![
            Selection::Table,
            Selection::PivotTable,
            Selection::Chart,
            Selection::Picture,
            Selection::Shape,
            Selection::Slicer,
            Selection::Timeline,
            Selection::Sparkline,
        ];
        cx.notify();
    });
    vcx.run_until_parked();
    (wb, vcx)
}

/// A book made in zcel with one of each thing zcel makes: data, formulas,
/// formats, a table, a chart, sparklines, a rule, validation, a note, a
/// name, a second and a third sheet.
fn made_book() -> Book {
    use zcel_core::chart::ChartType;
    let mut s = GridState::new(Book::new());
    for (r, row) in [
        ["Region", "Q1", "Q2", "Total"],
        ["North", "3", "4", "=B2+C2"],
        ["South", "5", "1", "=B3+C3"],
        ["East", "2", "6", "=B4+C4"],
        ["West", "7", "8", "=B5+C5"],
    ]
    .iter()
    .enumerate()
    {
        for (c, v) in row.iter().enumerate() {
            s.set_cell(CellRef::new(r as u32, c as u32), v).unwrap();
        }
    }
    // A list apart from the table, for the data tools.
    for (r, row) in [
        ["Item", "Price", "Count"],
        ["Pen", "1.5", "10"],
        ["Ink", "4", "3"],
        ["Pad", "2.25", "7"],
    ]
    .iter()
    .enumerate()
    {
        for (c, v) in row.iter().enumerate() {
            s.set_cell(CellRef::new(10 + r as u32, c as u32), v)
                .unwrap();
        }
    }
    s.insert_table(CellRange::new(CellRef::new(0, 0), CellRef::new(4, 3)), true)
        .unwrap();
    s.select(CellRef::new(0, 0), false);
    s.select(CellRef::new(4, 2), true);
    s.insert_chart(ChartType::Column).unwrap();
    s.select_drawing(None);
    s.select(CellRef::new(1, 1), false);
    s.select(CellRef::new(4, 2), true);
    let _ = s.insert_sparklines(zcel_core::SparklineKind::Line);
    s.select(CellRef::new(11, 1), false);
    s.select(CellRef::new(13, 2), true);
    s.add_conditional_rule(
        zcel_core::conditional::Rule::Top {
            bottom: false,
            percent: false,
            rank: 2,
        },
        zcel_core::StylePatch {
            bold: Some(true),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    s.select(CellRef::new(11, 2), false);
    s.set_note("checked").unwrap();
    s.define_name("Prices", None, "=Sheet1!$B$12:$B$14")
        .unwrap();
    s.select(CellRef::new(11, 1), false);
    s.toggle_font(crate::state::FontToggle::Bold);
    s.add_sheet();
    s.set_cell(CellRef::new(0, 0), "second").unwrap();
    s.add_sheet();
    s.set_cell(CellRef::new(0, 0), "=Sheet1!D2*2").unwrap();
    let first = s.book.first_sheet();
    s.switch_sheet(first);
    s.select(CellRef::new(11, 1), false);
    s.book
}

/// The parts of the package a save of the book writes, by name, as
/// text. `source` is the file the book was read from.
fn saved(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    source: Option<&Path>,
) -> BTreeMap<String, String> {
    let out = scratch("saved.xlsx");
    wb.read_with(vcx, |wb, _| {
        zcel_io::save_as(&wb.state.book, wb.state.sheet(), &out, source).unwrap();
    });
    parts_of(&out)
}

/// The parts of the package at `path`, by name, as text, without its
/// properties.
fn parts_of(path: &Path) -> BTreeMap<String, String> {
    let mut parts = undated_parts_of(path);
    parts.retain(|name, _| !name.starts_with("docProps/"));
    parts
}

/// The parts of the package at `path`, by name, as text, without the
/// times it was made and saved: two saves of one book are then alike
/// whenever they are made.
pub(super) fn undated_parts_of(path: &Path) -> BTreeMap<String, String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut parts = BTreeMap::new();
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if name == "docProps/core.xml" {
            for time in ["created", "modified"] {
                let (open, close) = (format!("<dcterms:{time}"), format!("</dcterms:{time}>"));
                if let (Some(from), Some(to)) = (text.find(&open), text.find(&close)) {
                    text.replace_range(from..to + close.len(), "");
                }
            }
        }
        parts.insert(name, text);
    }
    parts
}

/// The parts without what a first save and a save of what was read
/// from it differ in by design: the selection, which only a file read
/// carries, and the font of the notes, which only a first save lists.
fn plain(mut parts: BTreeMap<String, String>) -> BTreeMap<String, String> {
    fn cut(text: &mut String, open: &str, close: &str) {
        while let Some(from) = text.find(open) {
            let Some(len) = text[from..].find(close) else {
                break;
            };
            text.replace_range(from..from + len + close.len(), "");
        }
    }
    for (name, text) in &mut parts {
        if name.starts_with("xl/worksheets/sheet") {
            cut(text, "<sheetViews>", "</sheetViews>");
        } else if name == "xl/styles.xml" {
            cut(text, "<fonts ", "</fonts>");
        }
    }
    parts
}

/// The parts without the sheets' views, which hold the selection a step
/// leaves: undo and redo each put their own.
fn without_views(mut parts: BTreeMap<String, String>) -> BTreeMap<String, String> {
    for (name, text) in &mut parts {
        if name.starts_with("xl/worksheets/sheet")
            && let (Some(from), Some(to)) = (text.find("<sheetViews>"), text.find("</sheetViews>"))
        {
            text.replace_range(from..to, "");
        } else if name == "xl/workbook.xml"
            && let Some(from) = text.find("<bookViews>")
            && let Some(to) = text.find("</bookViews>")
        {
            text.replace_range(from..to, "");
        }
    }
    parts
}

/// The parts of the last save ([`saved`]) read back and saved again.
fn resaved() -> BTreeMap<String, String> {
    let (file, out) = (scratch("saved.xlsx"), scratch("resaved.xlsx"));
    let book = zcel_io::load(&file).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &out, Some(&file)).unwrap();
    parts_of(&out)
}

/// What differs between two saves: the parts, and where each first
/// differs.
fn difference(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let mut out = Vec::new();
    for (name, text) in a {
        match b.get(name) {
            None => out.push(format!("{name} is gone")),
            Some(other) if other != text => {
                let at = text
                    .bytes()
                    .zip(other.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(text.len().min(other.len()));
                let from = (0..=at.saturating_sub(60))
                    .rev()
                    .find(|i| text.is_char_boundary(*i))
                    .unwrap_or(0);
                let cut = |t: &str| {
                    let end = (from + 200).min(t.len());
                    let end = (end..=t.len())
                        .find(|i| t.is_char_boundary(*i))
                        .unwrap_or(t.len());
                    let from = (0..=from.min(t.len()))
                        .rev()
                        .find(|i| t.is_char_boundary(*i))
                        .unwrap_or(0);
                    t[from..end].to_owned()
                };
                out.push(format!(
                    "{name} at {at}:\n      was  {}\n      now  {}",
                    cut(text),
                    cut(other)
                ));
            }
            _ => {}
        }
    }
    for name in b.keys() {
        if !a.contains_key(name) {
            out.push(format!("{name} is new"));
        }
    }
    out
}

/// A command and where a user finds it.
struct Command {
    place: String,
    action: Box<dyn Action>,
    /// Whether the ribbon or the menu shows it enabled.
    enabled: bool,
}

fn menu_commands(items: Vec<gpui::MenuItem>, place: &str, off: bool, out: &mut Vec<Command>) {
    for item in items {
        match item {
            gpui::MenuItem::Action {
                name,
                action,
                disabled,
                ..
            } => out.push(Command {
                place: format!("{place} > {name}"),
                action,
                enabled: !(off || disabled),
            }),
            gpui::MenuItem::Submenu(menu) => {
                let place = format!("{place} > {}", menu.name);
                menu_commands(menu.items, &place, off || menu.disabled, out);
            }
            _ => {}
        }
    }
}

/// Commands that leave the window or the app, or ask the system.
fn leaves(name: &str) -> bool {
    [
        "Quit",
        "CloseWindow",
        "NewWindow",
        "Open",
        "SaveAs",
        "Save",
        "Print",
        "Share",
        "Export",
        "OpenRecent",
        "NewWindowOnBook",
        "InsertPicture",
        "SendCopy",
        "ExportPdf",
        "NewFromTemplate",
        "OpenFolder",
        "CheckForUpdates",
        "OpenHyperlink",
        // The sweep's own.
        "Undo",
        "Redo",
    ]
    .iter()
    .any(|s| name.ends_with(&format!("::{s}")))
}

/// Every command the ribbon and the menu bar hold, as the window stands.
fn commands(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<Command> {
    let facts = wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests());
    let mut out = Vec::new();
    for tab in content::TABS {
        for group in tab.groups {
            for control in group.controls.iter().chain(group.launcher.as_ref()) {
                let state = control.state_in(&facts);
                let place = format!("{} > {}", tab.label, control.label);
                if let Run::Action(action) = control.run {
                    out.push(Command {
                        place: place.clone(),
                        action: action(&facts),
                        enabled: state.enabled,
                    });
                }
                if let Kind::Split { menu } | Kind::Dropdown { menu } | Kind::Combo { menu, .. } =
                    control.kind
                {
                    menu_commands(menu(&facts), &place, !state.enabled, &mut out);
                }
            }
        }
    }
    for menu in menus() {
        let place = format!("Menu bar > {}", menu.name);
        menu_commands(menu.items, &place, menu.disabled, &mut out);
    }
    out.retain(|c| !leaves(c.action.name()));
    out
}

/// Runs `action` as a shortcut would, from the grid.
fn run(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, action: Box<dyn Action>) {
    wb.update_in(vcx, |wb, window, cx| {
        window.focus(&wb.focus, cx);
        window.dispatch_action(action, cx);
    });
    vcx.run_until_parked();
}

/// Puts away whatever a command opened, answering a dialog with `key`
/// first. Whether a dialog stayed.
fn put_away(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, key: &str) -> bool {
    if !key.is_empty() {
        vcx.simulate_keystrokes(key);
        vcx.run_until_parked();
    }
    for _ in 0..5 {
        vcx.simulate_keystrokes("escape");
        if !wb.read_with(vcx, |wb, _| wb.is_modal()) {
            break;
        }
    }
    wb.update(vcx, |wb, cx| wb.close_menu(cx));
    vcx.run_until_parked();
    wb.read_with(vcx, |wb, _| wb.is_modal())
}

fn undo_len(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> usize {
    wb.read_with(vcx, |wb, _| wb.state.undo_len())
}

/// What a sweep found.
#[derive(Default)]
struct Found {
    /// Undo did not put the book back.
    not_restored: Vec<String>,
    /// The book changed with no undo step.
    unrecorded: Vec<String>,
    /// A dialog stayed after Escape.
    stayed: Vec<String>,
    /// A command shown disabled changed the book.
    off_but_ran: Vec<String>,
    /// It took long.
    slow: Vec<String>,
    /// It changed the book in a step undo took back: the parts of the
    /// package that were different.
    changed: Vec<String>,
    /// The file saved after it, read and saved again, is another file.
    not_reopened: Vec<String>,
    /// Done again after its undo, it did not come to the same.
    not_redone: Vec<String>,
    /// The book changed and does not say it holds something to save.
    not_said: Vec<String>,
    /// It did nothing and said why.
    refused: Vec<String>,
    ran: usize,
}

/// Which commands a sweep runs, by a part of their place or their
/// action's name: `ZCEL_SWEEP_ONLY` in the environment, for looking at
/// one.
fn only() -> Option<String> {
    std::env::var("ZCEL_SWEEP_ONLY").ok()
}

/// Commands a sweep leaves out, by a part of their place or name.
fn skip() -> Vec<String> {
    std::env::var("ZCEL_SWEEP_SKIP")
        .map(|s| s.split('|').map(str::to_owned).collect())
        .unwrap_or_default()
}

/// Runs every command, answers what it opens with `key`, undoes what it
/// did and compares a save with one from before. A long list of one
/// action (the functions, the fonts) is tried `most` times over, not
/// each time. `thorough`, it saves after a command that says it changed nothing too.
fn sweep(
    wb: &Entity<Workbook>,
    vcx: &mut VisualTestContext,
    source: Option<&Path>,
    key: &str,
    setup: &dyn Fn(&mut Workbook),
    most: usize,
    thorough: bool,
) -> Found {
    let mut found = Found::default();
    let verbose = std::env::var_os("ZCEL_SWEEP_VERBOSE").is_some();
    // Where every command starts: `ZCEL_SWEEP_AT=Sheet!B12`, and with
    // `ZCEL_SWEEP_DRAWING=1` the sheet's first drawing selected.
    let at = std::env::var("ZCEL_SWEEP_AT").unwrap_or_default();
    let drawing = std::env::var_os("ZCEL_SWEEP_DRAWING").is_some();
    let home = wb.read_with(vcx, |wb, _| {
        let (sheet, cell) = match at.rsplit_once('!') {
            Some((sheet, cell)) => (
                wb.state
                    .book
                    .sheet_by_name(sheet)
                    .unwrap_or_else(|| panic!("no sheet {sheet}")),
                cell.parse().unwrap(),
            ),
            None => (wb.state.sheet(), wb.state.active()),
        };
        (sheet, cell)
    });
    let setup = &|wb: &mut Workbook| {
        if wb.state.editor().is_none() {
            if wb.state.sheet() != home.0 {
                wb.state.ungroup_sheets();
                wb.state.switch_sheet(home.0);
            }
            wb.state.select_drawing(None);
            wb.state.select(home.1, false);
            if drawing {
                let first = wb.state.book.drawings(home.0).next().map(|d| d.id);
                wb.state.select_drawing(first);
            }
        }
        setup(wb);
    };
    wb.update(vcx, |wb, cx| {
        setup(wb);
        cx.notify();
    });
    vcx.run_until_parked();
    // A history of the test's own, which no command's undo may reach.
    if wb.read_with(vcx, |wb, _| {
        !wb.state.is_final() && wb.state.editor().is_none()
    }) {
        wb.update(vcx, |wb, _| {
            wb.state.select(CellRef::new(200, 200), false);
            for text in ["1", "2", "3", "4", "5"] {
                wb.state.type_text(text);
                assert!(wb.state.commit());
            }
        });
    }
    wb.update(vcx, |wb, cx| {
        setup(wb);
        cx.notify();
    });
    vcx.run_until_parked();
    let mut before = saved(wb, vcx, source);
    let start = wb.read_with(vcx, |wb, _| wb.state.book.clone());
    let list = commands(wb, vcx);
    let mut spent = [std::time::Duration::ZERO; 4];
    let (only, skip) = (only(), skip());
    let mut times: BTreeMap<String, usize> = BTreeMap::new();
    // `ZCEL_SWEEP_FILES=dir` keeps a save after every command that
    // changed the book, for Excel to open; `ZCEL_SWEEP_FILES=1` only
    // reads each back.
    let keep = std::env::var("ZCEL_SWEEP_FILES").ok();
    let check_files = keep.is_some();
    let keep = keep.filter(|k| k != "1").map(PathBuf::from);
    if let Some(dir) = &keep {
        std::fs::create_dir_all(dir).unwrap();
    }
    for (index, command) in list.into_iter().enumerate() {
        let name = format!("{} [{}]", command.place, command.action.name());
        if only.as_ref().is_some_and(|o| !name.contains(o.as_str()))
            || skip.iter().any(|s| name.contains(s.as_str()))
        {
            continue;
        }
        let seen = times.entry(command.action.name().to_owned()).or_default();
        *seen += 1;
        if *seen > most {
            continue;
        }
        if verbose {
            eprintln!("sweep: {name}");
        }
        let base = undo_len(wb, vcx);
        let revision = wb.update(vcx, |wb, _| {
            wb.notice = None;
            wb.state.revision()
        });
        let started = std::time::Instant::now();
        run(wb, vcx, command.action);
        if started.elapsed().as_secs_f32() > 1.5 {
            let line = format!("{name}: {:.1?}", started.elapsed());
            if verbose {
                eprintln!("SLOW {line}");
            }
            found.slow.push(line);
        }
        found.ran += 1;
        spent[0] += started.elapsed();
        let clock = std::time::Instant::now();
        if put_away(wb, vcx, key) {
            found.stayed.push(name.clone());
        }
        spent[1] += clock.elapsed();
        let (moved, said) = wb.read_with(vcx, |wb, _| {
            let said = wb.notice.as_ref().map(|n| n.text.to_string());
            (wb.state.revision() != revision, said)
        });
        let steps = undo_len(wb, vcx).saturating_sub(base);
        if let Some(said) = said.filter(|_| steps == 0) {
            if verbose {
                eprintln!("SAID {name}: {said}");
            }
            found.refused.push(format!("{name}: {said}"));
        }
        let mut done = None;
        if steps > 0 {
            let made = saved(wb, vcx, source);
            let parts: Vec<String> = difference(&before, &made)
                .iter()
                .map(|d| d.split([' ', ':']).next().unwrap_or_default().to_owned())
                .collect();
            let line = format!("{name} ({steps} steps): {}", parts.join(" "));
            if verbose {
                eprintln!("CHANGED {line}");
            }
            found.changed.push(line);
            done = Some(made);
        }
        if steps > 0 && check_files {
            let made = parts_of(&scratch("saved.xlsx"));
            // What zcel reads back from its own file saves the same.
            let again = resaved();
            let diff = difference(&plain(made), &plain(again));
            if !diff.is_empty() {
                let line = format!("{name}:\n    {}", diff.join("\n    "));
                if verbose {
                    eprintln!("REOPEN {line}");
                }
                found.not_reopened.push(line);
            }
            if let Some(dir) = &keep {
                let file: String = name
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                let file = &file[..file.len().min(90)];
                std::fs::copy(
                    scratch("saved.xlsx"),
                    dir.join(format!("{index:04}-{file}.xlsx")),
                )
                .unwrap();
            }
        }
        if steps > 0 && !command.enabled {
            found.off_but_ran.push(name.clone());
        }
        for _ in 0..steps {
            run(wb, vcx, Box::new(Undo));
        }
        let left = undo_len(wb, vcx);
        if left != base {
            found
                .not_restored
                .push(format!("{name}: {left} steps after undo, {base} before it"));
        }
        if let Some(made) = done {
            for _ in 0..steps {
                run(wb, vcx, Box::new(Redo));
            }
            let diff = difference(&without_views(made), &without_views(saved(wb, vcx, source)));
            if !diff.is_empty() {
                let line = format!("{name} ({steps} steps):\n    {}", diff.join("\n    "));
                if verbose {
                    eprintln!("REDO {line}");
                }
                found.not_redone.push(line);
            }
            for _ in 0..steps {
                run(wb, vcx, Box::new(Undo));
            }
        }
        // A command may have moved the view; the next starts where the
        // first did.
        let clock = std::time::Instant::now();
        wb.update(vcx, |wb, cx| {
            setup(wb);
            cx.notify();
        });
        vcx.run_until_parked();
        spent[2] += clock.elapsed();
        if !(thorough || moved || steps > 0) {
            continue;
        }
        let clock = std::time::Instant::now();
        let after = saved(wb, vcx, source);
        let diff = difference(&before, &after);
        spent[3] += clock.elapsed();
        if !diff.is_empty() {
            let line = format!("{name} ({steps} steps):\n    {}", diff.join("\n    "));
            if verbose {
                eprintln!(
                    "FOUND {} {line}",
                    if command.enabled { "" } else { "(disabled)" }
                );
            }
            if steps > 0 {
                found.not_restored.push(line);
            } else {
                if !command.enabled {
                    found.off_but_ran.push(name.clone());
                }
                found.unrecorded.push(line);
            }
            if !moved {
                found.not_said.push(name.clone());
            }
            // The next starts from the same book.
            wb.update(vcx, |wb, cx| {
                wb.state.book = start.clone();
                setup(wb);
                cx.notify();
            });
            vcx.run_until_parked();
            before = saved(wb, vcx, source);
        }
    }
    if verbose {
        eprintln!("running, putting away, setting up, saving: {spent:.1?}");
    }
    found
}

fn report(what: &str, found: &Found) {
    eprintln!("== {what}: {} commands ran", found.ran);
    for (title, list) in [
        ("NOT RESTORED BY UNDO", &found.not_restored),
        ("CHANGED WITHOUT AN UNDO STEP", &found.unrecorded),
        ("DIALOG STAYED", &found.stayed),
        ("DISABLED BUT RAN", &found.off_but_ran),
        ("SLOW", &found.slow),
        ("NOT THE SAME WHEN REDONE", &found.not_redone),
        ("CHANGED BUT NOT SAID TO BE", &found.not_said),
        (
            "NOT THE SAME FILE WHEN READ AND SAVED AGAIN",
            &found.not_reopened,
        ),
    ] {
        eprintln!("-- {title}: {}", list.len());
        for line in list {
            eprintln!("  {line}");
        }
    }
}

fn load(name: &str) -> (Book, PathBuf) {
    let path = fixture(name);
    (zcel_io::load(&path).unwrap().book, path)
}

/// What puts the workbook in the state called `state` before every
/// command.
fn in_state(state: &str) -> Box<dyn Fn(&mut Workbook)> {
    match state {
        "" => Box::new(|_| ()),
        "grouped" => Box::new(|wb| {
            if !wb.state.is_grouped() {
                wb.state.group_all_sheets();
            }
        }),
        "protected" => Box::new(|wb| {
            if wb.state.sheet_protection().is_none_or(|p| !p.on) {
                wb.state.protect_sheet(Default::default(), "");
            }
        }),
        "final" => Box::new(|wb| {
            if !wb.state.is_final() {
                wb.state.set_final(true);
            }
        }),
        "editing" => Box::new(|wb| {
            if wb.state.editor().is_none() {
                wb.state.type_text("=1+");
            }
        }),
        "typing" => Box::new(|wb| {
            if wb.state.editor().is_none() {
                wb.state.type_text("abc");
            }
        }),
        // B1:C2 waits to be pasted.
        "copied" => Box::new(|wb| {
            let active = wb.state.active();
            wb.state.select(CellRef::new(0, 1), false);
            wb.state.select(CellRef::new(1, 2), true);
            wb.state.copy(false);
            wb.state.select(active, false);
        }),
        "cut" => Box::new(|wb| {
            let active = wb.state.active();
            wb.state.select(CellRef::new(12, 1), false);
            wb.state.select(CellRef::new(13, 2), true);
            wb.state.copy(true);
            wb.state.select(active, false);
        }),
        "manual" => Box::new(|wb| {
            let mut calc = wb.state.book.calc_settings();
            if calc.automatic {
                calc.automatic = false;
                wb.state.set_calc_settings(calc);
            }
        }),
        "frozen" => Box::new(|wb| {
            if !wb.ribbon_facts_for_tests().frozen {
                wb.state.freeze_top_row().unwrap();
            }
        }),
        "layout" => Box::new(|wb| wb.state.set_view_mode(SheetViewMode::PageLayout)),
        "breaks" => Box::new(|wb| wb.state.set_view_mode(SheetViewMode::PageBreakPreview)),
        other => panic!("no state {other:?}"),
    }
}

/// Commands that change the document and are no step to undo, as in
/// Excel: how a sheet is shown, how it prints, when the book calculates.
const NO_STEP: &[&str] = &[
    "AddToPrintArea",
    "FitPages",
    "InsertHeaderFooter",
    "InsertPageBreak",
    "SetCalculation",
    "SetMargins",
    "SetPageOrientation",
    "SetPaper",
    "SetPrintArea",
    "ToggleFormulas",
    "ToggleGridlines",
    "ToggleHeadings",
    "TogglePrintGridlines",
    "TogglePrintHeadings",
    "ToggleRightToLeft",
    "ViewPageBreakPreview",
    "ViewPageLayout",
];

/// Those that clear the history as well, once their dialog is answered.
const CLEARS_HISTORY: &[&str] = &["DeleteSheet", "ProtectSheet", "ProtectWorkbook"];

/// Runs each command once on `book` in `state`, answering its
/// dialog with `key`, and fails on whatever [`Found`] lists that is not
/// a change in `no_step`. The commands that changed the book in a step
/// are returned.
fn check(
    cx: &mut TestAppContext,
    (book, source): (Book, Option<PathBuf>),
    state: &str,
    key: &str,
    no_step: &[&[&str]],
) -> Vec<String> {
    let (wb, vcx) = open(cx, book);
    let mut found = sweep(
        &wb,
        vcx,
        source.as_deref(),
        key,
        &*in_state(state),
        1,
        false,
    );
    let by_design = |line: &String| {
        no_step
            .iter()
            .flat_map(|list| list.iter())
            .any(|name| line.contains(&format!("[zcel::{name}]")))
    };
    found.unrecorded.retain(|line| !by_design(line));
    found.not_restored.retain(|line| !by_design(line));
    found.slow.clear();
    assert!(found.ran > 300, "only {} commands ran", found.ran);
    let wrong = [
        &found.not_restored,
        &found.unrecorded,
        &found.stayed,
        &found.off_but_ran,
        &found.not_redone,
        &found.not_said,
    ];
    if wrong.iter().any(|list| !list.is_empty()) {
        report(state, &found);
        panic!("what is listed above");
    }
    found.changed
}

#[gpui::test]
fn every_command_is_undone_whole(cx: &mut TestAppContext) {
    let no_step = [NO_STEP, CLEARS_HISTORY];
    let changed = check(cx, (made_book(), None), "", "enter", &no_step);
    assert!(changed.len() > 100, "{} changed the book", changed.len());
}

#[gpui::test]
fn every_command_on_grouped_sheets_is_undone_whole(cx: &mut TestAppContext) {
    check(
        cx,
        (made_book(), None),
        "grouped",
        "enter",
        &[NO_STEP, CLEARS_HISTORY],
    );
}

/// On a protected sheet only what Excel leaves on changes the workbook:
/// the other sheets, the panes and how the sheet prints.
#[gpui::test]
fn a_protected_sheet_is_changed_by_no_command(cx: &mut TestAppContext) {
    let changed = check(
        cx,
        (made_book(), None),
        "protected",
        "enter",
        &[NO_STEP, CLEARS_HISTORY],
    );
    for line in &changed {
        let own = ["InsertSheet", "HideSheet", "DuplicateSheet", "Freeze"];
        assert!(own.iter().any(|name| line.contains(name)), "{line}");
    }
}

/// A workbook marked as final takes only the panes.
#[gpui::test]
fn a_final_workbook_is_changed_by_no_command(cx: &mut TestAppContext) {
    let changed = check(cx, (made_book(), None), "final", "enter", &[]);
    for line in &changed {
        assert!(line.contains("::Freeze"), "{line}");
    }
}

#[gpui::test]
fn every_command_with_calculation_off_is_undone_whole(cx: &mut TestAppContext) {
    check(cx, (made_book(), None), "manual", "", &[NO_STEP]);
}

/// The exploring sweep: prints what it finds and fails on nothing, for
/// reading. `ZCEL_SWEEP_BOOK` names a fixture, `ZCEL_SWEEP_KEY` the
/// answer to dialogs, `ZCEL_SWEEP_STATE` the state.
#[gpui::test]
#[ignore = "an exploring run, read by a person"]
fn explore(cx: &mut TestAppContext) {
    let name = std::env::var("ZCEL_SWEEP_BOOK").unwrap_or_default();
    let key = std::env::var("ZCEL_SWEEP_KEY").unwrap_or_default();
    let state = std::env::var("ZCEL_SWEEP_STATE").unwrap_or_default();
    let (book, source) = if name.is_empty() {
        (made_book(), None)
    } else {
        let (book, path) = load(&name);
        (book, Some(path))
    };
    let (wb, vcx) = open(cx, book);
    let setup = in_state(&state);
    let most = std::env::var("ZCEL_SWEEP_MOST")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);
    let found = sweep(&wb, vcx, source.as_deref(), &key, &*setup, most, true);
    report(&format!("{name} {state} {key}"), &found);
}

/// Writes what the ribbon shows enabled while a cell is edited, one
/// control a line, to the file `ZCEL_SWEEP_OUT` names, to set beside
/// what Excel's ribbon says over UI Automation.
#[gpui::test]
#[ignore = "an exploring run, read by a person"]
fn explore_ribbon_while_editing(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx, made_book());
    let mut lines = Vec::new();
    for (mode, text) in [("ready", ""), ("edit", "5"), ("formula", "=1+")] {
        wb.update(vcx, |wb, cx| {
            wb.state.cancel();
            wb.state.select(CellRef::new(20, 5), false);
            if !text.is_empty() {
                wb.state.type_text(text);
            }
            cx.notify();
        });
        vcx.run_until_parked();
        let facts = wb.read_with(vcx, |wb, _| wb.ribbon_facts_for_tests());
        for tab in content::TABS {
            if tab.context.is_some() {
                continue;
            }
            for group in tab.groups {
                for control in group.controls.iter().chain(group.launcher.as_ref()) {
                    let state = control.state_in(&facts);
                    lines.push(format!(
                        "{mode}\t{}\t{}\t{}\t{}\t{}",
                        tab.label,
                        control.id,
                        state.label.unwrap_or(control.label),
                        state.enabled,
                        matches!(control.run, Run::Missing),
                    ));
                }
            }
        }
    }
    let out = std::env::var("ZCEL_SWEEP_OUT").unwrap();
    std::fs::write(out, lines.join("\n")).unwrap();
}
