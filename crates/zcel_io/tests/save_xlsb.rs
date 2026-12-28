//! Workbooks saved as .xlsb and read again are the same workbooks.

mod saved;

use saved::{Alike, fixture, part};
use zcel_core::{Book, CellRef};

/// The format says all that .xlsx does.
const ALIKE: Alike = Alike {
    input: str::to_owned,
    look: saved::without_font_numbers,
    code: str::to_owned,
};

#[test]
#[ignore = "reads what Excel made of the files"]
fn what_excel_reads() {
    saved::print_what_came_back("xlsb", &ALIKE);
}

#[test]
fn values_and_formulas_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let (found, all) = saved::all_differences(&saved::folder(&dir), "xlsb", &ALIKE);
    assert_eq!(found, saved::listed(LOSSES), "\n{}", all.join("\n"));
}

/// What is not the same, by kind and workbook.
const LOSSES: &[(&str, &[(&str, usize)])] = &[];

/// What is left out is said before it is written, whether the .xlsx it is
/// written from had it or the .xlsb it goes over.
#[test]
fn what_is_left_out_is_said_first() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsb");
    let left_out = |from: Option<&std::path::Path>, book: &Book| {
        let options = zcel_io::SaveOptions::default();
        let sheet = book.first_sheet();
        let made = zcel_io::prepare_with(book, sheet, &path, from, options).unwrap();
        made.left_out().to_vec()
    };
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=1+1").unwrap();
    assert_eq!(left_out(None, &book), Vec::<&str>::new());
    assert!(!path.exists());

    let from = fixture("excel-oracle/pictures-in-cells.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let all = left_out(Some(&from), &book);
    assert!(all.iter().any(|what| what.contains("pictures")), "{all:?}");
    let from = fixture("excel-oracle/pivot-tabular.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    assert_eq!(left_out(Some(&from), &book), Vec::<&str>::new());
}

/// A workbook opened from an .xlsb goes back into it: the second file says
/// what the first did, and nobody is told that it can only be read.
#[test]
fn a_file_is_saved_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let book = zcel_io::load(&fixture("twins/objects.xlsx")).unwrap().book;
    let path = dir.path().join("a.xlsb");
    let from = fixture("twins/objects.xlsx");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let mut loaded = zcel_io::load(&path).unwrap();
    let summary = loaded.report.summary().unwrap_or_default();
    assert!(!summary.contains("read only"), "{summary}");
    let sheet = loaded.book.first_sheet();
    let far = CellRef::new(500, 20);
    loaded.book.set_input(sheet, far, "=SUM(1,2)").unwrap();
    zcel_io::save(&loaded.book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let sheet = again.first_sheet();
    assert_eq!(again.input(sheet, far).as_deref(), Some("=SUM(1,2)"));
    assert_eq!(
        again.drawings(sheet).count(),
        book.drawings(book.first_sheet()).count()
    );
}

/// The macros go into the file as they are.
#[test]
fn macros_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("corpus/macros.xlsm");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let macros = |path: &std::path::Path| {
        let file = std::fs::File::open(path).unwrap();
        let mut zip = zip::ZipArchive::new(file).unwrap();
        let mut out = Vec::new();
        let mut entry = zip.by_name("xl/vbaProject.bin").unwrap();
        std::io::Read::read_to_end(&mut entry, &mut out).unwrap();
        out
    };
    assert!(!macros(&from).is_empty());
    assert_eq!(macros(&path), macros(&from));
}

/// A password to open encrypts the file as it does an .xlsx.
#[test]
fn a_password_opens_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret.xlsb");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "=1+1").unwrap();
    let password = zcel_io::Password::new("secret".to_owned());
    let options = zcel_io::SaveOptions {
        password: password.clone(),
        ..zcel_io::SaveOptions::default()
    };
    zcel_io::save_with(&book, sheet, &path, None, options).unwrap();
    assert!(zcel_io::load(&path).is_err());
    let again = zcel_io::load_with_password(&path, password.as_ref())
        .unwrap()
        .book;
    let input = again.input(again.first_sheet(), CellRef::new(0, 0));
    assert_eq!(input.as_deref(), Some("=1+1"));
}

/// The names other workbooks define are written with the cells they are
/// of, without which Excel refuses the file.
#[test]
fn names_of_other_books_keep_their_cells() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("links/links-src.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let back = dir.path().join("a.xlsx");
    let book = zcel_io::load(&path).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &back, Some(&path)).unwrap();
    let link = part(&back, "xl/externalLinks/externalLink1.xml");
    let pair = link.split(r#"name="Pair""#).nth(1).unwrap();
    let pair = pair.split('>').next().unwrap();
    assert!(pair.contains("!$A$1:$A$2"), "{link}");
}

/// Cells shown as checkboxes stay ones.
#[test]
fn checkboxes_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/cell-formats.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let boxes = |book: &Book| {
        let sheets = book.sheet_ids();
        let mut count = 0;
        for sheet in sheets {
            for row in 0..20 {
                for col in 0..8 {
                    let style = format!("{:?}", book.style_at(sheet, CellRef::new(row, col)));
                    count += usize::from(style.contains("checkbox: true"));
                }
            }
        }
        count
    };
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    assert!(boxes(&book) > 0);
    assert_eq!(boxes(&again), boxes(&book));
}

/// The records of a part: each a kind and how much follows, in seven bits
/// a byte.
fn records(part: &[u8]) -> Vec<(u16, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < part.len() {
        let mut kind = u16::from(part[at]);
        at += 1;
        if kind > 127 {
            kind = kind & 127 | u16::from(part[at]) << 7;
            at += 1;
        }
        let mut size = 0;
        for shift in [0, 7, 14, 21] {
            size |= usize::from(part[at] & 127) << shift;
            at += 1;
            if part[at - 1] < 128 {
                break;
            }
        }
        out.push((kind, &part[at..at + size]));
        at += size;
    }
    out
}

/// A control's `[1]!Macro` is the first of the list the workbook's part
/// has, where Excel puts the workbook itself last.
#[test]
fn other_books_are_before_the_workbook_itself() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("twins/controls.xls");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut part = Vec::new();
    let mut entry = zip.by_name("xl/workbook.bin").unwrap();
    std::io::Read::read_to_end(&mut entry, &mut part).unwrap();
    let kinds: Vec<u16> = records(&part).iter().map(|r| r.0).collect();
    let books: Vec<u16> = kinds
        .into_iter()
        .filter(|kind| [355, 357].contains(kind))
        .collect();
    assert_eq!(books, [355, 357]);
}

/// Excel closes itself over an array one of whose cells is not in the file:
/// those an .xlsx leaves out, which are empty text, are written too.
#[test]
fn every_cell_of_an_array_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("corpus/functions2.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let path = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut arrays = 0;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        if !name.starts_with("xl/worksheets/sheet") || !name.ends_with(".bin") {
            continue;
        }
        let mut part = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut part).unwrap();
        let number = |data: &[u8], at: usize| {
            u32::from_le_bytes(data[at * 4..at * 4 + 4].try_into().unwrap())
        };
        let mut cells = std::collections::HashSet::new();
        let mut ranges = Vec::new();
        let mut row = 0;
        for (kind, data) in records(&part) {
            match kind {
                0 => row = number(data, 0),
                1..=11 => assert!(cells.insert((row, number(data, 0)))),
                426 => ranges.push([0, 1, 2, 3].map(|i| number(data, i))),
                _ => {}
            }
        }
        arrays += ranges.len();
        for [r1, r2, c1, c2] in ranges {
            for row in r1..=r2 {
                for col in c1..=c2 {
                    assert!(cells.contains(&(row, col)), "{row} {col}");
                }
            }
        }
    }
    assert!(arrays > 10, "{arrays}");
}

/// Every part of a file, by name, with the `change`s made to it.
fn changed(from: &std::path::Path, to: &std::path::Path, change: impl Fn(&str, String) -> String) {
    let mut old = zip::ZipArchive::new(std::fs::File::open(from).unwrap()).unwrap();
    let mut new = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
    for i in 0..old.len() {
        let mut entry = old.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
        let bytes = match String::from_utf8(bytes) {
            Ok(text) => change(&name, text).into_bytes(),
            Err(kept) => kept.into_bytes(),
        };
        new.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut new, &bytes).unwrap();
    }
    new.finish().unwrap();
}

/// What the workbook part says of the file and of its names is there after
/// it was an .xlsb, in the bits Excel 365 has it in.
#[test]
fn what_a_workbook_says_of_itself_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let made = |name: &str| dir.path().join(name);
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "1").unwrap();
    book.define_name("Run", None, "=Sheet1!$A$1").unwrap();
    book.define_name("Told", None, "=Sheet1!$A$1").unwrap();
    zcel_io::save(&book, sheet, &made("plain.xlsx")).unwrap();
    let said = [
        r#"showObjects="placeholders""#,
        r#"updateLinks="always""#,
        r#"showBorderUnselectedTables="0""#,
        r#"promptedSolutions="1""#,
        r#"showInkAnnotation="0""#,
        r#"backupFile="1""#,
        r#"saveExternalLinkValues="0""#,
        r#"hidePivotFieldList="1""#,
        r#"publishItems="1""#,
        r#"checkCompatibility="1""#,
        r#"showPivotChartFilter="1""#,
        r#"autoCompressPictures="0""#,
    ];
    let of_run = [
        r#"xlm="1""#,
        r#"function="1""#,
        r#"shortcutKey="k""#,
        r#"customMenu="cm""#,
        r#"description="de""#,
        r#"help="he""#,
        r#"statusBar="sb""#,
    ];
    let of_told = [r#"publishToServer="1""#, r#"workbookParameter="1""#];
    let sharing = [
        r#"readOnlyRecommended="1""#,
        r#"userName="Tester""#,
        r#"algorithmName="SHA-512""#,
        r#"hashValue="FC3EwSjbfegNkfdA54TCRPgNiY65VMyu8WsJbBb3ScKglXH5ood3HNqx7UZRp+Qrdotq6A3Po1DEzVrKkGR9bg==""#,
        r#"saltValue="HHeuc0fiEzoN74PRvn03QA==""#,
        r#"spinCount="100000""#,
    ];
    changed(&made("plain.xlsx"), &made("said.xlsx"), |name, text| {
        if name != "xl/workbook.xml" {
            return text;
        }
        let start = text.find("<workbookPr").unwrap();
        let end = start + text[start..].find('>').unwrap() + 1;
        let (before, after) = (&text[..start], &text[end..]);
        let after = after
            .replace(
                r#"name="Run""#,
                &format!(r#"name="Run" {}"#, of_run.join(" ")),
            )
            .replace(
                r#"name="Told""#,
                &format!(r#"name="Told" {}"#, of_told.join(" ")),
            );
        format!(
            "{before}<fileSharing {}/><workbookPr {}/>{after}",
            sharing.join(" "),
            said.join(" ")
        )
    });
    let save = |from: &str, to: &str| {
        let book = zcel_io::load(&made(from)).unwrap().book;
        let options = zcel_io::SaveOptions::default();
        let (from, to) = (made(from), made(to));
        let made = zcel_io::prepare_with(&book, sheet, &to, Some(&from), options).unwrap();
        assert_eq!(made.left_out(), Vec::<&str>::new());
        made.write(&to).unwrap();
    };
    save("said.xlsx", "a.xlsb");
    let mut binary = Vec::new();
    let file = std::fs::File::open(made("a.xlsb")).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name("xl/workbook.bin").unwrap();
    std::io::Read::read_to_end(&mut entry, &mut binary).unwrap();
    let records = records(&binary);
    let data = |kind: u16| &records.iter().find(|(k, _)| *k == kind).unwrap().1;
    // As Excel writes those it knows one by one.
    assert_eq!(data(153)[..4], 0xBED4_u32.to_le_bytes());
    assert_eq!(data(548)[..8], [1, 0, 0, 0, 6, 0, 0, 0]);
    assert_eq!(data(676)[..6], [0xA0, 0x86, 1, 0, 1, 0]);
    // Excel does not open an .xlsx that says a name is a macro.
    save("a.xlsb", "back.xlsx");
    let back = part(&made("back.xlsx"), "xl/workbook.xml");
    assert!(back.contains("statusBar") && !back.contains("xlm="));
    save("a.xlsb", "back.xlsm");
    let back = part(&made("back.xlsm"), "xl/workbook.xml");
    let element = |start: &str| {
        let at = back
            .find(start)
            .unwrap_or_else(|| panic!("no {start} in {back}"));
        &back[at..at + back[at..].find('>').unwrap()]
    };
    for (start, all) in [
        ("<fileSharing", &sharing[..]),
        ("<workbookPr", &said[..]),
        (r#"<definedName name="Run""#, &of_run[..]),
        (r#"<definedName name="Told""#, &of_told[..]),
    ] {
        for one in all {
            assert!(element(start).contains(one), "{one} in {}", element(start));
        }
    }
}

/// What the format has no record for here is named in the question.
#[test]
fn small_things_left_out_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    let mut book = Book::new();
    let sheet = book.first_sheet();
    book.set_input(sheet, CellRef::new(0, 0), "x").unwrap();
    let plain = dir.path().join("plain.xlsx");
    zcel_io::save(&book, sheet, &plain).unwrap();
    changed(&plain, &path, |name, text| {
        match name {
        "xl/workbook.xml" => text.replace(
            "</workbook>",
            r#"<customWorkbookViews><customWorkbookView name="V" guid="none" windowWidth="1" windowHeight="1" activeSheetId="1"/></customWorkbookViews></workbook>"#,
        ),
        _ => text,
    }
    });
    let book = zcel_io::load(&path).unwrap().book;
    let to = dir.path().join("a.xlsb");
    let made = zcel_io::prepare_with(&book, sheet, &to, Some(&path), Default::default()).unwrap();
    assert!(
        made.left_out().contains(&"custom views"),
        "{:?}",
        made.left_out()
    );
}

/// The readings over the letters of a note are written and read.
#[test]
fn phonetic_guides_in_notes_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsx");
    changed(&fixture("twins/rules.xlsx"), &path, |name, text| {
        if name.starts_with("xl/comments") {
            let guide = r#"<rPh sb="0" eb="1"><t>a</t></rPh></text>"#;
            return text.replacen("</text>", guide, 1);
        }
        text
    });
    let book = zcel_io::load(&path).unwrap().book;
    let to = dir.path().join("a.xlsb");
    let sheet = book.first_sheet();
    let made = zcel_io::prepare_with(&book, sheet, &to, Some(&path), Default::default()).unwrap();
    assert_eq!(made.left_out(), &[] as &[&str]);
    made.write(&to).unwrap();
    let loaded = zcel_io::load(&to).unwrap();
    assert_eq!(loaded.report.summary(), None);
    let back = dir.path().join("back.xlsx");
    let sheet = loaded.book.first_sheet();
    let made =
        zcel_io::prepare_with(&loaded.book, sheet, &back, Some(&to), Default::default()).unwrap();
    made.write(&back).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&back).unwrap()).unwrap();
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().into_owned()).collect();
    let guided = names.iter().filter(|n| n.starts_with("xl/comments"));
    let guides: usize = guided
        .map(|name| {
            let mut text = String::new();
            let mut entry = zip.by_name(name).unwrap();
            std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
            text.matches(r#"<rPh sb="0" eb="1"><t>a</t></rPh>"#).count()
        })
        .sum();
    assert!(guides > 0, "{names:?}");
}

/// The pictures in cells go with the values that show them: none is left
/// in the file unseen.
#[test]
fn pictures_of_cells_are_not_left_in_the_file() {
    let from = fixture("excel-oracle/pictures-in-cells.xlsx");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.xlsb");
    let book = zcel_io::load(&from).unwrap().book;
    zcel_io::save_as(&book, book.first_sheet(), &path, Some(&from)).unwrap();
    let names = |path: &std::path::Path| -> Vec<String> {
        let zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
        let names = zip.file_names().map(|n| n.unwrap().into_owned());
        names.filter(|n| n.starts_with("xl/media/")).collect()
    };
    assert!(!names(&from).is_empty());
    assert_eq!(names(&path), Vec::<String>::new());
}

/// Excel takes no value of a data table that is not written as a formula's
/// is, a number in full and a text in its cell, for one: it shows `#VALUE!`
/// until the table is worked out again.
#[test]
fn values_of_data_tables_are_written_as_results() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.xlsx");
    changed(
        &fixture("excel-oracle/data-table-manual.xlsx"),
        &from,
        |name, text| match name {
            "xl/worksheets/sheet1.xml" => text.replace(
                r#"<c r="B4"><f>A1*2</f><v>20</v></c>"#,
                r#"<c r="B4" t="str"><f>IF(A1&gt;2,"big","small")</f><v>big</v></c>"#,
            ),
            _ => text,
        },
    );
    let book = zcel_io::load(&from).unwrap().book;
    let to = dir.path().join("a.xlsb");
    let sheet = book.first_sheet();
    let made = zcel_io::prepare_with(&book, sheet, &to, Some(&from), Default::default()).unwrap();
    made.write(&to).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&to).unwrap()).unwrap();
    let mut data = Vec::new();
    let mut entry = zip.by_name("xl/worksheets/sheet1.bin").unwrap();
    std::io::Read::read_to_end(&mut entry, &mut data).unwrap();
    let mut row = 0;
    let (mut texts, mut numbers) = (Vec::new(), Vec::new());
    for (kind, data) in records(&data) {
        let number = || u32::from_le_bytes(data[..4].try_into().unwrap());
        match kind {
            0 => row = number(),
            // B4 to B8, the formula and what the table has of it, and E5
            // to H5, all a table's.
            1..=11 if number() == 1 && (3..8).contains(&row) => texts.push(kind),
            1..=11 if number() > 3 && row == 4 => numbers.push(kind),
            146 => break,
            _ => {}
        }
    }
    assert_eq!((texts, numbers), (vec![8, 6, 6, 6, 6], vec![5; 4]));
}

/// A date a filter shows is written as Excel writes it: it refuses the
/// whole workbook for a record without the six bytes it does not use.
#[test]
fn dates_of_filters_are_as_long_as_excel_wants() {
    let dir = tempfile::tempdir().unwrap();
    let from = fixture("excel-oracle/date-filters.xlsx");
    let book = zcel_io::load(&from).unwrap().book;
    let to = dir.path().join("a.xlsb");
    zcel_io::save_as(&book, book.first_sheet(), &to, Some(&from)).unwrap();
    let date = |sheet: usize| {
        let name = format!("xl/worksheets/sheet{sheet}.bin");
        let bytes = saved::bytes(&to, &name);
        let all = records(&bytes);
        let (_, data) = all.iter().find(|(kind, _)| *kind == 175).unwrap();
        data.to_vec()
    };
    // All of 2024, and one second of a day.
    assert_eq!(
        date(1),
        [
            0xE8, 7, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]
    );
    assert_eq!(
        date(6),
        [
            0xE8, 7, 1, 0, 2, 0, 0, 0, 12, 0, 30, 0, 30, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0, 0
        ]
    );
}
