//! Sheet structure that a load and save must keep, checked against files
//! Excel made (`tests/fixtures/excel-oracle/`):
//!
//! - `outline-src.xlsx` and `outline-ops.xlsx`: rows and columns grouped,
//!   nested and collapsed, with summary lines on either side, and the
//!   first sheet again after each group command, insertion, deletion,
//!   hiding and sort, done by Excel, from
//!   `tools/oracle/windows/make-outline.ps1`.
//! - `data-table-src.xlsx` and `data-table-manual.xlsx`: data tables of
//!   one and two variables, and a book calculated automatically except
//!   for data tables, from `tools/oracle/windows/make-data-table.ps1`.
//!   (`data-table-ops.xlsx`, Excel's edits around those tables, is
//!   compared in the app's `state/data_tables.rs`, where the commands
//!   are.)
//! - `advanced-filter.xlsx`: a list filtered in place by Excel's Advanced
//!   Filter, one filtered and cleared, and an AutoFilter, from
//!   `tools/oracle/windows/make-advanced-filter.ps1`.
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

#[test]
fn hiding_the_outline_symbols_survives_a_save() {
    let source = fixtures().join("outline-src.xlsx");
    let mut book = zcel_io::load(&source).unwrap().book;
    let src = book.sheet_by_name("Src").unwrap();
    assert!(book.show_outline_symbols(src), "Excel's file shows them");
    book.set_show_outline_symbols(src, false);
    let dir = tempfile::tempdir().unwrap();
    let merged = save_into(&book, &source, dir.path(), "merged.xlsx");
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, src, &fresh).unwrap();
    for path in [&merged, &fresh] {
        let again = zcel_io::load(path).unwrap().book;
        let shown: Vec<bool> = ["Src", "Above"]
            .iter()
            .map(|name| again.show_outline_symbols(again.sheet_by_name(name).unwrap()))
            .collect();
        assert_eq!(shown, [false, true], "{}", path.display());
    }
    // Shown again, the file that said to hide them stops saying so.
    let mut hidden = zcel_io::load(&merged).unwrap().book;
    let src = hidden.sheet_by_name("Src").unwrap();
    hidden.set_show_outline_symbols(src, true);
    let shown = save_into(&hidden, &merged, dir.path(), "shown.xlsx");
    let again = zcel_io::load(&shown).unwrap().book;
    assert!(again.show_outline_symbols(again.sheet_by_name("Src").unwrap()));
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

/// The data tables a saved sheet declares, each as the cell it is on and
/// its attributes without Excel's "calculate always" mark.
fn saved_data_tables(path: &Path, sheet: &str) -> Vec<String> {
    let xml = sheet_part(path, sheet);
    let mut out = Vec::new();
    let mut rest = xml.as_str();
    while let Some(found) = rest.find("<f t=\"dataTable\"") {
        let cell = rest[..found].rfind("<c r=\"").unwrap();
        let name = &rest[cell + 6..];
        let name = &name[..name.find('"').unwrap()];
        let end = found + rest[found..].find('>').unwrap();
        let f = rest[found..=end].replace(" ca=\"1\"", "");
        out.push(format!("{name} {f}"));
        rest = &rest[end..];
    }
    out
}

#[test]
fn data_tables_survive_a_load_and_save() {
    let source = fixtures().join("data-table-src.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Src").unwrap();
    let input = |cell: &str| Some(zcel_core::DataTableInput::at(at(cell)));
    let table = |a: &str, b: &str, row_input, col_input| zcel_core::DataTable {
        range: CellRange::new(at(a), at(b)),
        row_input,
        col_input,
    };
    let tables = [
        table("B5", "B8", None, input("A1")),
        table("E5", "H5", input("A1"), None),
        table("B12", "E15", input("A1"), input("B1")),
    ];
    assert_eq!(book.data_tables(sheet), tables);
    // The results are the values Excel computed, and nothing else.
    let shown = |book: &Book, sheet, cell: &str| book.display(sheet, at(cell)).unwrap_or_default();
    for (cell, value) in [("B5", "2"), ("B8", "8"), ("H5", "41"), ("E15", "1600")] {
        assert_eq!(shown(&book, sheet, cell), value, "{cell}");
        assert!(!book.is_formula(sheet, at(cell)), "{cell}");
    }
    assert!(book.is_formula(sheet, at("B4")));
    assert_eq!(book.calc_settings(), zcel_core::CalcSettings::default());

    let excel = saved_data_tables(&source, "Src");
    assert_eq!(
        excel,
        [
            r#"B5 <f t="dataTable" ref="B5:B8" dt2D="0" dtr="0" r1="A1"/>"#,
            r#"E5 <f t="dataTable" ref="E5:H5" dt2D="0" dtr="1" r1="A1"/>"#,
            r#"B12 <f t="dataTable" ref="B12:E15" dt2D="1" dtr="1" r1="A1" r2="B1"/>"#,
        ]
    );
    let dir = tempfile::tempdir().unwrap();
    let merged = save_into(&book, &source, dir.path(), "merged.xlsx");
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, sheet, &fresh).unwrap();
    for path in [&merged, &fresh] {
        assert_eq!(saved_data_tables(path, "Src"), excel);
        let again = zcel_io::load(path).unwrap().book;
        let sheet = again.sheet_by_name("Src").unwrap();
        assert_eq!(again.data_tables(sheet), tables);
        assert_eq!(shown(&again, sheet, "E15"), "1600");
        assert_eq!(shown(&again, sheet, "B5"), "2");
    }

    // Moved by inserted rows and left without a deleted input cell, the
    // tables are written where they are.
    let mut moved = book.clone();
    moved
        .edit_lines(sheet, LineEdit::insert(Axis::Rows, 1, 2))
        .unwrap();
    moved
        .edit_lines(sheet, LineEdit::delete(Axis::Cols, 9, 1))
        .unwrap();
    moved.delete_data_table_inputs(sheet, CellRange::single(at("B1")));
    let out = save_into(&moved, &source, dir.path(), "moved.xlsx");
    assert_eq!(
        saved_data_tables(&out, "Src"),
        [
            r#"B7 <f t="dataTable" ref="B7:B10" dt2D="0" dtr="0" r1="A1"/>"#,
            r#"E7 <f t="dataTable" ref="E7:H7" dt2D="0" dtr="1" r1="A1"/>"#,
            r#"B14 <f t="dataTable" ref="B14:E17" dt2D="1" dtr="1" del2="1" r1="A1" r2="B1"/>"#,
        ]
    );
    let again = zcel_io::load(&out).unwrap().book;
    assert_eq!(
        again.data_tables(again.sheet_by_name("Src").unwrap()),
        moved.data_tables(sheet)
    );
}

#[test]
fn automatic_except_for_data_tables_survives_a_load_and_save() {
    let source = fixtures().join("data-table-manual.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let settings = book.calc_settings();
    assert!(settings.automatic && settings.tables_on_request);
    let mode = |path: &Path| {
        let workbook = zip_part(path, "xl/workbook.xml").unwrap();
        tags(&workbook, "calcPr")
            .first()
            .and_then(|t| attributes(t).remove("calcMode"))
    };
    assert_eq!(mode(&source).as_deref(), Some("autoNoTable"));
    let dir = tempfile::tempdir().unwrap();
    let merged = save_into(&book, &source, dir.path(), "merged.xlsx");
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, book.first_sheet(), &fresh).unwrap();
    for path in [&merged, &fresh] {
        assert_eq!(mode(path).as_deref(), Some("autoNoTable"));
        assert_eq!(zcel_io::load(path).unwrap().book.calc_settings(), settings);
    }
    // Manual calculation is still manual, and automatic says nothing.
    let mut manual = book.clone();
    manual.set_calc_settings(zcel_core::CalcSettings {
        automatic: false,
        ..settings
    });
    let out = save_into(&manual, &source, dir.path(), "manual.xlsx");
    assert_eq!(mode(&out).as_deref(), Some("manual"));
    let mut automatic = book.clone();
    automatic.set_calc_settings(zcel_core::CalcSettings::default());
    let out = save_into(&automatic, &source, dir.path(), "automatic.xlsx");
    assert_eq!(mode(&out), None);
}

/// The filter databases a saved workbook names: each as the index of its
/// sheet and the range, in order of sheet.
fn filter_databases(path: &Path) -> Vec<String> {
    let workbook = zip_part(path, "xl/workbook.xml").unwrap();
    let mut out = Vec::new();
    let mut rest = workbook.as_str();
    while let Some(found) = rest.find("<definedName ") {
        let end = found + rest[found..].find('>').unwrap();
        let a = attributes(&rest[found..=end]);
        let text = &rest[end + 1..];
        let text = &text[..text.find('<').unwrap()];
        if a["name"] == "_xlnm._FilterDatabase" {
            out.push(format!("{} {text}", a["localSheetId"]));
        }
        rest = &rest[end..];
    }
    out.sort();
    out
}

/// Whether a saved sheet says a filter hides rows of it, and the rows
/// it hides, counted from 1.
fn saved_filter_mode(path: &Path, sheet: &str) -> (bool, Vec<u32>) {
    let xml = sheet_part(path, sheet);
    let on = |a: &HashMap<String, String>, key: &str| a.get(key).is_some_and(|v| v == "1");
    let mode = tags(&xml, "sheetPr")
        .first()
        .is_some_and(|t| on(&attributes(t), "filterMode"));
    let hidden = tags(&xml, "row")
        .into_iter()
        .map(attributes)
        .filter(|a| on(a, "hidden"))
        .map(|a| a["r"].parse().unwrap())
        .collect();
    (mode, hidden)
}

#[test]
fn an_advanced_filter_survives_a_load_and_save() {
    let source = fixtures().join("advanced-filter.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = |book: &Book, name: &str| book.sheet_by_name(name).unwrap();
    let list = CellRange::new(at("A1"), at("B9"));
    let filtered = sheet(&book, "Filtered");
    assert_eq!(
        book.advanced_filter(filtered),
        Some(zcel_core::AdvancedFilter {
            range: list,
            active: true
        })
    );
    assert_eq!(book.hidden_rows(filtered).collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(
        book.advanced_filter(sheet(&book, "Cleared 2")),
        Some(zcel_core::AdvancedFilter {
            range: list,
            active: false
        })
    );
    // An AutoFilter's range is its own.
    assert_eq!(book.advanced_filter(sheet(&book, "Auto")), None);
    assert!(book.auto_filter(sheet(&book, "Auto")).is_some());

    let excel = filter_databases(&source);
    assert_eq!(
        excel,
        [
            "0 Filtered!$A$1:$B$9",
            "1 'Cleared 2'!$A$1:$B$9",
            "2 Auto!$A$1:$B$9"
        ]
    );
    let dir = tempfile::tempdir().unwrap();
    let merged = save_into(&book, &source, dir.path(), "merged.xlsx");
    let fresh = dir.path().join("fresh.xlsx");
    zcel_io::save(&book, filtered, &fresh).unwrap();
    for path in [&merged, &fresh] {
        assert_eq!(filter_databases(path), excel);
        for name in ["Filtered", "Cleared 2", "Auto"] {
            assert_eq!(
                saved_filter_mode(path, name),
                saved_filter_mode(&source, name),
                "{name}"
            );
        }
        let again = zcel_io::load(path).unwrap().book;
        for name in ["Filtered", "Cleared 2", "Auto"] {
            assert_eq!(
                again.advanced_filter(sheet(&again, name)),
                book.advanced_filter(sheet(&book, name)),
                "{name}"
            );
        }
    }
    // The criteria are the sheet's name, which files spell their own way.
    let criteria = Some("Filtered!$D$1:$D$2");
    assert_eq!(book.name_formula("Criteria", Some(filtered)), criteria);
    for path in [&merged, &fresh] {
        let workbook = zip_part(path, "xl/workbook.xml").unwrap();
        assert_eq!(
            workbook.matches("_xlnm.Criteria").count(),
            2,
            "a sheet each"
        );
        assert!(!workbook.contains("\"Criteria\""));
        let again = zcel_io::load(path).unwrap().book;
        let sheet = sheet(&again, "Filtered");
        assert_eq!(again.name_formula("Criteria", Some(sheet)), criteria);
    }

    // A copy made here names where it went, and a second one moves the
    // criteria's name.
    let mut copied = book.clone();
    let options = zcel_core::AdvancedFilterOptions {
        list: (filtered, list),
        criteria: Some((filtered, CellRange::new(at("D1"), at("D1")))),
        copy_to: Some(CellRange::single(at("H1"))),
        unique: false,
    };
    let plan = copied.advanced_filter_edits(filtered, &options).unwrap();
    copied.apply_batch(filtered, plan.edits).unwrap();
    let out = save_into(&copied, &source, dir.path(), "copied.xlsx");
    let again = zcel_io::load(&out).unwrap().book;
    let sheet_again = sheet(&again, "Filtered");
    let name = |name| again.name_formula(name, Some(sheet_again));
    assert_eq!(name("Criteria"), Some("Filtered!$D$1"));
    assert_eq!(name("Extract"), Some("Filtered!$H$1:$I$1"));
    assert_eq!(filter_databases(&out), excel);

    // The list follows inserted rows and columns.
    let mut moved = book.clone();
    moved
        .edit_lines(filtered, LineEdit::insert(Axis::Rows, 0, 2))
        .unwrap();
    moved
        .edit_lines(filtered, LineEdit::insert(Axis::Cols, 1, 1))
        .unwrap();
    let out = save_into(&moved, &source, dir.path(), "moved.xlsx");
    assert_eq!(filter_databases(&out)[0], "0 Filtered!$A$3:$C$11");
    assert_eq!(
        saved_filter_mode(&out, "Filtered"),
        (true, vec![4, 5, 6, 7])
    );

    // Cleared, as Excel's Clear leaves it: every row shows, the sheet is
    // no longer in filter mode, and the list is still named.
    let mut cleared = book.clone();
    cleared.clear_advanced_filter(filtered).unwrap();
    let out = save_into(&cleared, &source, dir.path(), "cleared.xlsx");
    assert_eq!(filter_databases(&out), excel);
    assert_eq!(saved_filter_mode(&out, "Filtered"), (false, vec![]));
    assert_eq!(
        saved_filter_mode(&out, "Filtered"),
        saved_filter_mode(&source, "Cleared 2")
    );

    // An AutoFilter put on the sheet takes the list's place.
    let mut auto = book.clone();
    auto.add_auto_filter(filtered, CellRange::new(at("A1"), at("A9")));
    let out = save_into(&auto, &source, dir.path(), "auto.xlsx");
    assert_eq!(filter_databases(&out)[0], "0 Filtered!$A$1:$A$9");
}

#[test]
fn what_consolidate_did_survives_a_load_and_save() {
    let mut book = Book::new();
    let first = book.first_sheet();
    let second = book.add_sheet(Some("It's \"data\" & more"), None).unwrap();
    let settings = zcel_core::Consolidation {
        function: zcel_core::SubtotalFunction::CountNumbers,
        top: true,
        left: false,
        links: true,
        sources: vec!["'It''s \"data\" & more'!$A$1:$B$5".into(), "Zone".into()],
    };
    book.set_consolidation(first, Some(settings.clone()));
    book.set_consolidation(second, Some(Default::default()));
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.xlsx");
    zcel_io::save(&book, first, &made).unwrap();
    let sheet = zip_part(&made, "xl/worksheets/sheet1.xml").unwrap();
    assert!(sheet.contains(
        r#"<dataConsolidate function="countNums" topLabels="1" link="1"><dataRefs count="2">"#
    ));
    let again = zcel_io::load(&made).unwrap().book;
    let sheets = again.sheet_ids().to_vec();
    assert_eq!(again.consolidation(sheets[0]), Some(&settings));
    assert_eq!(again.consolidation(sheets[1]), Some(&Default::default()));

    // Saved into the file it came from, a new choice takes the old's place.
    let mut changed = again.clone();
    let other = zcel_core::Consolidation {
        links: false,
        ..settings
    };
    changed.set_consolidation(sheets[0], Some(other.clone()));
    let out = save_into(&changed, &made, dir.path(), "changed.xlsx");
    let xml = zip_part(&out, "xl/worksheets/sheet1.xml").unwrap();
    assert_eq!(xml.matches("<dataConsolidate").count(), 1);
    let book = zcel_io::load(&out).unwrap().book;
    assert_eq!(book.consolidation(book.sheet_ids()[0]), Some(&other));
}

fn scenario_book() -> (Book, zcel_core::Scenarios) {
    use zcel_core::{Scenario, Scenarios};
    let at = |s: &str| s.parse::<zcel_core::CellRef>().unwrap();
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let best = Scenario {
        name: "Best & \"brightest\"".into(),
        cells: vec![
            (at("B3"), "12%".into()),
            (at("B1"), String::new()),
            (at("C2"), "1 < 2".into()),
        ],
        comment: "Two lines:\nthe other_x0041_".into(),
        user: "Someone".into(),
        locked: true,
        hidden: true,
    };
    let worst = Scenario {
        name: "Worst".into(),
        cells: vec![(at("B1"), "8".into())],
        ..Scenario::default()
    };
    let scenarios = Scenarios {
        list: vec![best, worst],
        current: Some(1),
        shown: Some(0),
        results: vec![
            zcel_core::CellRange::new(at("B5"), at("B6")),
            zcel_core::CellRange::single(at("D1")),
        ],
    };
    book.set_scenarios(sheet, Some(scenarios.clone()));
    (book, scenarios)
}

/// What follows the cells of a sheet is read there too, not only on a sheet
/// without any.
#[test]
fn scenarios_and_consolidation_of_a_sheet_with_cells_are_read() {
    let (mut book, scenarios) = scenario_book();
    let sheet = book.first_sheet();
    book.set_input(sheet, zcel_core::CellRef::new(0, 0), "1")
        .unwrap();
    let consolidation = zcel_core::Consolidation::default();
    book.set_consolidation(sheet, Some(consolidation.clone()));
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.xlsx");
    zcel_io::save(&book, sheet, &made).unwrap();
    let again = zcel_io::load(&made).unwrap().book;
    let sheet = again.first_sheet();
    assert_eq!(again.scenarios(sheet), Some(&scenarios));
    assert_eq!(again.consolidation(sheet), Some(&consolidation));
}

#[test]
fn scenarios_survive_a_load_and_save() {
    use zcel_core::{Axis, LineEdit};
    let (book, scenarios) = scenario_book();
    let sheet = book.first_sheet();
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.xlsx");
    zcel_io::save(&book, sheet, &made).unwrap();
    let xml = zip_part(&made, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains(
        r#"<scenarios current="1" show="0" sqref="B5:B6 D1"><scenario name="Best &amp; "#
    ));
    assert!(xml.contains(
        r#"<scenario name="Worst" count="1"><inputCells r="B1" val="8"/></scenario></scenarios>"#
    ));
    let mut again = zcel_io::load(&made).unwrap().book;
    let sheet = again.sheet_ids()[0];
    assert_eq!(again.scenarios(sheet), Some(&scenarios));

    // Saved into the file it came from, moved with a row and one fewer.
    again
        .edit_lines(sheet, LineEdit::insert(Axis::Rows, 0, 1))
        .unwrap();
    let mut fewer = again.scenarios(sheet).unwrap().clone();
    fewer.remove(0);
    again.set_scenarios(sheet, Some(fewer.clone()));
    let out = save_into(&again, &made, dir.path(), "changed.xlsx");
    let xml = zip_part(&out, "xl/worksheets/sheet1.xml").unwrap();
    assert_eq!(xml.matches("<scenario ").count(), 1);
    let book = zcel_io::load(&out).unwrap().book;
    let sheet = book.sheet_ids()[0];
    assert_eq!(book.scenarios(sheet), Some(&fewer));
    assert_eq!(fewer.list[0].cells, [(at("B2"), "8".to_owned())]);

    // The last one deleted, the file has none.
    let mut none = book.clone();
    fewer.remove(0);
    none.set_scenarios(sheet, Some(fewer));
    let gone = save_into(&none, &out, dir.path(), "none.xlsx");
    let xml = zip_part(&gone, "xl/worksheets/sheet1.xml").unwrap();
    assert!(!xml.contains("scenario"));
}

/// Excel saves no scenario whose cells were all deleted.
#[test]
fn scenarios_without_cells_are_not_saved() {
    use zcel_core::{Axis, LineEdit};
    let (mut book, _) = scenario_book();
    let sheet = book.first_sheet();
    let mut all = book.scenarios(sheet).unwrap().clone();
    all.list.reverse();
    book.set_scenarios(sheet, Some(all));
    book.edit_lines(sheet, LineEdit::delete(Axis::Rows, 0, 1))
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let made = dir.path().join("made.xlsx");
    zcel_io::save(&book, sheet, &made).unwrap();
    let xml = zip_part(&made, "xl/worksheets/sheet1.xml").unwrap();
    assert!(xml.contains(r#"<scenarios current="0" sqref"#), "{xml}");
    assert_eq!(xml.matches("<scenario ").count(), 1);
    assert!(!xml.contains(r#"count="0""#));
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

    // Scenarios, and the report of them.
    let (mut book, scenarios) = scenario_book();
    let sheet = book.first_sheet();
    book.scenario_summary(sheet, &scenarios.results).unwrap();
    zcel_io::save(&book, sheet, &out.join("scenarios.xlsx")).unwrap();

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

    // Excel's data tables saved into Excel's file and as a new one (for
    // `check-data-table.ps1` too), moved by inserted rows, left without
    // an input cell, and in a book that leaves them for a request.
    let source = fixtures().join("data-table-src.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Src").unwrap();
    save_into(&book, &source, &out, "data-table-merged.xlsx");
    zcel_io::save(&book, sheet, &out.join("data-table-fresh.xlsx")).unwrap();
    let mut moved = book.clone();
    moved
        .edit_lines(sheet, LineEdit::insert(Axis::Rows, 8, 2))
        .unwrap();
    moved
        .edit_lines(sheet, LineEdit::insert(Axis::Cols, 9, 1))
        .unwrap();
    save_into(&moved, &source, &out, "data-table-moved.xlsx");
    let mut lost = book.clone();
    lost.edit_lines(sheet, LineEdit::delete(Axis::Rows, 0, 1))
        .unwrap();
    save_into(&lost, &source, &out, "data-table-lost-input.xlsx");
    let manual = fixtures().join("data-table-manual.xlsx");
    let book = zcel_io::load(&manual).unwrap().book;
    save_into(&book, &manual, &out, "data-table-manual.xlsx");

    // A table made here, over text and an empty first cell.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in [("A1", "1"), ("B2", "=A1&\"x\""), ("A3", "1"), ("A4", "2")] {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    book.set_input(sheet, at("B4"), "2x").unwrap();
    book.set_input(sheet, at("E3"), "text").unwrap();
    book.set_data_tables(
        sheet,
        vec![
            zcel_core::DataTable {
                range: CellRange::new(at("B3"), at("B4")),
                row_input: None,
                col_input: Some(zcel_core::DataTableInput::at(at("A1"))),
            },
            zcel_core::DataTable {
                range: CellRange::new(at("E3"), at("E4")),
                row_input: None,
                col_input: Some(zcel_core::DataTableInput::at(at("A1"))),
            },
        ],
    );
    zcel_io::save(&book, sheet, &out.join("data-table-new.xlsx")).unwrap();

    // Excel's advanced filter saved into Excel's file and as a new one
    // (for `make-advanced-filter.ps1 -Check` too), and moved.
    let source = fixtures().join("advanced-filter.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let sheet = book.sheet_by_name("Filtered").unwrap();
    save_into(&book, &source, &out, "advanced-filter-merged.xlsx");
    zcel_io::save(&book, sheet, &out.join("advanced-filter-fresh.xlsx")).unwrap();
    let mut moved = book.clone();
    moved
        .edit_lines(sheet, LineEdit::insert(Axis::Cols, 0, 1))
        .unwrap();
    save_into(&moved, &source, &out, "advanced-filter-moved.xlsx");

    // An advanced filter run and a copy made by zcel, in a new book.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input) in [
        ("A1", "N"),
        ("A2", "1"),
        ("A3", "2"),
        ("A4", "3"),
        ("C2", "=A2>1"),
    ] {
        book.set_input(sheet, at(cell), input).unwrap();
    }
    for copy_to in [None, Some(CellRange::single(at("E1")))] {
        let options = zcel_core::AdvancedFilterOptions {
            list: (sheet, CellRange::new(at("A1"), at("A4"))),
            criteria: Some((sheet, CellRange::new(at("C1"), at("C2")))),
            copy_to,
            unique: false,
        };
        let plan = book.advanced_filter_edits(sheet, &options).unwrap();
        book.apply_batch(sheet, plan.edits).unwrap();
    }
    zcel_io::save(&book, sheet, &out.join("advanced-filter-made.xlsx")).unwrap();

    // Two ranges consolidated with links.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let data = book.add_sheet(Some("My data"), None).unwrap();
    for (cell, input) in [("A1", "a"), ("B1", "1"), ("D1", "a"), ("E1", "2")] {
        book.set_input(data, at(cell), input).unwrap();
    }
    let settings = zcel_core::Consolidation {
        left: true,
        links: true,
        sources: vec!["'My data'!$A$1:$B$1".into(), "'My data'!$D$1:$E$1".into()],
        ..Default::default()
    };
    let sources = [("A1", "B1"), ("D1", "E1")].map(|(a, b)| (data, CellRange::new(at(a), at(b))));
    let to = CellRange::single(at("B2"));
    let edits = book
        .consolidate_edits(sheet, to, &sources, &settings, "Book")
        .unwrap();
    book.apply_batch(sheet, edits).unwrap();
    zcel_io::save(&book, sheet, &out.join("consolidated.xlsx")).unwrap();
}
