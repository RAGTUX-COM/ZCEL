//! No workbook in the repository says who made it or on whose computer.
//! Excel stamps the account's name and the folder a file was saved in;
//! `tools/oracle/windows/scrub.py` takes them out (see "Clean fixtures" in
//! `tools/oracle/README.md`).

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// The names a fixture may give: nobody, the placeholder, zcel itself and
/// the library that wrote some of them. `scrub.py` has the same.
const NOBODY: [&str; 4] = ["", "Excel User", "zcel", "openpyxl"];

const WORKBOOKS: [&str; 9] = [
    "xlsx", "xlsm", "xltx", "xltm", "xlam", "xlsb", "xls", "xlt", "ods",
];

/// Where files name people: the end of the part's path that holds them,
/// what comes before the name and what ends it.
const PEOPLE: [(&str, &str, char); 15] = [
    ("docProps/core.xml", "<dc:creator>", '<'),
    ("docProps/core.xml", "<cp:lastModifiedBy>", '<'),
    ("docProps/app.xml", "<Company>", '<'),
    ("docProps/app.xml", "<Manager>", '<'),
    ("meta.xml", "<dc:creator>", '<'),
    ("meta.xml", "<meta:initial-creator>", '<'),
    ("meta.xml", "<meta:printed-by>", '<'),
    ("content.xml", "<dc:creator>", '<'),
    ("styles.xml", "<dc:creator>", '<'),
    // Not people, but whose computer it was: LibreOffice's printer.
    (
        "settings.xml",
        "config:name=\"PrinterName\" config:type=\"string\">",
        '<',
    ),
    (
        "settings.xml",
        "config:name=\"PrinterSetup\" config:type=\"base64Binary\">",
        '<',
    ),
    (".xml", " refreshedBy=\"", '"'),
    ("person.xml", " displayName=\"", '"'),
    (".xml", "<author>", '<'),
    ("userNames.xml", " userName=\"", '"'),
];

/// The files under `dir` to look into: every workbook, and whatever else
/// is in a folder of fixtures.
fn files(dir: &Path, fixtures: bool, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if !name.starts_with('.') && name != "target" && name != "_local" {
                files(&path, fixtures || name == "fixtures", out);
            }
        } else if fixtures
            || path
                .extension()
                .is_some_and(|e| WORKBOOKS.iter().any(|w| e.eq_ignore_ascii_case(w)))
        {
            out.push(path);
        }
    }
}

/// The folder of a user that `text` names, if it does: `\Users\<name>\`,
/// `/home/<name>/`, or `-Users-<name>-`, as some programs flatten a path.
fn user_folder(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let starts: [(&str, &[char]); 6] = [
        ("\\users\\", &['\\', '/']),
        ("/users/", &['\\', '/']),
        ("\\users/", &['\\', '/']),
        ("/users\\", &['\\', '/']),
        ("/home/", &['/']),
        ("-users-", &['-']),
    ];
    for (start, ends) in starts {
        for (at, _) in lower.match_indices(start) {
            let rest = &text[at + start.len()..];
            let name: String = rest
                .chars()
                .take(64)
                .take_while(|c| !ends.contains(c) && !"\"'<>|\0\n".contains(*c))
                .collect();
            if !name.is_empty() && rest[name.len()..].starts_with(ends) {
                return Some(format!("{start}{name}"));
            }
        }
    }
    None
}

/// What is wrong with the bytes of `part`, looking into packages.
fn check(part: &str, data: &[u8], found: &mut Vec<String>) {
    if data.starts_with(b"PK\x03\x04") {
        let mut zip = zip::ZipArchive::new(Cursor::new(data)).unwrap();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let name = format!("{part}: {}", entry.name().unwrap());
            let mut inside = Vec::new();
            entry.read_to_end(&mut inside).unwrap();
            check(&name, &inside, found);
        }
        return;
    }
    let bytes = String::from_utf8_lossy(data).into_owned();
    // Text of two bytes a character may start at either of them.
    let wide = |start: usize| {
        let units: Vec<u16> = data
            .get(start..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    };
    for text in [&bytes, &wide(0), &wide(1)] {
        if let Some(folder) = user_folder(text) {
            found.push(format!("{part}: a path in a user's folder, {folder}"));
        }
    }
    for (place, before, end) in PEOPLE {
        if !part.ends_with(place) {
            continue;
        }
        for (at, _) in bytes.match_indices(before) {
            let name = bytes[at + before.len()..].split(end).next().unwrap();
            // The author of a threaded comment's note is the thread's id.
            if !NOBODY.contains(&name) && !name.starts_with("tc={") {
                found.push(format!("{part}: a name after {before}, {name}"));
            }
        }
    }
    if let Some(name) = xls_user(data)
        && !NOBODY.contains(&name.as_str())
    {
        found.push(format!("{part}: a name in its WRITEACCESS record, {name}"));
    }
}

/// Who an `.xls` says had it open: its WRITEACCESS record, 112 bytes of a
/// name padded with spaces, after its length and the width of its letters.
/// Excel 5.0 and 95 have the length in one byte and no width.
fn xls_user(data: &[u8]) -> Option<String> {
    if !data.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return None;
    }
    let head = [0x5C, 0x00, 0x70, 0x00];
    let at = data.windows(4).position(|w| w == head)? + 4;
    let size = usize::from(*data.get(at)?);
    let start = if *data.get(at + 1)? == 0 {
        at + 3
    } else {
        at + 1
    };
    let name = data.get(start..start + size)?;
    Some(String::from_utf8_lossy(name).trim_end().to_owned())
}

#[test]
fn no_fixture_names_a_person_or_a_users_folder() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut all = Vec::new();
    files(&root, false, &mut all);
    assert!(
        all.len() > 400,
        "the fixtures were not found: {}",
        all.len()
    );
    let mut found = Vec::new();
    for path in all {
        let name = path.strip_prefix(&root).unwrap().display().to_string();
        check(&name, &std::fs::read(&path).unwrap(), &mut found);
    }
    assert!(
        found.is_empty(),
        "run tools/oracle/windows/scrub.py on these:\n{}",
        found.join("\n")
    );
}

#[test]
fn names_and_folders_are_found_wherever_they_are() {
    let wrong = |part: &str, data: &[u8]| {
        let mut found = Vec::new();
        check(part, data, &mut found);
        found.len()
    };
    assert_eq!(wrong("a.xml", br"C:\Users\someone\a.xlsx"), 1);
    assert_eq!(wrong("a.rels", b"file:///home/someone/a.xlsx"), 1);
    assert_eq!(wrong("a.rels", b"/tmp/-Users-someone-work/a.xlsx"), 1);
    assert_eq!(wrong("a.xml", br"C:\oracle\ and /Users/ alone"), 0);
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let mut data = vec![7];
    data.extend(wide(r"C:\Users\someone\a"));
    assert_eq!(wrong("a.bin", &data), 1);
    assert_eq!(wrong("a.bin", &data[1..]), 1);
    let core = "docProps/core.xml";
    assert_eq!(wrong(core, b"<dc:creator>Someone</dc:creator>"), 1);
    assert_eq!(wrong(core, b"<dc:creator>Excel User</dc:creator>"), 0);
    // The record of Excel 97 and that of Excel 95.
    for head in [&[7, 0, 0][..], &[7]] {
        let mut xls = vec![0xD0, 0xCF, 0x11, 0xE0, 0x5C, 0x00, 0x70, 0x00];
        xls.extend(head);
        xls.extend(b"Someone   ");
        assert_eq!(xls_user(&xls).as_deref(), Some("Someone"));
    }
    let cache = "xl/pivotCache/pivotCacheDefinition1.xml";
    assert_eq!(wrong(cache, br#"<a refreshedBy="Someone"/>"#), 1);
}
