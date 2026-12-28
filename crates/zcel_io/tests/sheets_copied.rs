//! Copies of sheets keep what a sheet has in the file and zcel shows
//! nowhere: printer settings, ActiveX controls, queries, the records of
//! PivotTables. The parts are those Excel's own copies have (`Sheet.Copy`
//! of Excel 365 on the same files), but that Excel leaves a picture of an
//! ActiveX control and zcel the control.

mod saved;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use saved::fixture;
use zcel_core::{Anchor, Arrival, Book, DrawingKind, SheetId, SheetVisibility, SheetsCopied};
use zcel_io::SaveOptions;

type Zip = zip::ZipArchive<std::fs::File>;

fn text(zip: &mut Zip, name: &str) -> Option<String> {
    let mut out = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut out).ok()?;
    Some(out)
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let rest = tag.split(&format!(" {name}=\"")).nth(1)?;
    Some(rest.split('"').next()?.replace("&apos;", "'"))
}

fn tags<'a>(xml: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("<{name} ");
    (xml.match_indices(&open))
        .map(|(i, _)| &xml[i..i + xml[i..].find('>').unwrap()])
        .collect()
}

/// What `part` names: the id, the last word of the type, and where to, with
/// `*` before what is outside.
fn rels(zip: &mut Zip, part: &str) -> Vec<(String, String, String)> {
    let (dir, file) = part.rsplit_once('/').unwrap();
    let Some(xml) = text(zip, &format!("{dir}/_rels/{file}.rels")) else {
        return Vec::new();
    };
    let one = |tag: &&str| {
        let target = attribute(tag, "Target").unwrap();
        let kind = attribute(tag, "Type").unwrap();
        let target = if tag.contains("\"External\"") || target.starts_with('#') {
            format!("*{target}")
        } else if let Some(whole) = target.strip_prefix('/') {
            whole.to_owned()
        } else {
            let mut at: Vec<&str> = dir.split('/').collect();
            for step in target.split('/') {
                match step {
                    ".." => drop(at.pop()),
                    step => at.push(step),
                }
            }
            at.join("/")
        };
        let kind = kind.rsplit('/').next().unwrap().to_owned();
        (attribute(tag, "Id").unwrap(), kind, target)
    };
    tags(&xml, "Relationship").iter().map(one).collect()
}

/// Where the links of a package lead, in the order formulas number them.
fn links(zip: &mut Zip, workbook: &str, by_id: &HashMap<String, String>) -> Vec<String> {
    let mut lead = |tag: &&str| {
        let part = &by_id[&attribute(tag, "r:id").unwrap()];
        let to = rels(zip, part).into_iter().map(|r| r.2);
        to.min().unwrap_or_default()
    };
    let tags = tags(workbook, "externalReference");
    tags.iter().map(&mut lead).collect()
}

/// The kinds of the parts each sheet of a package leads to, with how many
/// there are, where the objects linked on it lead, and the parts that are the sheet's alone.
fn parts(path: &Path) -> HashMap<String, (BTreeMap<String, usize>, BTreeSet<String>)> {
    let mut zip = Zip::new(std::fs::File::open(path).unwrap()).unwrap();
    let there: BTreeSet<String> = (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect();
    let workbook = text(&mut zip, "xl/workbook.xml").unwrap();
    let by_id: HashMap<_, _> = (rels(&mut zip, "xl/workbook.xml").into_iter())
        .map(|(id, _, to)| (id, to))
        .collect();
    let links = links(&mut zip, &workbook, &by_id);
    let mut out = HashMap::new();
    for sheet in tags(&workbook, "sheet") {
        let mut next = vec![by_id[&attribute(sheet, "r:id").unwrap()].clone()];
        let mut own: BTreeSet<String> = next.iter().cloned().collect();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for object in tags(&text(&mut zip, &next[0]).unwrap(), "oleObject") {
            if let Some(link) = attribute(object, "link") {
                let (place, item) = link[1..].split_once(']').unwrap();
                let to = &links[place.parse::<usize>().unwrap() - 1];
                *kinds.entry(format!("{item} of {to}")).or_default() += 1;
            }
        }
        while let Some(part) = next.pop() {
            for (_, kind, to) in rels(&mut zip, &part) {
                if !to.starts_with('*') {
                    assert!(there.contains(&to), "{part} names {to}");
                }
                let shared = to.starts_with("xl/media/") || kind.starts_with("pivotCache");
                if !to.starts_with('*') && !shared && own.insert(to.clone()) {
                    next.push(to);
                }
                *kinds.entry(kind).or_default() += 1;
            }
        }
        out.insert(attribute(sheet, "name").unwrap(), (kinds, own));
    }
    out
}

/// Saves as the app does, which goes on with the book after it.
fn save(book: &mut Book, path: &Path, source: &Path) {
    let options = SaveOptions::default();
    let sheet = book.first_sheet();
    let file = zcel_io::prepare_with(book, sheet, path, Some(source), options).unwrap();
    assert_eq!(file.damaged(), &[] as &[String]);
    file.write(path).unwrap();
    file.remember_in(book);
    book.remember_saved_notes(book.note_snapshot());
}

fn named(book: &Book, name: &str) -> SheetId {
    let mut ids = book.sheet_ids().into_iter();
    ids.find(|s| book.sheet_name(*s) == name).unwrap()
}

/// What a sheet holds of what may get lost, in words.
fn held(book: &Book, sheet: SheetId) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for drawing in book.drawings(sheet) {
        let kind = match &drawing.kind {
            DrawingKind::Picture(_) => "picture".to_owned(),
            DrawingKind::Chart(c) => format!("chart of {} series", c.all_series().count()),
            DrawingKind::Control(c) => format!("{:?}", c.kind),
            DrawingKind::Slicer(s) => {
                let of = book.slicer_pivots(&s.cache).len();
                format!("slicer of {of}: {:?}", book.slicer_items(&s.cache, &[]))
            }
            DrawingKind::Timeline(t) => {
                let of = book.timeline_pivots(&t.cache).len();
                format!("timeline of {of}")
            }
            DrawingKind::Embedded(_) => "object".to_owned(),
            _ => "drawing".to_owned(),
        };
        // OpenDocument rounds lengths; the cell is enough.
        let at = match &drawing.anchor {
            Anchor::TwoCell { from, .. } | Anchor::OneCell { from, .. } => (from.row, from.col),
            _ => (0, 0),
        };
        out.push(format!("{kind} at {at:?}"));
    }
    for pivot in book.pivot_tables().iter().filter(|p| p.sheet == sheet) {
        out.push(format!(
            "pivot {} at {} of {:?} by {}",
            pivot.name,
            pivot.range,
            pivot.source,
            pivot.slicers.len()
        ));
    }
    for table in book.tables_on(sheet) {
        out.push(format!("table at {}", table.range));
    }
    let notes = book.notes(sheet).into_iter().flatten();
    out.extend(notes.map(|(at, n)| format!("note at {at}: {:?}", n.text)));
    out
}

const FILES: [&str; 9] = [
    "metafiles/objects.xlsx",
    "metafiles/embedded.xlsx",
    "metafiles/linked-objects.xlsx",
    "xlsb/views.xlsx",
    "xlsb/connections.xlsx",
    "xlsb/consolidated.xlsx",
    "excel-oracle/threads-src.xlsx",
    "excel-oracle/pictures.xlsx",
    "excel-oracle/header-pictures.xlsx",
];

/// Files with slicers and timelines; their names begin so.
fn sliced() -> Vec<String> {
    let dir = fixture("excel-oracle/pictures.xlsx");
    let files = std::fs::read_dir(dir.parent().unwrap()).unwrap();
    let mut names: Vec<String> = files
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with("slicers") || n.starts_with("timelines"))
        .filter(|n| n.ends_with(".xlsx"))
        .map(|n| format!("excel-oracle/{n}"))
        .collect();
    names.sort();
    assert!(names.len() > 4);
    names
}

/// `file` with a copy of each worksheet, and what each copy is called.
fn copied(file: &str) -> (Book, Vec<(SheetId, SheetId)>) {
    let mut book = zcel_io::load(&fixture(file)).unwrap().book;
    let sheets = book.sheet_ids();
    let pairs = (sheets.iter())
        .map(|s| (*s, book.duplicate_sheet(*s).unwrap()))
        .collect();
    (book, pairs)
}

#[test]
fn a_copy_has_the_parts_its_original_has() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let files = FILES.map(str::to_owned).into_iter().chain(sliced());
    for file in files {
        let (mut book, pairs) = copied(&file);
        let path = dir.path().join("copied.xlsx");
        let mut source = fixture(&file);
        for round in 0..3 {
            save(&mut book, &path, &source);
            source = path.clone();
            let parts = parts(&path);
            for (old, new) in &pairs {
                let (was, now) = (book.sheet_name(*old), book.sheet_name(*new));
                let (a, b) = (&parts[was], &parts[now]);
                if a.0 != b.0 {
                    wrong.push(format!("{file} {round} {now}: {:?} for {:?}", b.0, a.0));
                }
                let both: Vec<_> = a.1.intersection(&b.1).collect();
                if !both.is_empty() {
                    wrong.push(format!("{file} {round} {now} shares {both:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the sheets of the file at `path` have other than those of `book`,
/// which was just saved there.
fn differs(book: &Book, sheets: &[SheetId], path: &Path, what: &str) -> Vec<String> {
    let again = zcel_io::load(path).unwrap().book;
    let mut wrong = Vec::new();
    for sheet in sheets {
        let name = book.sheet_name(*sheet);
        let (was, now) = (held(book, *sheet), held(&again, named(&again, name)));
        if was != now {
            let one = |a: &[String], b: &[String]| -> Vec<String> {
                let gone = a.iter().filter(|x| !b.contains(x));
                gone.take(2).cloned().collect()
            };
            wrong.push(format!(
                "{what} {name}: {} for {}\n  lost {:?}\n  new {:?}",
                now.len(),
                was.len(),
                one(&was, &now),
                one(&now, &was)
            ));
        }
    }
    wrong
}

/// `file` in the format `kind`: what that keeps of it is what there is to
/// copy.
fn in_format(file: &str, kind: &str, dir: &Path) -> (Book, PathBuf) {
    let start = dir.join(format!("start.{kind}"));
    let read = zcel_io::load(&fixture(file)).unwrap().book;
    zcel_io::save_as(&read, read.first_sheet(), &start, Some(&fixture(file))).unwrap();
    (zcel_io::load(&start).unwrap().book, start)
}

#[test]
fn a_copy_outlives_its_original_in_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let files = FILES.map(str::to_owned).into_iter().chain(sliced());
    for file in files {
        for kind in ["xlsx", "xlsb", "xls", "ods"] {
            let (mut book, mut source) = in_format(&file, kind, dir.path());
            let first = book.sheet_ids()[0];
            let copies: Vec<SheetId> = (book.sheet_ids().into_iter())
                .map(|s| book.duplicate_sheet(s).unwrap())
                .collect();
            let path = dir.path().join(format!("copied.{kind}"));
            for round in 0..3 {
                save(&mut book, &path, &source);
                source = path.clone();
                let what = format!("{file} {kind} {round}");
                wrong.extend(differs(&book, &copies, &path, &what));
                if round == 0 {
                    book.remove_sheet(first).unwrap();
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Brings `sheets` of `from`, read from `file`, to the front of `to`.
fn brought(
    to: &mut Book,
    from: (&Book, &Path),
    path: &Path,
    sheets: &[SheetId],
    moved: bool,
) -> SheetsCopied {
    let (from, file) = from;
    let package = zcel_io::as_package(std::fs::read(file).unwrap(), None).unwrap();
    let parts = (sheets.iter())
        .filter_map(|s| Some((*s, zcel_io::carried_sheet(from, *s, Some(&package))?)))
        .collect();
    let arrival = Arrival {
        from,
        from_path: file.to_str().unwrap(),
        path: path.to_str(),
        moved,
        names: &HashMap::new(),
        parts: &parts,
    };
    to.bring_sheets(&arrival, sheets, 0).unwrap()
}

/// The workbook the sheets go to, which has drawings, notes and tables too.
const OTHER: &str = "excel-oracle/slicers-table.xlsx";

#[test]
fn sheets_moved_to_another_book_stay_whole_in_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let files = FILES.map(str::to_owned).into_iter().chain(sliced());
    for file in files {
        for kind in ["xlsx", "xlsb", "xls", "ods"] {
            let (mut to, there) = in_format(OTHER, kind, dir.path());
            let mut to_source = dir.path().join(format!("other.{kind}"));
            std::fs::rename(&there, &to_source).unwrap();
            // The file keeps no names of people, and would take the authors.
            let mut properties = to.properties().clone();
            properties.remove_personal = false;
            to.set_properties(properties);
            let (mut from, mut from_source) = in_format(&file, kind, dir.path());
            let to_path = dir.path().join(format!("taken.{kind}"));
            let from_path = dir.path().join(format!("left.{kind}"));

            // The first is moved, if one that shows stays behind.
            let ids = from.sheet_ids();
            let shows = |s: &SheetId| from.sheet_visibility(*s) == SheetVisibility::Visible;
            let moved = ids[1..].iter().any(shows);
            let made = brought(&mut to, (&from, &from_source), &to_path, &ids[..1], moved);
            let mut there: Vec<SheetId> = made.sheets.iter().map(|s| s.1).collect();
            let (old, new) = made.sheets[0];
            // What a slicer is of, and a PivotTable reads, may be elsewhere.
            let kinds = |of: Vec<String>| -> Vec<String> {
                let word = |s: String| s.split(' ').next().unwrap().to_owned();
                of.into_iter().map(word).collect()
            };
            if made.left.is_empty() {
                assert_eq!(
                    kinds(held(&from, old)),
                    kinds(held(&to, new)),
                    "{file} {kind}"
                );
            }
            if moved {
                let path = to_path.to_str().unwrap();
                from.give_sheets(&made.sheets, &to, path).unwrap();
            }
            // The rest is copied, together.
            let rest = from.sheet_ids();
            let made = brought(&mut to, (&from, &from_source), &to_path, &rest, false);
            there.extend(made.sheets.iter().map(|s| s.1));
            there.extend(to.sheet_ids().last());

            for round in 0..3 {
                save(&mut to, &to_path, &to_source);
                if kind == "xlsx" {
                    // Every part named is there, and every link.
                    parts(&to_path);
                }
                to_source.clone_from(&to_path);
                let what = format!("{file} {kind} {round} taken");
                wrong.extend(differs(&to, &there, &to_path, &what));
                save(&mut from, &from_path, &from_source);
                from_source.clone_from(&from_path);
                let what = format!("{file} {kind} {round} left");
                wrong.extend(differs(&from, &from.sheet_ids(), &from_path, &what));
                if round == 0 && moved && rest.len() > 1 {
                    let _ = from.remove_sheet(rest[0]);
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The parts of a sheet in a new workbook are those it had.
#[test]
fn a_sheet_in_a_new_book_has_the_parts_it_had() {
    let dir = tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    for file in FILES.map(str::to_owned).into_iter().chain(sliced()) {
        let source = fixture(&file);
        let from = zcel_io::load(&source).unwrap().book;
        let was = parts(&source);
        let package: Arc<[u8]> = std::fs::read(&source).unwrap().into();
        for sheet in from.sheet_ids() {
            // Excel takes no hidden one to a new workbook.
            if from.sheet_visibility(sheet) != SheetVisibility::Visible {
                continue;
            }
            let part = zcel_io::carried_sheet(&from, sheet, Some(&package)).unwrap();
            let arrival = Arrival {
                from: &from,
                from_path: source.to_str().unwrap(),
                path: None,
                moved: false,
                names: &HashMap::new(),
                parts: &HashMap::from([(sheet, part)]),
            };
            let (mut book, made) = Book::of_sheets(&arrival, &[sheet]).unwrap();
            assert_eq!(book.sheet_ids(), [made.sheets[0].1]);
            let path = dir.path().join("new.xlsx");
            let options = SaveOptions::default();
            let first = book.first_sheet();
            let file_of = zcel_io::prepare_with(&book, first, &path, None, options).unwrap();
            file_of.write(&path).unwrap();
            file_of.remember_in(&mut book);
            save(&mut book, &path.clone(), &path);
            let name = from.sheet_name(sheet);
            let mut had = was[name].0.clone();
            let has = &parts(&path)[name].0;
            // Slicers of a table left behind stay with it, and it is said.
            if made.left.iter().any(|what| what.contains("slicers")) {
                for kind in ["slicer", "timeline"] {
                    if !has.contains_key(kind) {
                        had.remove(kind);
                    }
                }
            }
            if *has != had {
                wrong.push(format!("{file} {name}: {has:?} for {had:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Writes the files `tools/oracle/windows/open-check.ps1` has Excel open,
/// into the folder `ZCEL_ORACLE_DIR` names.
#[test]
#[ignore = "writes files for Excel to open"]
fn write_copies_for_excel() {
    let dir = PathBuf::from(std::env::var_os("ZCEL_ORACLE_DIR").unwrap());
    for file in FILES.map(str::to_owned).into_iter().chain(sliced()) {
        let name = Path::new(&file).file_stem().unwrap().to_str().unwrap();
        for kind in ["xlsx", "xlsb", "xls"] {
            let (mut book, _) = copied(&file);
            save(
                &mut book,
                &dir.join(format!("{name}-copied.{kind}")),
                &fixture(&file),
            );
            // The first sheet, or all of them, in another workbook.
            let (from, source) = in_format(&file, kind, &dir);
            let (mut to, other) = in_format(OTHER, kind, &dir);
            let first = &from.sheet_ids()[..1];
            let path = dir.join(format!("{name}-taken.{kind}"));
            // `start` is the workbook they come to by now.
            let read = zcel_io::load(&fixture(&file)).unwrap().book;
            let from_file = dir.join(format!("{name}.{kind}"));
            let options = Some(fixture(&file));
            zcel_io::save_as(&read, read.first_sheet(), &from_file, options.as_deref()).unwrap();
            assert_eq!(source, other);
            let rest = &from.sheet_ids()[1..];
            brought(&mut to, (&from, &from_file), &path, first, false);
            if !rest.is_empty() {
                brought(&mut to, (&from, &from_file), &path, rest, false);
            }
            save(&mut to, &path, &other);
            std::fs::remove_file(&other).unwrap();
        }
    }
}

/// Both workbooks of a move, each saved three times, and sheets of damaged
/// files and files of other programs.
#[test]
#[ignore = "writes files for Excel to open"]
fn write_moves_for_excel() {
    let dir = PathBuf::from(std::env::var_os("ZCEL_ORACLE_DIR").unwrap());
    let work = tempfile::tempdir().unwrap();
    for file in FILES.map(str::to_owned).into_iter().chain(sliced()) {
        let name = Path::new(&file).file_stem().unwrap().to_str().unwrap();
        for kind in ["xlsx", "xlsb", "xls"] {
            let (mut to, there) = in_format(OTHER, kind, work.path());
            let other = work.path().join(format!("other.{kind}"));
            std::fs::rename(&there, &other).unwrap();
            let (mut from, source) = in_format(&file, kind, work.path());
            let sheets = from.sheet_ids();
            let shows = |s: &SheetId| from.sheet_visibility(*s) == SheetVisibility::Visible;
            if !sheets[1..].iter().any(shows) {
                from.add_sheet(None, None).unwrap();
            }
            let taken = dir.join(format!("{name}-moved.{kind}"));
            let left = dir.join(format!("{name}-left.{kind}"));
            let made = brought(&mut to, (&from, &source), &taken, &sheets[..1], true);
            from.give_sheets(&made.sheets, &to, taken.to_str().unwrap())
                .unwrap();
            save(&mut to, &taken, &other);
            save(&mut from, &left, &source);
            for _ in 0..2 {
                save(&mut to, &taken, &taken);
                save(&mut from, &left, &left);
            }
        }
    }
    let bare = without_styles(&work.path().join("bare.xlsx"));
    let upper = in_capitals(&work.path().join("upper.xlsx"));
    for from in [
        "excel-oracle/pictures.xlsx",
        "metafiles/objects.xlsx",
        OTHER,
    ] {
        let name = Path::new(from).file_stem().unwrap().to_str().unwrap();
        for (to, kind) in [(&bare, "bare"), (&upper, "upper")] {
            let out = dir.join(format!("{name}-to-{kind}.xlsx"));
            taken(&fixture(from), to, &out);
        }
    }
    for (i, lost) in LOST.iter().enumerate() {
        let from = without(lost, &work.path().join("damaged.xlsx"));
        taken(&from, &fixture(OTHER), &dir.join(format!("lost-{i}.xlsx")));
        let pictures = changed(
            "excel-oracle/pictures.xlsx",
            &work.path().join("damaged.xlsx"),
            &|name, bytes| {
                let goes = name.ends_with(lost) && !name.contains("workbook");
                (!goes || !name.starts_with("xl/")).then(|| (name.to_owned(), bytes))
            },
        );
        let out = dir.join(format!("lost-pictures-{i}.xlsx"));
        taken(&pictures, &fixture(OTHER), &out);
    }
}

/// A part by its name, or none.
type Part = Option<(String, Vec<u8>)>;

/// The file `name` with its parts put through `change`: other bytes, none,
/// or another name.
fn changed(name: &str, to: &Path, change: &dyn Fn(&str, Vec<u8>) -> Part) -> PathBuf {
    let mut zip = Zip::new(std::fs::File::open(fixture(name)).unwrap()).unwrap();
    let mut out = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let part = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        if let Some((part, bytes)) = change(&part, bytes) {
            out.start_file(part, options).unwrap();
            std::io::Write::write_all(&mut out, &bytes).unwrap();
        }
    }
    out.finish().unwrap();
    to.to_owned()
}

/// A workbook without styles.
fn without_styles(to: &Path) -> PathBuf {
    changed(OTHER, to, &|name, bytes| {
        let mut bytes = bytes;
        if name == "xl/styles.xml" {
            return None;
        }
        if name.starts_with("xl/tables/") {
            // The one that names a format of theirs.
            let xml = String::from_utf8(bytes).unwrap();
            bytes = xml.replace(r#" dataDxfId="0""#, "").into_bytes();
        }
        if name == "[Content_Types].xml" || name == "xl/_rels/workbook.xml.rels" {
            let xml = String::from_utf8(bytes).unwrap();
            let kept = xml
                .split_inclusive('>')
                .filter(|t| !t.contains("styles.xml"));
            bytes = kept.collect::<String>().into_bytes();
        }
        Some((name.to_owned(), bytes))
    })
}

/// A workbook whose images, sheets, drawings and tables are written with
/// capitals.
fn in_capitals(to: &Path) -> PathBuf {
    let upper = |s: &str| {
        s.replace("media/image", "media/IMAGE")
            .replace("worksheets/sheet", "worksheets/Sheet")
            .replace("_rels/sheet", "_rels/Sheet")
            .replace("_rels/drawing", "_rels/Drawing")
            .replace("drawings/drawing", "drawings/Drawing")
            .replace("tables/table", "tables/Table")
    };
    changed("excel-oracle/header-pictures.xlsx", to, &|name, bytes| {
        let text = name.ends_with(".xml") || name.ends_with(".rels") || name.ends_with(".vml");
        let bytes = match text {
            true => upper(&String::from_utf8(bytes).unwrap()).into_bytes(),
            false => bytes,
        };
        Some((upper(name), bytes))
    })
}

/// What the parts end with that a damaged file is without.
const LOST: [&str; 6] = [".bin", ".vml", ".png", ".emf", ".rels", "drawing1.xml"];

fn without(lost: &str, to: &Path) -> PathBuf {
    changed("metafiles/objects.xlsx", to, &|name, bytes| {
        let goes = name.ends_with(lost) && name.starts_with("xl/") && !name.contains("workbook");
        (!goes).then(|| (name.to_owned(), bytes))
    })
}

/// Copies the first sheet of `from` to a workbook read from `to` and saves
/// that twice.
fn taken(from: &Path, to: &Path, out: &Path) -> Book {
    let source = zcel_io::load(from).unwrap().book;
    let mut book = zcel_io::load(to).unwrap().book;
    let first = source.sheet_ids()[0];
    brought(&mut book, (&source, from), out, &[first], false);
    save(&mut book, out, to);
    save(&mut book, out, out);
    zcel_io::load(out).unwrap().book
}

fn part_names(path: &Path) -> Vec<String> {
    let mut zip = Zip::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
        .collect()
}

/// Styles are a part a file may lack, and other programs' do.
#[test]
fn a_file_without_styles_takes_a_sheet() {
    let dir = tempfile::tempdir().unwrap();
    let bare = without_styles(&dir.path().join("bare.xlsx"));
    let out = dir.path().join("out.xlsx");
    let book = taken(&fixture("excel-oracle/pictures.xlsx"), &bare, &out);
    assert!(book.sheet_ids().len() > 1);
}

/// What a damaged file says it has and has not is no reason not to save.
#[test]
fn a_sheet_whose_parts_are_missing_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    for lost in LOST {
        let from = without(lost, &dir.path().join("damaged.xlsx"));
        let out = dir.path().join("out.xlsx");
        let book = taken(&from, &fixture(OTHER), &out);
        nothing_dangles(&out, lost);
        assert!(book.sheet_ids().len() > 1, "{lost}");
        if lost == "drawing1.xml" {
            // No workbook that lacks this is saved over, copy or none.
            continue;
        }
        // A copy within the file.
        let mut book = zcel_io::load(&from).unwrap().book;
        let first = book.sheet_ids()[0];
        book.duplicate_sheet(first).unwrap();
        let options = SaveOptions::default();
        zcel_io::prepare_with(&book, first, &out, Some(&from), options)
            .unwrap_or_else(|e| panic!("{lost}: {e}"));
    }
}

/// Caches that name themselves and one another, which no program writes.
#[test]
fn caches_that_go_round_in_circles_end() {
    let dir = tempfile::tempdir().unwrap();
    let from = changed(
        "corpus/pivot.xlsx",
        &dir.path().join("circles.xlsx"),
        &|name, bytes| {
            let mut bytes = bytes;
            if name.starts_with("xl/pivotCache/_rels/") {
                let xml = String::from_utf8(bytes).unwrap();
                let rel = |n: usize| {
                    format!(
                        r#"<Relationship Id="round{n}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/pivotCacheDefinition" Target="pivotCacheDefinition1.xml"/>"#
                    )
                };
                let more = (0..9).map(rel).collect::<String>() + "</Relationships>";
                bytes = xml.replace("</Relationships>", &more).into_bytes();
            }
            Some((name.to_owned(), bytes))
        },
    );
    let source = zcel_io::load(&from).unwrap().book;
    let pivot = source.pivot_tables()[0].sheet;
    let mut book = zcel_io::load(&fixture(OTHER)).unwrap().book;
    let out = dir.path().join("out.xlsx");
    brought(&mut book, (&source, &from), &out, &[pivot], false);
    save(&mut book, &out, &fixture(OTHER));
    let back = zcel_io::load(&out).unwrap().book;
    assert_eq!(back.pivot_tables().len(), 1);
}

/// A sheet of very many parts and one of another workbook that has as many.
#[test]
fn very_many_parts_come_in_a_moment() {
    let dir = tempfile::tempdir().unwrap();
    let many = |to: &str| {
        let mut n = 0;
        let mut rels = String::new();
        for i in 0..1000 {
            rels += &format!(
                r#"<Relationship Id="more{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/customProperty" Target="../customProperty/item{i}.bin"/>"#
            );
        }
        let to = dir.path().join(to);
        let mut zip = Zip::new(std::fs::File::open(fixture(OTHER)).unwrap()).unwrap();
        let mut out = zip::ZipWriter::new(std::fs::File::create(&to).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let part = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if part.starts_with("xl/worksheets/_rels/") {
                n += 1;
                let xml = String::from_utf8(bytes).unwrap();
                let end = format!("{rels}</Relationships>");
                bytes = xml.replace("</Relationships>", &end).into_bytes();
            }
            out.start_file(part, options).unwrap();
            std::io::Write::write_all(&mut out, &bytes).unwrap();
        }
        for i in 0..1000 {
            out.start_file(format!("xl/customProperty/item{i}.bin"), options)
                .unwrap();
            std::io::Write::write_all(&mut out, format!("{i}").as_bytes()).unwrap();
        }
        out.finish().unwrap();
        assert!(n > 0);
        to
    };
    let (from, to) = (many("from.xlsx"), many("to.xlsx"));
    let start = std::time::Instant::now();
    taken(&from, &to, &dir.path().join("out.xlsx"));
    let took = start.elapsed();
    eprintln!("2,000 parts in {took:?}");
    assert!(took.as_secs() < 60, "{took:?}");
}

/// Fails if a sheet or a legacy drawing names a relationship it has not,
/// for which Excel refuses the whole file.
fn nothing_dangles(path: &Path, what: &str) {
    let mut zip = Zip::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = |name: &str| {
        let mut out = String::new();
        let mut entry = zip.by_name(name).ok()?;
        entry.read_to_string(&mut out).ok()?;
        Some(out)
    };
    for name in part_names(path) {
        let Some((dir, file)) = name.rsplit_once('/') else {
            continue;
        };
        let key = match dir {
            "xl/worksheets" => " r:id=\"",
            "xl/drawings" if file.ends_with(".vml") => " o:relid=\"",
            _ => continue,
        };
        let rels = text(&format!("{dir}/_rels/{file}.rels")).unwrap_or_default();
        let xml = text(&name).unwrap();
        for (at, _) in xml.match_indices(key) {
            let id = xml[at + key.len()..].split('"').next().unwrap();
            let there = rels.contains(&format!(" Id=\"{id}\""));
            assert!(there, "{what}: {name} names {id}");
        }
    }
}

/// A package's names are the same whatever their case: Excel calls one with
/// two such parts damaged.
#[test]
fn no_two_parts_have_one_name_in_another_case() {
    let dir = tempfile::tempdir().unwrap();
    let to = in_capitals(&dir.path().join("upper.xlsx"));
    let out = dir.path().join("out.xlsx");
    for from in [
        "excel-oracle/pictures.xlsx",
        "metafiles/objects.xlsx",
        OTHER,
    ] {
        taken(&fixture(from), &to, &out);
        let mut names = part_names(&out);
        let count = names.len();
        names.iter_mut().for_each(|n| *n = n.to_lowercase());
        names.sort();
        names.dedup();
        assert_eq!(names.len(), count, "{from}");
        parts(&out);
    }
}
