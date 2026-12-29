//! Form controls against `form-controls.xlsx`, which Excel made
//! (`tools/oracle/windows/make-form-controls.ps1`): read with their state,
//! worked, moved, deleted and copied, and saved with all of it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use zcel_core::control::{Checked, Control, ControlKind, Picks};
use zcel_core::{
    Anchor, Book, CellRef, DrawingId, DrawingKind, Follows, Note, Pick, SheetId, Work,
};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/form-controls.xlsx")
}

fn id(book: &Book, sheet: SheetId, name: &str) -> DrawingId {
    book.drawings(sheet)
        .find(|d| d.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .id
}

fn control(book: &Book, sheet: SheetId, name: &str) -> Control {
    book.control(sheet, id(book, sheet, name)).unwrap()
}

fn shown(book: &Book, sheet: SheetId, cell: &str) -> String {
    book.display(sheet, cell.parse::<CellRef>().unwrap())
        .unwrap_or_default()
}

/// Everything a sheet's controls are, by name.
type All = BTreeMap<String, (Anchor, Control)>;

fn all(book: &Book, sheet: SheetId) -> All {
    book.drawings(sheet)
        .filter(|d| matches!(d.kind, DrawingKind::Control(_)))
        .map(|d| {
            let mut control = book.control(sheet, d.id).unwrap();
            // Where Shift goes on from, in a list that takes several, is
            // not kept.
            if control.picks != Picks::Single {
                control.value = 0;
            }
            (d.name.clone(), (d.anchor, control))
        })
        .collect()
}

#[track_caller]
fn same(a: &All, b: &All) {
    assert!(a.keys().eq(b.keys()));
    for (name, control) in a {
        assert_eq!(control, &b[name], "{name}");
    }
}

/// Saved over a copy of `from`, and loaded again.
fn saved(book: &Book, from: &Path, name: &str) -> (Book, PathBuf) {
    let dir = std::env::var_os("ZCEL_ORACLE_DIR").map_or_else(
        || Path::new(env!("CARGO_TARGET_TMPDIR")).to_owned(),
        PathBuf::from,
    );
    let out = dir.join(name);
    std::fs::copy(from, &out).unwrap();
    zcel_io::save(book, book.first_sheet(), &out).unwrap();
    (zcel_io::load(&out).unwrap().book, out)
}

#[test]
fn controls_are_read_with_their_state() {
    let loaded = zcel_io::load(&fixture()).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let (book, sheet) = (&loaded.book, loaded.book.first_sheet());
    let controls = all(book, sheet);
    assert_eq!(controls.len(), 25);
    let of = |name: &str| &controls[name].1;
    assert_eq!(of("Check on").checked, Checked::On);
    assert_eq!(of("Check mixed").checked, Checked::Mixed);
    assert_eq!(of("Check off").checked, Checked::Off);
    assert!(of("Check raised").shaded && !of("Check on").shaded);
    assert_eq!(of("One b").checked, Checked::On);
    assert_eq!(of("Two a").checked, Checked::On);
    let list = of("List multi");
    assert_eq!((list.picks, &*list.picked), (Picks::Multi, &[2, 4][..]));
    assert_eq!(book.control_items(sheet, list)[3], "Damson");
    let spin = of("Spin");
    assert_eq!((spin.value, spin.min, spin.max, spin.step), (20, 5, 50, 5));
    let bar = of("Scroll across");
    assert_eq!((bar.value, bar.page, bar.across), (75, 20, true));
    assert_eq!((of("Combo").value, of("Combo").lines), (2, 5));
    assert!(!of("A button").prints && of("Combo").prints);
    assert!(!of("Locked off").locked && of("Combo").locked);
    assert!(of("Locked off").text_locked);
    let text = of("Styled button").look.text.as_ref().unwrap();
    assert_eq!(text.plain(), "Two words");
}

/// What Excel does on the same presses (`click-form-controls.ps1`), and
/// all of it as Excel keeps it, saved.
#[test]
fn controls_worked_are_saved_so() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    for (name, work, cell, then) in [
        ("Check on", Work::Press, "K2", "FALSE"),
        ("Check mixed", Work::Press, "K3", "FALSE"),
        ("Check off", Work::Press, "K1", "TRUE"),
        ("One a", Work::Press, "K5", "1"),
        ("Two b", Work::Press, "K6", "2"),
        ("Free b", Work::Press, "K7", "2"),
        ("List single", Work::Item(1, Pick::Only), "K8", "1"),
        ("List multi", Work::Item(1, Pick::Toggle), "K9", "0"),
        ("Combo empty", Work::Item(3, Pick::Only), "K11", "3"),
        ("Spin", Work::Value(25), "K12", "25"),
        ("Scroll down", Work::Value(40), "K13", "40"),
    ] {
        let at = id(&book, sheet, name);
        book.work_control(sheet, at, work);
        assert_eq!(shown(&book, sheet, cell), then, "{name}");
    }
    let (again, _) = saved(&book, &fixture(), "controls-worked.xlsx");
    let now = all(&again, again.first_sheet());
    same(&now, &all(&book, sheet));
    assert_eq!(now["List multi"].1.picked, [1, 2, 4]);
}

#[test]
fn controls_changed_moved_and_deleted_are_saved_so() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    let spin = id(&book, sheet, "Spin");
    let mut new = control(&book, sheet, "Spin");
    (new.max, new.link, new.prints) = (30, Some("$L$3".to_owned()), false);
    new.locked = false;
    book.set_control(sheet, spin, new);
    for (name, locked, text_locked) in [("Locked off", true, true), ("Check on", true, false)] {
        let mut new = control(&book, sheet, name);
        (new.locked, new.text_locked) = (locked, text_locked);
        book.set_control(sheet, id(&book, sheet, name), new);
    }
    let list = id(&book, sheet, "List single");
    let mut new = control(&book, sheet, "List single");
    (new.range, new.picks) = (Some("$Z$2:$Z$4".to_owned()), Picks::Extended);
    book.set_control(sheet, list, new);
    let check = id(&book, sheet, "Check off");
    let Anchor::TwoCell {
        mut from, mut to, ..
    } = book.drawing(sheet, check).unwrap().anchor
    else {
        panic!("corners");
    };
    (from.row, to.row) = (from.row + 20, to.row + 20);
    let anchor = Anchor::TwoCell {
        from,
        to,
        follows: Follows::Stay,
        size: None,
    };
    book.set_drawing_anchor(sheet, check, anchor);
    let gone = id(&book, sheet, "Combo");
    book.remove_drawing(sheet, gone);
    let (again, path) = saved(&book, &fixture(), "controls-changed.xlsx");
    let now = all(&again, again.first_sheet());
    same(&now, &all(&book, sheet));
    assert_eq!(now.len(), 24);
    // Put back after that save, it is written whole again.
    let whole = zcel_io::load(&fixture()).unwrap().book;
    let (again, _) = saved(&whole, &path, "controls-put-back.xlsx");
    same(
        &all(&again, again.first_sheet()),
        &all(&whole, whole.first_sheet()),
    );
}

/// `from` with the drawing part changed.
fn with_drawing(from: &Path, name: &str, change: impl Fn(&str) -> String) -> PathBuf {
    use std::io::{Read, Write};
    let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(from).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(&to).unwrap());
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        let own = entry.name().unwrap().into_owned();
        if own == "xl/drawings/drawing1.xml" {
            bytes = change(std::str::from_utf8(&bytes).unwrap()).into_bytes();
        }
        let options = zip::write::SimpleFileOptions::default();
        out.start_file(own, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    to
}

/// Where the stand-ins in the drawing part are placed from one cell with a
/// size, as another program may write them, the controls are where the
/// sheet has them, so an option button is still in its group box.
#[test]
fn a_control_is_placed_by_the_sheet() {
    let path = with_drawing(&fixture(), "controls-one-cell.xlsx", |xml| {
        let mut out = xml.replace("xdr:twoCellAnchor", "xdr:oneCellAnchor");
        while let Some(start) = out.find("<xdr:to>") {
            let end = out.find("</xdr:to>").unwrap() + "</xdr:to>".len();
            out.replace_range(start..end, r#"<xdr:ext cx="9525" cy="9525"/>"#);
        }
        out
    });
    let was = zcel_io::load(&fixture()).unwrap().book;
    let mut book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    same(&all(&book, sheet), &all(&was, was.first_sheet()));
    // Moved, it is kept where it went.
    let spin = id(&book, sheet, "Spin");
    let Anchor::TwoCell {
        mut from,
        mut to,
        follows,
        size,
    } = book.drawing(sheet, spin).unwrap().anchor
    else {
        panic!("not between two cells");
    };
    (from.row, to.row) = (from.row + 3, to.row + 3);
    let anchor = Anchor::TwoCell {
        from,
        to,
        follows,
        size,
    };
    book.set_drawing_anchor(sheet, spin, anchor);
    let (again, _) = saved(&book, &path, "controls-one-cell-moved.xlsx");
    same(&all(&again, again.first_sheet()), &all(&book, sheet));
    assert_ne!(
        all(&book, sheet)["Spin"],
        all(&was, was.first_sheet())["Spin"]
    );
}

/// A control hidden in the Selection Pane is hidden in the file where
/// Excel looks for it, one written anew too, and is shown again.
#[test]
fn a_hidden_control_is_saved_hidden() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    let hidden = |book: &Book, sheet: SheetId| -> Vec<String> {
        let hidden = book.drawings(sheet).filter(|d| d.hidden);
        hidden.map(|d| d.name.clone()).collect()
    };
    assert!(hidden(&book, sheet).is_empty());
    let hide = |book: &mut Book, name: &str, hide: bool| {
        let mut drawing = book.drawing(sheet, id(book, sheet, name)).unwrap().clone();
        drawing.hidden = hide;
        book.set_drawing(sheet, drawing);
    };
    hide(&mut book, "Spin", true);
    hide(&mut book, "Check on", true);
    let copy = book.duplicate_sheet(sheet).unwrap();
    let (mut again, path) = saved(&book, &fixture(), "controls-hidden.xlsx");
    let sheets = again.sheet_ids();
    for sheet in [sheets[0], sheets[1]] {
        assert_eq!(
            hidden(&again, sheet).len(),
            2,
            "{:?}",
            hidden(&again, sheet)
        );
    }
    assert_eq!(hidden(&book, copy).len(), 2);
    let mut spin = again
        .drawing(sheets[0], id(&again, sheets[0], "Spin"))
        .unwrap()
        .clone();
    spin.hidden = false;
    again.set_drawing(sheets[0], spin);
    let (last, _) = saved(&again, &path, "controls-shown.xlsx");
    assert_eq!(hidden(&last, last.first_sheet()), ["Check on"]);
}

#[test]
fn a_copied_sheet_has_controls_of_its_own() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    let copy = book.duplicate_sheet(sheet).unwrap();
    assert_eq!(all(&book, copy).len(), 25);
    let at = id(&book, copy, "Spin");
    book.work_control(copy, at, Work::Value(45));
    assert_eq!(shown(&book, copy, "K12"), "45");
    assert_eq!(shown(&book, sheet, "K12"), "20");
    let (again, _) = saved(&book, &fixture(), "controls-copied.xlsx");
    let sheets = again.sheet_ids();
    same(&all(&again, sheets[0]), &all(&book, sheet));
    same(&all(&again, sheets[1]), &all(&book, copy));
}

#[test]
fn each_kind_is_pressed_part_by_part() {
    use zcel_core::control::ControlPart::{Item, Less, More, PageLess, PageMore, Thumb, Whole};
    let book = zcel_io::load(&fixture()).unwrap().book;
    let sheet = book.first_sheet();
    let part = |name: &str, size: (f64, f64), at: (f64, f64)| {
        let control = control(&book, sheet, name);
        assert_ne!(control.kind, ControlKind::Label);
        let items = book.control_items(sheet, &control).len();
        control.part_at(size, at, items)
    };
    assert_eq!(part("Check on", (120., 24.), (100., 12.)), Some(Whole));
    assert_eq!(part("Box one", (146., 93.), (70., 40.)), None);
    assert_eq!(part("Spin", (24., 48.), (12., 10.)), Some(Less));
    assert_eq!(part("Spin", (24., 48.), (12., 40.)), Some(More));
    let bar = |y| part("Scroll down", (21., 146.), (10., y));
    assert_eq!(bar(5.), Some(Less));
    assert_eq!(bar(25.), Some(PageLess));
    assert_eq!(bar(53.), Some(Thumb));
    assert_eq!(bar(100.), Some(PageMore));
    assert_eq!(bar(140.), Some(More));
    assert_eq!(part("List single", (120., 106.), (30., 20.)), Some(Item(2)));
    assert_eq!(part("List single", (120., 106.), (110., 100.)), Some(More));
}

/// Every control of a sheet given a list of a hundred thousand items of
/// its own: a control keeps as many as Excel's lists offer, and the sheet
/// a few lists' worth, not millions.
#[test]
fn lists_of_any_length_are_kept_up_to_what_a_list_offers() {
    use std::io::{Read, Write};
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("controls-long-lists.xlsx");
    let mut from = zip::ZipArchive::new(std::fs::File::open(fixture()).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let long = format!(
        r#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="List" sel="2"><itemLst>{}</itemLst></formControlPr>"#,
        r#"<item val="a"/>"#.repeat(100_000)
    );
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if name.starts_with("xl/ctrlProps/") {
            bytes = long.clone().into_bytes();
        }
        out.start_file(name, options).unwrap();
        out.write_all(&bytes).unwrap();
    }
    out.finish().unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    let sheet = book.first_sheet();
    let lists: Vec<usize> = book
        .drawings(sheet)
        .filter_map(|d| match &d.kind {
            DrawingKind::Control(control) => Some(control.items.len()),
            _ => None,
        })
        .collect();
    assert_eq!(lists.len(), 25);
    assert_eq!(lists[0], 32_767);
    assert!(lists.iter().sum::<usize>() <= 8 * 32_767, "{lists:?}");
}

/// Excel shows a control or an object twice whose shape has a number
/// another sheet's could have (seen with Excel 365 on the two files saved
/// here): each sheet has blocks of numbers of its own. The notes of a
/// copied sheet are written first, in a block that may not be.
#[test]
fn a_copied_sheet_with_notes_numbers_its_shapes_apart() {
    let objects =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metafiles/objects.xlsx");
    for (from, name) in [(fixture(), "controls"), (objects, "objects")] {
        let mut book = zcel_io::load(&from).unwrap().book;
        let sheet = book.first_sheet();
        let note = Note {
            text: "one".to_owned(),
            ..Note::default()
        };
        book.set_note(sheet, CellRef::new(1, 1), Some(note));
        let (mut book, from) = saved(&book, &from, &format!("{name}-note.xlsx"));
        book.duplicate_sheet(sheet).unwrap();
        let (_, path) = saved(&book, &from, &format!("{name}-note-copied.xlsx"));
        let blocks = ["1", "2"].map(|n| {
            let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            let mut part = zip.by_name(&format!("xl/worksheets/sheet{n}.xml")).unwrap();
            let mut xml = String::new();
            std::io::Read::read_to_string(&mut part, &mut xml).unwrap();
            let number = |rest: &str| rest.split('"').next()?.parse::<u32>().ok();
            let all = xml.split("shapeId=\"").skip(1).filter_map(number);
            all.map(|n| n / 1024).collect::<BTreeSet<_>>()
        });
        assert!(blocks.iter().all(|b| !b.is_empty()), "{name}");
        assert!(blocks[0].is_disjoint(&blocks[1]), "{name}: {blocks:?}");
    }
}
