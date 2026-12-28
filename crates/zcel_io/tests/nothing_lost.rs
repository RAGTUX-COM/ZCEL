//! Looks for losses by machine: each fixture Excel wrote is loaded, saved
//! into its package as it is and after commands that rebuild what a book
//! holds, and every kind of element and attribute that went away is an
//! error unless `KNOWN` explains it. What cells hold and look like is
//! compared in the book read again, since a stylesheet is written anew.
//!
//! `NOTHING_LOST=all` takes every fixture through every step. Without it
//! one in ten of the hundreds with a PivotTable is taken, which differ
//! little, and each file is saved as it is and after one of the commands,
//! by turns. Run it in full after a change to what is saved.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use zcel_core::{Axis, Book, LineEdit, SortKey};
use zcel_io::SaveOptions;

#[path = "support/kept.rs"]
mod kept;

/// What is done to a book between its loading and its saving.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Nothing,
    /// A row and a column are put before the second ones of every sheet,
    /// every sheet is sorted by its first column, copied and renamed, and
    /// all of it is undone.
    Undone,
    /// A row and a column are put before the second ones of every sheet,
    /// which is undone and done again.
    Insert,
    /// Row 400 and column 60, past what most sheets hold, are deleted.
    Delete,
    /// Every sheet is copied.
    Copy,
    /// Every sheet is sorted by its first column and renamed.
    Sorted,
}

const ALWAYS: &[Step] = &[
    Step::Nothing,
    Step::Undone,
    Step::Insert,
    Step::Delete,
    Step::Copy,
    Step::Sorted,
];
const REBUILT: &[Step] = &[Step::Insert, Step::Delete, Step::Copy, Step::Sorted];
const SORTED: &[Step] = &[Step::Sorted];
const COPY: &[Step] = &[Step::Copy];

/// What goes away in a save and why that is no loss, or where it is said
/// to be one: the steps, a part of the fact's name, and the reason.
const KNOWN: &[(&[Step], &str, &str)] = &[
    (
        ALWAYS,
        "xl/calcChain.xml",
        "Excel rebuilds it (limitations.md)",
    ),
    (
        ALWAYS,
        "xl/metadata.xml ",
        "says more of an error value; the error stays",
    ),
    (
        ALWAYS,
        "rPr/color@indexed",
        "written as RGB (limitations.md)",
    ),
    (
        ALWAYS,
        "phoneticPr@fontId",
        "the font is the first (limitations.md)",
    ),
    (ALWAYS, "row/c@ph", "phonetic guides' flag (limitations.md)"),
    (ALWAYS, "@uid", "an id for coauthoring, given anew by Excel"),
    (ALWAYS, "@dyDescent", "Excel works it out from the font"),
    (ALWAYS, "@thickBot", "Excel works it out from the borders"),
    (ALWAYS, "@thickTop", "Excel works it out from the borders"),
    (ALWAYS, "row@spans", "a hint to readers"),
    (
        ALWAYS,
        "sheetData/row",
        "a cell or row with nothing of its own, or shared differently",
    ),
    (
        ALWAYS,
        "worksheet/cols/col",
        "columns alike share an element",
    ),
    (
        ALWAYS,
        "worksheet/conditionalFormatting",
        "rules over the same cells share an element",
    ),
    (
        ALWAYS,
        "/conditionalFormattings/",
        "written in the older form, which says as much",
    ),
    (
        ALWAYS,
        "worksheet/extLst",
        "written in the older form, which says as much",
    ),
    (
        ALWAYS,
        "filterColumn/extLst",
        "groups of dates, written in the older form",
    ),
    (ALWAYS, "hyperlink@display", "nothing shows it"),
    (ALWAYS, "pageSetup@orientation=portrait", "the default"),
    (ALWAYS, "pageSetup@paperSize", "0, which is no paper"),
    (ALWAYS, "pageMargins@", "the same number, spelled shorter"),
    (
        ALWAYS,
        "sheetFormatPr@defaultRowHeight",
        "0, which is written as the font's",
    ),
    (
        ALWAYS,
        "pane@state=frozenSplit",
        "frozen; what was split before is not kept",
    ),
    (
        ALWAYS,
        "sheetView/pivotSelection",
        "which part of a PivotTable was selected",
    ),
    (
        ALWAYS,
        "sheetView/selection",
        "selections in panes other than the active one",
    ),
    (
        ALWAYS,
        "sheetView@topLeftCell",
        "rows frozen out of sight (limitations.md)",
    ),
    (
        ALWAYS,
        "@totalsRowFunction=sum",
        "the cell sums other cells, which is a custom total",
    ),
    (
        REBUILT,
        "xl/comments#.xml",
        "notes are written anew, their text and look the same",
    ),
    (
        REBUILT,
        "vmlDrawing#.vml",
        "drawings of notes and controls are written anew",
    ),
    (
        REBUILT,
        "xl/charts/chart#.xml",
        "values cached for a PivotChart (limitations.md), or a heading sorted among them",
    ),
    (
        SORTED,
        "tableColumn@totalsRowFunction",
        "the totals row was sorted along, which no command does",
    ),
    (REBUILT, "@dataDxfId", "Excel puts it back from the cells"),
    (
        COPY,
        "workbookView@activeTab",
        "the copies move the sheets along",
    ),
    (
        COPY,
        "xl/drawings/drawing#.xml",
        "slicers stay behind (limitations.md)",
    ),
    (
        COPY,
        "xl/tables/table#.xml table@",
        "the first copy's id is its own",
    ),
    (
        COPY,
        "worksheet@Ignorable",
        "names a namespace no longer used",
    ),
    (
        COPY,
        "worksheet/drawing",
        "slicers stay behind (limitations.md)",
    ),
    (
        COPY,
        "worksheet/controls",
        "ActiveX controls stay behind (limitations.md)",
    ),
    (
        COPY,
        "/control/controlPr@autoFill",
        "the default for a control written anew",
    ),
    (
        COPY,
        "worksheet/cellWatches",
        "Excel's copies are not watched either",
    ),
    (
        COPY,
        "customSheetView/pageSetup@id",
        "the printer's own settings stay behind (limitations.md)",
    ),
    (
        COPY,
        "worksheet/pageSetup",
        "the printer's own settings stay behind (limitations.md)",
    ),
    (
        COPY,
        "worksheet/phoneticPr",
        "phonetic guides (limitations.md)",
    ),
    (
        COPY,
        "worksheet/sheetCalcPr",
        "asks for a calculation, which the original's does",
    ),
    (
        COPY,
        "worksheet/sheetPr",
        "the name of the sheet's macros, which is its own",
    ),
    (
        COPY,
        "sheetView@colorId",
        "the colour of the gridlines (limitations.md)",
    ),
    (
        COPY,
        "sheetView@defaultGridColor",
        "the colour of the gridlines (limitations.md)",
    ),
    (COPY, "sheetView@tabSelected", "one sheet is selected"),
    (
        COPY,
        "worksheet/dataConsolidate",
        "ranges in other workbooks stay behind (limitations.md)",
    ),
    (
        COPY,
        "table/tableColumns/tableColumn@queryTableFieldId",
        "a table's query stays behind (limitations.md)",
    ),
    (
        COPY,
        "table/tableColumns/tableColumn@uniqueName",
        "a table's query stays behind (limitations.md)",
    ),
];

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn fixtures(all: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let package = path.extension().is_some_and(|e| e == "xlsx" || e == "xlsm");
            if path.is_dir() {
                folders.push(path);
            } else if package && name(&path) != "views-src.xlsx" {
                // That one is a library's, which spells out every default.
                files.push(path);
            }
        }
    }
    files.sort();
    let mut pivots = 0;
    files.retain(|p| {
        let pivot = name(p).contains("pivot-");
        pivots += usize::from(pivot);
        all || !pivot || pivots % 10 == 0
    });
    files
}

/// Puts a row and a column before the second ones of every sheet; what is
/// returned undoes it.
fn insert(book: &mut Book) -> impl FnOnce(&mut Book) + use<> {
    let mut undo = Vec::new();
    for s in book.sheet_ids() {
        for axis in [Axis::Rows, Axis::Cols] {
            undo.extend(book.edit_lines(s, LineEdit::insert(axis, 1, 1)));
        }
    }
    |book| {
        for undo in undo.into_iter().rev() {
            book.undo_lines(undo);
        }
    }
}

fn take(book: &mut Book, step: Step) {
    match step {
        Step::Nothing => {}
        Step::Insert => {
            let undo = insert(book);
            undo(book);
            drop(insert(book));
        }
        Step::Delete => {
            for s in book.sheet_ids() {
                for (axis, at) in [(Axis::Rows, 399), (Axis::Cols, 59)] {
                    let _ = book.edit_lines(s, LineEdit::delete(axis, at, 1));
                }
            }
        }
        Step::Undone => {
            let undo = insert(book);
            undo(book);
            for s in book.sheet_ids() {
                if let Some(used) = book.used_range(s)
                    && let Ok(undo) = book.sort(s, used, &[SortKey::descending(used.start.col)])
                {
                    book.undo_sort(undo);
                }
                if let Ok(copy) = book.duplicate_sheet(s) {
                    book.remove_sheet(copy).unwrap();
                }
                let was = book.sheet_name(s).to_owned();
                if book.rename_sheet(s, "Another name").is_ok() {
                    book.rename_sheet(s, &was).unwrap();
                }
            }
        }
        Step::Sorted => {
            for (n, s) in book.sheet_ids().into_iter().enumerate() {
                if let Some(used) = book.used_range(s) {
                    let _ = book.sort(s, used, &[SortKey::descending(used.start.col)]);
                }
                let _ = book.rename_sheet(s, &format!("Another name {n}"));
            }
        }
        Step::Copy => {
            for s in book.sheet_ids() {
                let _ = book.duplicate_sheet(s);
            }
        }
    }
}

/// What the cells of a book hold and look like.
fn cells(book: &Book) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for s in book.sheet_ids() {
        let Some(used) = book.used_range(s) else {
            continue;
        };
        for (at, input) in book.inputs_in(s, used) {
            let format = book.format_at(s, at).map(|f| f.code().to_owned());
            let look = format!("{input:?} {format:?} {:?}", book.style_at(s, at));
            // A text without a colour is written in the theme's for text.
            let look = look.replace("Some(Color { rgb: 0, theme: Some((1, 0)) })", "None");
            out.insert(format!("{}!{at}", book.sheet_name(s)), look);
        }
    }
    out
}

/// What `path` loses when it is saved after `step`.
fn lost(path: &Path, source: &[u8], book: &Book, step: Step, dir: &Path) -> Vec<String> {
    let mut book = book.clone();
    take(&mut book, step);
    let out = dir.join(format!("{:?}-{}", std::thread::current().id(), name(path)));
    let first = book.first_sheet();
    if let Err(e) = zcel_io::save_from(&book, first, &out, source, SaveOptions::default()) {
        return vec![format!("not saved: {e}")];
    }
    let mut lost = Vec::new();
    if matches!(step, Step::Nothing | Step::Undone) {
        let again = cells(&zcel_io::load(&out).unwrap().book);
        for (at, was) in cells(&book) {
            let now = again.get(&at);
            if now != Some(&was) {
                lost.push(format!("cell {at}: {was} is now {now:?}"));
            }
        }
    }
    let before = kept::facts(source);
    let after = kept::facts(&std::fs::read(&out).unwrap());
    let _ = std::fs::remove_file(&out);
    for (fact, n) in before {
        // The formats a book uses are compared above; others go.
        if fact.starts_with("xl/styles.xml ") {
            continue;
        }
        let m = after.get(&fact).copied().unwrap_or(0);
        // Texts are listed once however many cells hold them.
        let once =
            fact.starts_with("xl/sharedStrings.xml ") || fact.starts_with("xl/metadata.xml ");
        // A copy has all that its original has.
        let of_sheet = [
            "xl/worksheets/",
            "xl/drawings/",
            "xl/charts/",
            "xl/tables/",
            "xl/comments",
        ];
        let copied = step == Step::Copy && of_sheet.iter().any(|p| fact.starts_with(p));
        let n = if copied { 2 * n } else { n };
        if m < n && !(once && m > 0) {
            lost.push(format!("{fact}: {n} before, {m} after"));
        }
    }
    lost
}

#[test]
fn saving_loses_nothing_unexplained() {
    let every = std::env::var("NOTHING_LOST").is_ok_and(|v| v == "all");
    let files = fixtures(every);
    let dir = tempfile::tempdir().unwrap();
    let found: Mutex<BTreeMap<String, Vec<String>>> = Mutex::default();
    let explained: Mutex<BTreeSet<usize>> = Mutex::default();
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(|| {
                loop {
                    let turn = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(turn) else {
                        break;
                    };
                    let source = std::fs::read(path).unwrap();
                    // An encrypted file is no package, and what a damaged
                    // one loses `damaged_parts.rs` checks.
                    let Ok(loaded) = zcel_io::load(path) else {
                        continue;
                    };
                    if !source.starts_with(b"PK") {
                        continue;
                    }
                    for (i, step) in ALWAYS.iter().enumerate() {
                        if !every && i > 0 && i - 1 != turn % (ALWAYS.len() - 1) {
                            continue;
                        }
                        for loss in lost(path, &source, &loaded.book, *step, dir.path()) {
                            let known = KNOWN
                                .iter()
                                .position(|(on, what, _)| on.contains(step) && loss.contains(what));
                            match known {
                                Some(i) => {
                                    explained.lock().unwrap().insert(i);
                                }
                                None => {
                                    let mut found = found.lock().unwrap();
                                    let files = found.entry(format!("{step:?} {loss}"));
                                    files.or_default().push(name(path));
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    let list: Vec<String> = found
        .iter()
        .map(|(loss, files)| format!("{loss} ({}, {} files)", files[0], files.len()))
        .collect();
    assert!(list.is_empty(), "lost in a save:\n{}", list.join("\n"));
    if every {
        let explained = explained.into_inner().unwrap();
        let idle = (0..KNOWN.len()).filter(|i| !explained.contains(i));
        let idle: Vec<&str> = idle.map(|i| KNOWN[i].1).collect();
        assert!(
            idle.is_empty(),
            "no longer lost, take off the list: {idle:?}"
        );
    }
}
