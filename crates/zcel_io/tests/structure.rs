//! Sheet structure that a load and save must keep, checked against files
//! Excel made (`tests/fixtures/excel-oracle/`):
//!
//! - `outline-src.xlsx` and `outline-ops.xlsx`: rows and columns grouped,
//!   nested and collapsed, with summary lines on either side, and the
//!   first sheet again after each group command, insertion, deletion,
//!   hiding and sort, done by Excel, from
//!   `tools/oracle/windows/make-outline.ps1`.
//!
//! The last test is ignored: it writes files for Excel to open into
//! `ZCEL_ORACLE_DIR/zcel`, which `open-check.ps1` then checks (see
//! tools/oracle/README.md):
//!
//! `ZCEL_ORACLE_DIR=dir cargo test -p zcel_io --test structure -- --ignored`

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use zcel_core::{Axis, Book, CellRange, CellRef, LineEdit, SheetId, SortKey};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle")
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn zip_part(path: &Path, name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name(name).ok()?, &mut text).unwrap();
    Some(text)
}

/// The attributes of a start tag, as written.
fn attributes(tag: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut rest = tag;
    while let Some(eq) = rest.find("=\"") {
        let key = rest[..eq].rsplit([' ', '<']).next().unwrap().to_owned();
        let value = &rest[eq + 2..];
        let end = value.find('"').unwrap();
        out.insert(key, value[..end].to_owned());
        rest = &value[end + 1..];
    }
    out
}

/// Every start tag of the elements named `name` in `xml`.
fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name}");
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let end = after.find('>').unwrap();
        if after.starts_with([' ', '>', '/']) {
            out.push(&rest[start..start + open.len() + end + 1]);
        }
        rest = &after[end..];
    }
    out
}

/// The worksheet part of the sheet named `sheet` in the file at `path`.
fn sheet_part(path: &Path, sheet: &str) -> String {
    let workbook = zip_part(path, "xl/workbook.xml").unwrap();
    let rels = zip_part(path, "xl/_rels/workbook.xml.rels").unwrap();
    let escaped = sheet.replace('&', "&amp;");
    let id = tags(&workbook, "sheet")
        .into_iter()
        .map(attributes)
        .find(|a| a["name"] == escaped)
        .unwrap_or_else(|| panic!("no sheet {sheet}"))["r:id"]
        .clone();
    let target = tags(&rels, "Relationship")
        .into_iter()
        .map(attributes)
        .find(|a| a["Id"] == id)
        .unwrap()["Target"]
        .clone();
    let part = match target.strip_prefix('/') {
        Some(absolute) => absolute.to_owned(),
        None => format!("xl/{target}"),
    };
    zip_part(path, &part).unwrap()
}

/// What a saved sheet says of its groups: each row's level with `h` for
/// hidden and `c` for collapsed, the same for columns, the deepest levels
/// and the sides of the summary lines. `marks` leaves the collapsed marks
/// out when false.
fn saved_outline(path: &Path, sheet: &str, marks: bool) -> String {
    let xml = sheet_part(path, sheet);
    let on = |a: &HashMap<String, String>, key: &str| a.get(key).is_some_and(|v| v == "1");
    let state = |a: &HashMap<String, String>| {
        let mut s = a.get("outlineLevel").cloned().unwrap_or("0".to_owned());
        if on(a, "hidden") {
            s.push('h');
        }
        if marks && on(a, "collapsed") {
            s.push('c');
        }
        s
    };
    let mut rows: Vec<(u32, String)> = tags(&xml, "row")
        .into_iter()
        .map(attributes)
        .map(|a| (a["r"].parse().unwrap(), state(&a)))
        .filter(|(_, s)| s != "0")
        .collect();
    rows.sort();
    let mut cols: Vec<(u32, String)> = Vec::new();
    for a in tags(&xml, "col").into_iter().map(attributes) {
        let (min, max): (u32, u32) = (a["min"].parse().unwrap(), a["max"].parse().unwrap());
        let s = state(&a);
        if s != "0" {
            cols.extend((min..=max).map(|c| (c, s.clone())));
        }
    }
    cols.sort();
    let format = tags(&xml, "sheetFormatPr")
        .first()
        .map(|t| attributes(t))
        .unwrap_or_default();
    let sides = tags(&xml, "outlinePr")
        .first()
        .map(|t| attributes(t))
        .unwrap_or_default();
    let list = |lines: &[(u32, String)]| {
        lines
            .iter()
            .map(|(l, s)| format!("{l}:{s}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let get = |a: &HashMap<String, String>, key: &str| a.get(key).cloned().unwrap_or("-".into());
    format!(
        "rows[{}] cols[{}] depth {}/{} below {} right {}",
        list(&rows),
        list(&cols),
        get(&format, "outlineLevelRow"),
        get(&format, "outlineLevelCol"),
        get(&sides, "summaryBelow"),
        get(&sides, "summaryRight"),
    )
}

/// The book's groups on `sheet` in the form of [`saved_outline`], without
/// the depths.
fn outline(book: &Book, sheet: SheetId) -> String {
    let axis = |axis: Axis| {
        let mut lines: std::collections::BTreeMap<u32, String> = book
            .outline_levels(sheet, axis)
            .map(|(l, n)| (l, n.to_string()))
            .collect();
        for line in book.hidden_lines(sheet, axis) {
            lines.entry(line).or_insert("0".into()).push('h');
        }
        for line in book.outline_collapsed(sheet, axis) {
            lines.entry(line).or_insert("0".into()).push('c');
        }
        lines
            .iter()
            .map(|(l, s)| format!("{}:{s}", l + 1))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "rows[{}] cols[{}] above {} left {}",
        axis(Axis::Rows),
        axis(Axis::Cols),
        book.outline_summary_before(sheet, Axis::Rows),
        book.outline_summary_before(sheet, Axis::Cols),
    )
}

/// Saves `book` into a copy of the file it came from and returns where.
fn save_into(book: &Book, source: &Path, dir: &Path, name: &str) -> PathBuf {
    let out = dir.join(name);
    zcel_io::save_as(book, book.first_sheet(), &out, Some(source)).unwrap();
    out
}

#[test]
fn groups_survive_a_load_and_save() {
    let source = fixtures().join("outline-src.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let src = book.sheet_by_name("Src").unwrap();
    let above = book.sheet_by_name("Above").unwrap();
    assert_eq!(
        outline(&book, src),
        "rows[2:1 3:2 4:2 5:2 6:1 7:2 8:2 9:1 12:1h 13:1h 14:1h 15:0c 17:1 18:1] \
         cols[2:1 3:2 4:2 5:1 8:1h 9:1h 10:0c] above false left false"
    );
    assert_eq!(
        outline(&book, above),
        "rows[3:1c 4:2h 5:2h 6:1 7:1 8:1 9:1] cols[3:1c 4:2h 5:2h 6:1] above true left true"
    );
    assert_eq!(book.outline_level(src, Axis::Rows, 3), 2);
    assert_eq!(book.outline_depth(src, Axis::Cols), 2);
    assert!(
        book.is_row_hidden(src, 12),
        "a collapsed group stays hidden"
    );
    assert!(book.is_outline_collapsed(above, Axis::Cols, 2));

    // Saved into the file it came from, and saved as a new file, each
    // sheet says what Excel's said.
    let dir = tempfile::tempdir().unwrap();
    let merged = save_into(&book, &source, dir.path(), "merged.xlsx");
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, src, &fresh).unwrap();
    for sheet in ["Src", "Above"] {
        let excel = saved_outline(&source, sheet, true);
        assert_eq!(
            saved_outline(&merged, sheet, true),
            excel,
            "{sheet}, merged"
        );
        assert_eq!(saved_outline(&fresh, sheet, true), excel, "{sheet}, fresh");
    }
    for path in [&merged, &fresh] {
        let again = zcel_io::load(path).unwrap().book;
        for sheet in ["Src", "Above"] {
            let (was, now) = (
                book.sheet_by_name(sheet).unwrap(),
                again.sheet_by_name(sheet).unwrap(),
            );
            assert_eq!(outline(&again, now), outline(&book, was), "{sheet}");
        }
    }
}

/// What undoes one command of [`run`].
enum Undo {
    Outline(zcel_core::OutlineUndo),
    Lines(Box<zcel_core::LinesUndo>),
    Sort(Box<zcel_core::SortUndo>),
}

/// Runs one command of `make-outline.ps1` on `sheet`, as that script runs
/// it in Excel, adding what undoes it to `undo`. `Err` when zcel refuses
/// it.
fn run(book: &mut Book, sheet: SheetId, command: &str, undo: &mut Vec<Undo>) -> Result<(), String> {
    let mut words: Vec<&str> = command.split_whitespace().collect();
    let times = match words.last().and_then(|w| w.strip_prefix('x')) {
        Some(n) if n.parse::<u32>().is_ok() => {
            words.pop();
            n.parse().unwrap()
        }
        _ => 1,
    };
    // `r3-5` or `c3-5`: the axis and the zero-based lines.
    let lines = |spec: &str| -> (Axis, u32, u32) {
        let axis = if spec.starts_with('r') {
            Axis::Rows
        } else {
            Axis::Cols
        };
        let (a, b) = spec[1..]
            .split_once('-')
            .unwrap_or((&spec[1..], &spec[1..]));
        let (a, b): (u32, u32) = (a.parse().unwrap(), b.parse().unwrap());
        (axis, a - 1, b - 1)
    };
    let refused = |e: zcel_core::OutlineError| e.to_string();
    for _ in 0..times {
        match words[0] {
            "g" | "u" | "hid" | "shw" | "clr" if words[1] != "all" => {
                let (axis, a, b) = lines(words[1]);
                let step = match words[0] {
                    "g" => book.group_lines(sheet, axis, a..=b),
                    "u" => book.ungroup_lines(sheet, axis, a..=b),
                    "hid" => book.hide_lines(sheet, axis, a..=b, true),
                    "shw" => book.hide_lines(sheet, axis, a..=b, false),
                    // Whole rows or columns, so every line of the other axis.
                    _ => {
                        let end = axis.other().size() - 1;
                        let range = match axis {
                            Axis::Rows => CellRange::new(CellRef::new(a, 0), CellRef::new(b, end)),
                            Axis::Cols => CellRange::new(CellRef::new(0, a), CellRef::new(end, b)),
                        };
                        book.clear_outline(sheet, Some(range))
                    }
                };
                undo.push(Undo::Outline(step.map_err(refused)?));
            }
            "clr" => undo.push(Undo::Outline(
                book.clear_outline(sheet, None).map_err(refused)?,
            )),
            "hd" | "sd" => {
                let (axis, line, _) = lines(words[1]);
                let step = if words[0] == "hd" {
                    book.hide_detail(sheet, axis, line)
                } else {
                    book.show_detail(sheet, axis, line)
                };
                undo.push(Undo::Outline(step.map_err(refused)?));
            }
            "lv" => {
                for (axis, levels) in [(Axis::Rows, words[1]), (Axis::Cols, words[2])] {
                    let levels: u8 = levels.parse().unwrap();
                    if levels > 0 {
                        let step = book.show_outline_levels(sheet, axis, levels);
                        undo.push(Undo::Outline(step.map_err(refused)?));
                    }
                }
            }
            "ins" | "del" => {
                let (axis, a, b) = lines(words[1]);
                let edit = if words[0] == "ins" {
                    LineEdit::insert(axis, a, b - a + 1)
                } else {
                    LineEdit::delete(axis, a, b - a + 1)
                };
                let step = book.edit_lines(sheet, edit).map_err(|e| format!("{e:?}"))?;
                undo.push(Undo::Lines(Box::new(step)));
            }
            "above" | "left" => {
                let axis = if words[0] == "above" {
                    Axis::Rows
                } else {
                    Axis::Cols
                };
                let step = book.set_outline_summary_before(sheet, axis, true);
                undo.push(Undo::Outline(step.map_err(refused)?));
            }
            "sort" => {
                let range = CellRange::new(at("A1"), at("J20"));
                let step = book
                    .sort(sheet, range, &[SortKey::descending(0)])
                    .map_err(|e| e.to_string())?;
                undo.push(Undo::Sort(Box::new(step)));
            }
            other => panic!("unknown command {other}"),
        }
    }
    Ok(())
}

/// The cases of `outline-ops.xlsx` where zcel's collapsed marks differ
/// from Excel's, and why. Levels and hidden lines agree in all of them.
const OTHER_MARKS: &[(&str, &str)] = &[
    // Excel marks the summary column of C:D after showing level 2 from
    // the sheet as it was, and marks rows in the same place either way,
    // but leaves the column unmarked when level 1 was shown first. zcel
    // marks both.
    ("lv 1 1, lv 2 2", "a column mark Excel leaves out"),
    ("lv 0 1, lv 0 2", "a column mark Excel leaves out"),
    (
        "above, left, lv 1 1, lv 2 2",
        "a column mark Excel leaves out",
    ),
    // A row inserted into a collapsed group shows, which opens the group.
    // Excel then marks some of the hidden groups inside it collapsed, by
    // a rule not found; zcel leaves their marks as they were.
    ("hd r10, ins r10-10", "marks on hidden rows inside"),
    ("hd r10, ins r7-7", "marks on hidden rows inside"),
    // Excel leaves a mark where it was when a sort moves its row; zcel
    // moves it with the row.
    ("sort", "the mark moves with its row"),
    ("above, sort", "the mark moves with its row"),
];

#[test]
fn groups_change_as_excel_changes_them() {
    let source = fixtures().join("outline-src.xlsx");
    let ops = fixtures().join("outline-ops.xlsx");
    let cases = zcel_io::load(&ops).unwrap().book;
    let dir = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    let mut other_marks = 0;
    for (index, case_sheet) in cases.sheet_ids().into_iter().enumerate() {
        let case = cases.sheet_name(case_sheet).to_owned();
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.sheet_by_name("Src").unwrap();
        let before = outline(&book, sheet);
        let cells = |book: &Book, sheet: SheetId| -> Vec<Option<String>> {
            (0..21)
                .flat_map(|row| (0..10).map(move |col| CellRef::new(row, col)))
                .map(|c| book.display(sheet, c))
                .collect()
        };
        let cells_before = cells(&book, sheet);
        let mut undo = Vec::new();
        let mut refused = false;
        for command in case.split(',') {
            if run(&mut book, sheet, command, &mut undo).is_err() {
                refused = true;
                break;
            }
        }
        let excel_refused = cases.display(case_sheet, at("L1")).as_deref() == Some("refused");
        if refused != excel_refused {
            failures.push(format!(
                "{case}: zcel refused {refused}, Excel {excel_refused}"
            ));
            continue;
        }
        let saved = save_into(&book, &source, dir.path(), &format!("case{index}.xlsx"));
        let known = OTHER_MARKS.iter().find(|(name, _)| *name == case);
        let (ours, excel) = (
            saved_outline(&saved, "Src", true),
            saved_outline(&ops, &case, true),
        );
        match known {
            None if ours != excel => {
                failures.push(format!("{case}:\n  zcel  {ours}\n  Excel {excel}"));
            }
            Some((_, why)) => {
                other_marks += 1;
                assert_ne!(
                    ours, excel,
                    "{case} now agrees: take it off the list ({why})"
                );
                let (ours, excel) = (
                    saved_outline(&saved, "Src", false),
                    saved_outline(&ops, &case, false),
                );
                if ours != excel {
                    failures.push(format!("{case}:\n  zcel  {ours}\n  Excel {excel}"));
                }
            }
            None => {}
        }
        // A sort moves the cells as Excel moved them.
        if case.contains("sort") && cells(&book, sheet) != cells(&cases, case_sheet) {
            failures.push(format!("{case}: the cells are not where Excel put them"));
        }
        // Each step undone, the last first, leaves the sheet as it was.
        for step in undo.into_iter().rev() {
            match step {
                Undo::Outline(u) => drop(book.undo_outline(u)),
                Undo::Lines(u) => drop(book.undo_lines(*u)),
                Undo::Sort(u) => drop(book.undo_sort(*u)),
            }
        }
        if outline(&book, sheet) != before || cells(&book, sheet) != cells_before {
            failures.push(format!("{case}: undo left {}", outline(&book, sheet)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(
        other_marks,
        OTHER_MARKS.len(),
        "a listed case is not in the file"
    );
}

fn out_dir() -> PathBuf {
    let dir = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    let out = dir.join("zcel");
    std::fs::create_dir_all(&out).unwrap();
    out
}

#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_files_for_excel() {
    let out = out_dir();

    // Excel's groups after zcel's commands, saved into Excel's file.
    let source = fixtures().join("outline-src.xlsx");
    let cases = [
        "g r1-20, g c1-10",
        "hd r6, hd r10, hd c6",
        "lv 1 1",
        "above, left, lv 1 1, lv 2 2",
        "clr all",
        "hd r10, ins r7-7, del c3-3",
        "g r3-5 x5, g c3-4 x5, sort",
    ];
    for (index, case) in cases.iter().enumerate() {
        let mut book = zcel_io::load(&source).unwrap().book;
        let sheet = book.sheet_by_name("Src").unwrap();
        for command in case.split(',') {
            run(&mut book, sheet, command, &mut Vec::new()).unwrap();
        }
        save_into(&book, &source, &out, &format!("outline-{index}.xlsx"));
    }

    // Groups made in a new book: collapsed over rows and columns with
    // nothing in them, summaries on either side, to the deepest level.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, at("B2"), "1").unwrap();
    book.group_lines(sheet, Axis::Rows, 1..=4).unwrap();
    book.group_lines(sheet, Axis::Rows, 2..=3).unwrap();
    book.hide_detail(sheet, Axis::Rows, 4).unwrap();
    book.group_lines(sheet, Axis::Rows, 99..=199).unwrap();
    book.hide_detail(sheet, Axis::Rows, 200).unwrap();
    book.group_lines(sheet, Axis::Cols, 3..=5).unwrap();
    book.hide_detail(sheet, Axis::Cols, 6).unwrap();
    for _ in 0..7 {
        book.group_lines(sheet, Axis::Cols, 20..=21).unwrap();
    }
    let second = book.add_sheet(Some("Above"), None).unwrap();
    book.set_outline_summary_before(second, Axis::Rows, true)
        .unwrap();
    book.set_outline_summary_before(second, Axis::Cols, true)
        .unwrap();
    book.group_lines(second, Axis::Rows, 1..=4).unwrap();
    book.group_lines(second, Axis::Cols, 1..=4).unwrap();
    book.hide_detail(second, Axis::Rows, 0).unwrap();
    book.hide_detail(second, Axis::Cols, 0).unwrap();
    zcel_io::save(&book, sheet, &out.join("outline-new.xlsx")).unwrap();
}
