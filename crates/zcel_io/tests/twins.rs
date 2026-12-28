//! Workbooks Excel saved as .xlsx and again in the older and the binary
//! formats (`tools/oracle/windows/make-other-formats.ps1`): each loads
//! into the book its .xlsx twin does. The books are compared as zcel
//! writes them, part by part, which holds everything zcel keeps.

use std::io::Read;
use std::path::{Path, PathBuf};

use zcel_core::Book;

fn twin(name: &str) -> PathBuf {
    std::env::var_os("ZCEL_TWINS")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/twins"),
            PathBuf::from,
        )
        .join(name)
}

fn load(name: &str) -> Book {
    let loaded = zcel_io::load(&twin(name)).unwrap();
    println!("{name}: {:?}", loaded.report.warnings());
    loaded.book
}

/// The parts of the workbook zcel writes for `book` from nothing, without
/// what the file it came from holds beside.
fn parts(book: &Book) -> Vec<(String, String)> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.xlsx");
    zcel_io::save_from(
        book,
        book.first_sheet(),
        &path,
        &[],
        zcel_io::SaveOptions::default(),
    )
    .unwrap();
    parts_of(&path)
}

fn parts_of(path: &Path) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        // The document's properties hold when it was saved.
        if !name.starts_with("docProps/") {
            // Excel ends a note's lines with two characters in .xlsx, which
            // XML reads as one.
            let mut xml = String::from_utf8_lossy(&data).replace("\r\n", "\n");
            xml = xml.replace(
                r#" xmlns:xr9="http://schemas.microsoft.com/office/spreadsheetml/2016/revision9""#,
                "",
            );
            // How far letters go below the line, which Excel measures.
            for space in [
                r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14ac="http://schemas.microsoft.com/office/spreadsheetml/2009/9/ac" mc:Ignorable="x14ac""#,
                r#" x14ac:dyDescent="0.25""#,
            ] {
                xml = xml.replace(space, "");
            }
            // Excel places a note's box anew for each file, a pixel off.
            while let Some(start) = xml.find("<x:Anchor>") {
                let end = xml[start..].find("</x:Anchor>").unwrap() + 11;
                xml.replace_range(start..start + end, "");
            }
            // The .xlsx files' authors were given another name nobody has
            // (`scrub.py`), which a binary file has no room for.
            if name.starts_with("xl/comments") {
                let start = xml.find("<authors>").unwrap();
                let end = xml.find("</authors>").unwrap();
                xml.replace_range(start..end, "");
                xml = xml.replace(r#" authorId="0""#, "");
                xml = xml.replace(r#" authorId="1""#, "");
            }
            out.push((name, xml));
        }
    }
    out.sort();
    out
}

/// The elements of `a` and `b` from their first difference on.
fn difference(a: &str, b: &str) -> Option<String> {
    let split = |s: &str| -> Vec<String> { s.split_inclusive('>').map(str::to_owned).collect() };
    let (a, b) = (split(a), split(b));
    let at = (0..a.len().max(b.len())).find(|&i| a.get(i) != b.get(i))?;
    let piece = |v: &[String]| v[at.saturating_sub(4).min(v.len())..(at + 6).min(v.len())].concat();
    Some(format!("  xlsx: {}\n  twin: {}", piece(&a), piece(&b)))
}

/// Every part in which the book of `name` differs from the .xlsx one's.
fn differences(name: &str) -> Vec<String> {
    // An older format holds less, so Excel read it again and saved the
    // twin from that.
    let own = format!("{name}.xlsx");
    let mut ours = parts(&load(&if twin(&own).exists() {
        own
    } else {
        format!("{}.xlsx", name.split('.').next().unwrap())
    }));
    let mut theirs = parts(&load(name));
    let objects = [
        "formulas.xls",
        "objects.xls",
        "formulas95.xls",
        "objects95.xls",
    ];
    if objects.contains(&name) && std::env::var_os("ZCEL_TWINS").is_none() {
        without_objects(&mut ours);
        without_objects(&mut theirs);
    }
    if name.ends_with(".xls") {
        // The theme Excel puts in an .xls file does not say its family.
        for (part, xml) in &mut ours {
            if part.starts_with("xl/theme/")
                && let Some(start) = xml.rfind("<a:extLst>")
            {
                let end = xml.rfind("</a:extLst>").unwrap() + "</a:extLst>".len();
                xml.replace_range(start..end, "");
            }
        }
    }
    if name == "looks.xls" {
        // Two rows as high as their text, which Excel measured again as it
        // made the twin.
        for (_, xml) in &mut theirs {
            for height in ["29.25", "58.5"] {
                *xml = xml.replace(&format!(r#" ht="{height}" customHeight="1""#), "");
            }
        }
    }
    if name == "lines95.xls" {
        // A sheet scrolled to its end, which was sooner in Excel 5.0/95.
        for (_, xml) in &mut ours {
            *xml = xml.replace(r#""A65536""#, r#""A16384""#);
        }
    }
    if name.ends_with("95.xls") {
        as_newer_ones(&mut ours);
        as_newer_ones(&mut theirs);
    }
    if name.ends_with(".ods") {
        for (_, xml) in ours.iter_mut().chain(&mut theirs) {
            as_ods(xml);
        }
        for parts in [&mut ours, &mut theirs] {
            with_looks(parts);
            // Excel gives a file that has none the theme it has for new
            // workbooks now, and zcel the one it has.
            parts.retain(|(name, _)| name != "xl/theme/theme1.xml");
        }
    }
    if name == "rules.ods" {
        // Excel writes both and does not read them again: a list with
        // quotes in it and a row's break.
        for (_, xml) in &mut theirs {
            cut(
                xml,
                r#"<dataValidation type="list" allowBlank="1" showInputMessage="1" showErrorMessage="1" promptTitle="#,
                "</dataValidation>",
            );
            *xml = xml.replace(
                r#"<dataValidations count="5">"#,
                r#"<dataValidations count="4">"#,
            );
            cut(xml, "<rowBreaks ", "</rowBreaks>");
        }
        // Excel numbers the named styles in an order of its own.
        for parts in [&mut ours, &mut theirs] {
            let styles = parts.iter_mut().find(|p| p.0 == "xl/styles.xml");
            with_named_styles(&mut styles.unwrap().1);
        }
        // The runs of its notes, of which some look the same.
        for (part, xml) in ours.iter_mut().chain(&mut theirs) {
            if part.starts_with("xl/comments") {
                cut(xml, "<rPr>", "</rPr>");
                for piece in ["<r>", "</r>", "<t>", "</t>", r#"<t xml:space="preserve">"#] {
                    *xml = xml.replace(piece, "");
                }
            }
        }
    }
    if let Some(dir) = std::env::var_os("ZCEL_TWINS_OUT") {
        for (side, parts) in [("a", &ours), ("b", &theirs)] {
            let dir = Path::new(&dir).join(name).join(side);
            std::fs::create_dir_all(&dir).unwrap();
            for (part, xml) in parts {
                let xml = xml.replace('>', ">\n");
                std::fs::write(dir.join(part.replace('/', "_")), xml).unwrap();
            }
        }
    }
    let names =
        |parts: &[(String, String)]| -> Vec<String> { parts.iter().map(|p| p.0.clone()).collect() };
    let mut out = Vec::new();
    if names(&ours) != names(&theirs) {
        out.push(format!("{:?}\n{:?}", names(&ours), names(&theirs)));
    }
    for (part, xml) in &ours {
        if let Some((_, other)) = theirs.iter().find(|p| p.0 == *part)
            && let Some(difference) = difference(xml, other)
        {
            out.push(format!("{part}\n{difference}"));
        }
    }
    out
}

/// Without what a workbook of Excel 5.0/95 has no place for and Excel
/// gives the twin of its own: its theme, with the workbook's font from it,
/// and the mark that personal information is left out. And without what
/// zcel reads otherwise: two colours that Excel put beside the old ones in
/// a record for newer versions, and the heights Excel measured again.
fn as_newer_ones(parts: &mut Vec<(String, String)>) {
    parts.retain(|(name, _)| name != "xl/theme/theme1.xml");
    for (part, xml) in parts {
        for (from, to) in [
            (r#"<scheme val="minor"/>"#, ""),
            (r#" filterPrivacy="1""#, ""),
            ("FF006100", "FF008000"),
            ("FF00B0F0", "FF00CCFF"),
        ] {
            *xml = xml.replace(from, to);
        }
        if part.starts_with("xl/comments") {
            // Excel says one or the other of the notes' font.
            for more in [r#"<family val="2"/>"#, r#"<charset val="1"/>"#] {
                *xml = xml.replace(more, "");
            }
        }
        if part == "xl/sharedStrings.xml" {
            *xml = xml.replace(r#"<color theme="1"/>"#, "");
        }
        for height in ["29.25", "58.5", "30.75", "33.75"] {
            *xml = xml.replace(&format!(r#" ht="{height}" customHeight="1""#), "");
        }
    }
}

/// Without what Excel makes of an .ods file by the screen it was opened
/// on, or adds to every file: widths and heights, which are lengths in the
/// file and pixels in Excel, and the places in a drawing's boxes.
fn as_ods(xml: &mut String) {
    for name in [
        "defaultColWidth",
        "defaultRowHeight",
        "width",
        "ht",
        "customHeight",
        "customWidth",
        // Which it says of its own styles when they are not as it has them.
        "customBuiltin",
        "filterPrivacy",
    ] {
        without(xml, name);
    }
    for name in ["margin-left:", "margin-top:", "width:", "height:"] {
        while let Some(start) = xml.find(name) {
            let end = start + xml[start..].find(';').unwrap() + 1;
            xml.replace_range(start..end, "");
        }
    }
    // Which LibreOffice's and Excel's own .ods files do not say.
    *xml = xml
        .replace(r#" builtinId="8""#, "")
        .replace(r#" filterVal="8""#, "");
    // Where to fit the pages when they are not to be fitted.
    *xml = xml.replace(r#" fitToWidth="0" fitToHeight="0""#, "");
    // Columns of which only the width was said.
    if let Some((before, rest)) = xml.split_once("<cols>")
        && let Some((columns, after)) = rest.split_once("</cols>")
    {
        let columns: String = columns
            .split_inclusive("/>")
            .filter(|c| {
                [" hidden=", " style=", " outlineLevel=", " collapsed="]
                    .iter()
                    .any(|name| c.contains(name))
            })
            .collect();
        *xml = format!("{before}{columns}{after}");
    }
}

/// Takes the attribute `name` out, wherever it stands.
fn without(xml: &mut String, name: &str) {
    let before = format!(" {name}=\"");
    while let Some(start) = xml.find(&before) {
        let value = start + before.len();
        let end = value + xml[value..].find('"').unwrap() + 1;
        xml.replace_range(start..end, "");
    }
}

/// Puts each conditional format's looks into it, and all of them in one
/// order: Excel numbers them as it comes upon them.
fn with_looks(parts: &mut [(String, String)]) {
    let styles = parts
        .iter_mut()
        .find(|p| p.0 == "xl/styles.xml")
        .map(|p| &mut p.1)
        .unwrap();
    // Excel says the kind of font of looks that name no font.
    let looks: Vec<String> = pieces(styles, "<dxf>", "</dxf>")
        .iter()
        .map(|look| look.replace(r#"<family val="2"/>"#, ""))
        .collect();
    if let Some((before, rest)) = styles.split_once("<dxfs")
        && let Some((_, after)) = rest.split_once("</dxfs>")
    {
        *styles = format!("{before}{after}");
    }
    for (name, xml) in parts {
        if !name.starts_with("xl/worksheets/sheet") {
            continue;
        }
        let formats = pieces(xml, "<conditionalFormatting ", "</conditionalFormatting>");
        let mut rules: Vec<String> = Vec::new();
        for format in formats {
            *xml = xml.replace(&format, "");
            let mut format = format;
            without(&mut format, "priority");
            for (i, look) in looks.iter().enumerate() {
                format = format.replace(&format!(r#" dxfId="{i}""#), look);
            }
            rules.push(format);
        }
        rules.sort();
        xml.push_str(&rules.concat());
    }
}

/// The pieces of `xml` from a `from` to the `to` after it.
fn pieces(xml: &str, from: &str, to: &str) -> Vec<String> {
    xml.match_indices(from)
        .map(|(at, _)| {
            let end = at + xml[at..].find(to).unwrap() + to.len();
            xml[at..end].to_owned()
        })
        .collect()
}

/// Puts the named styles in the order of their names, each with its look,
/// and says the fonts where they are used.
fn with_named_styles(styles: &mut String) {
    let fonts = pieces(styles, "<font>", "</font>");
    cut(styles, "<fonts ", "</fonts>");
    for (i, font) in fonts.iter().enumerate() {
        *styles = styles.replace(&format!(r#" fontId="{i}""#), font);
    }
    let looks = pieces(styles, "<cellStyleXfs ", "</cellStyleXfs>").concat();
    let looks = pieces(&looks, "<xf ", "/>");
    cut(styles, "<cellStyleXfs ", "</cellStyleXfs>");
    let mut names = pieces(styles, "<cellStyle ", "/>");
    cut(styles, "<cellStyles ", "</cellStyles>");
    assert_eq!(names.len(), looks.len());
    for (i, look) in looks.iter().enumerate() {
        let number = format!(r#" xfId="{i}""#);
        let name = names.iter_mut().find(|n| n.contains(&number)).unwrap();
        *name = name.replace(&number, "");
        *styles = styles.replace(&number, name);
        name.push_str(look);
    }
    names.sort();
    styles.push_str(&names.concat());
}

/// Without tables, charts and pictures, which zcel says it does not read
/// from an .xls file, and the parts that name them.
fn without_objects(parts: &mut Vec<(String, String)>) {
    parts.retain(|(name, _)| {
        !["xl/tables/", "xl/charts/", "xl/drawings/", "xl/media/"]
            .iter()
            .any(|folder| name.starts_with(folder))
            && !name.starts_with("xl/worksheets/_rels/")
    });
    for (_, xml) in parts {
        cut(xml, "<tableParts", "</tableParts>");
        cut(xml, "<drawing ", "/>");
        for folder in ["tables", "charts", "drawings"] {
            cut(xml, &format!(r#"<Override PartName="/xl/{folder}/"#), "/>");
        }
        cut(xml, r#"<Default Extension="png""#, "/>");
    }
}

fn cut(xml: &mut String, from: &str, to: &str) {
    while let Some(start) = xml.find(from) {
        let end = xml[start..].find(to).unwrap() + to.len();
        xml.replace_range(start..start + end, "");
    }
}

fn assert_twin(name: &str) {
    let differences = differences(name);
    assert!(differences.is_empty(), "{name}\n{}", differences.join("\n"));
}

#[test]
fn an_xlsb_workbooks_looks_are_its_xlsx_twins() {
    assert_twin("looks.xlsb");
}

#[test]
fn an_xlsb_workbooks_rules_and_page_are_its_xlsx_twins() {
    assert_twin("rules.xlsb");
    assert_authors("rules.xlsb");
}

/// The notes are by the name Excel writes for nobody's.
fn assert_authors(name: &str) {
    let book = load(name);
    let notes = book.notes(book.first_sheet()).unwrap();
    assert!(!notes.is_empty(), "{name}");
    for note in notes.values() {
        assert_eq!(note.author.as_deref(), Some("Author"), "{name}");
    }
}

#[test]
fn an_xlsb_workbooks_formulas_are_its_xlsx_twins() {
    assert_twin("formulas.xlsb");
}

#[test]
fn an_xlsb_workbooks_chart_and_picture_are_its_xlsx_twins() {
    assert_twin("objects.xlsb");
}

/// The looks of whole columns and rows, and rows hidden to the end.
#[test]
fn whole_lines_are_their_xlsx_twins() {
    for name in ["lines.xlsb", "lines.xls", "lines95.xls"] {
        assert_twin(name);
    }
}

#[test]
fn an_ods_workbooks_looks_are_what_excel_reads_of_it() {
    assert_twin("looks.ods");
}

#[test]
fn an_ods_workbooks_rules_and_page_are_what_excel_reads_of_it() {
    assert_twin("rules.ods");
    // Which Excel writes, and leaves out when it reads the file.
    let book = load("rules.ods");
    let page = book.page_setup(book.first_sheet());
    assert_eq!(page.row_breaks.iter().copied().collect::<Vec<_>>(), [6]);
}

#[test]
fn an_ods_workbooks_formulas_are_what_excel_reads_of_it() {
    assert_twin("formulas.ods");
}

#[test]
fn an_ods_workbooks_chart_and_picture_are_what_excel_reads_of_it() {
    assert_twin("objects.ods");
}

#[test]
fn an_xls_workbooks_looks_are_what_excel_reads_of_it() {
    assert_twin("looks.xls");
}

#[test]
fn an_xls_workbooks_rules_and_page_are_what_excel_reads_of_it() {
    assert_twin("rules.xls");
    assert_authors("rules.xls");
}

#[test]
fn an_xls_workbooks_formulas_are_what_excel_reads_of_it() {
    assert_twin("formulas.xls");
}

#[test]
fn an_excel_95_workbook_is_what_excel_reads_of_it() {
    for name in ["looks", "rules", "formulas", "objects"] {
        assert_twin(&format!("{name}95.xls"));
    }
}

/// How it says what goes to another workbook, to a sheet that is gone and
/// to names of sheets, and text by its code page.
#[test]
fn an_excel_95_workbooks_links_and_texts_are_what_excel_reads_of_it() {
    for name in ["links", "gone", "texts"] {
        assert_twin(&format!("{name}95.xls"));
    }
    let book = load("texts95.xls");
    let input = |at: &str| book.input(book.first_sheet(), at.parse().unwrap());
    assert_eq!(input("B1").as_deref(), Some("café € “q”"));
    assert_eq!(input("B5").as_deref(), Some("=A1&\"é\""));
    let warnings = zcel_io::load(&twin("objects95.xls")).unwrap();
    let warnings = format!("{:?}", warnings.report.warnings());
    assert!(warnings.contains("charts"), "{warnings}");
    assert!(warnings.contains("pictures"), "{warnings}");
}

/// What zcel does not read from an .xls file, it says; its picture is the
/// one of its twin, and its chart is there (`xls_charts.rs` looks at those).
#[test]
fn an_xls_workbooks_tables_are_reported() {
    assert_twin("objects.xls");
    let warnings = |name: &str| {
        let loaded = zcel_io::load(&twin(name)).unwrap();
        format!("{:?}", loaded.report.warnings())
    };
    let objects = warnings("objects.xls");
    assert!(!objects.contains("charts"), "{objects}");
    let book = load("objects.xls");
    let mut drawings = book.drawings(book.first_sheet());
    assert!(drawings.any(|d| matches!(d.kind, zcel_core::DrawingKind::Chart(_))));
    assert!(!objects.contains("pictures"), "{objects}");
    let image = |name: &str| {
        let book = load(name);
        let mut all = book.drawings(book.first_sheet());
        all.find_map(|d| d.kind.image().cloned()).unwrap()
    };
    assert!(image("objects.xls") == image("objects.xlsx"));
    let formulas = warnings("formulas.xls");
    assert!(formulas.contains("tables"), "{formulas}");
}

/// Saving the binary workbook as .xlsx keeps what zcel does not model, as
/// saving the .xlsx one does.
#[test]
fn an_xlsb_workbook_saved_as_xlsx_keeps_its_drawings() {
    let dir = tempfile::tempdir().unwrap();
    let saved = |name: &str| {
        let book = load(name);
        let path = dir.path().join(format!("{name}.xlsx"));
        zcel_io::save_as(&book, book.first_sheet(), &path, Some(&twin(name))).unwrap();
        parts_of(&path)
    };
    let (ours, theirs) = (saved("objects.xlsx"), saved("objects.xlsb"));
    for part in [
        "xl/charts/chart1.xml",
        "xl/drawings/drawing1.xml",
        "xl/media/image1.png",
        "xl/theme/theme1.xml",
    ] {
        let of = |parts: &[(String, String)]| parts.iter().find(|p| p.0 == part).cloned();
        assert!(of(&theirs).is_some(), "{part}");
        assert_eq!(of(&ours), of(&theirs), "{part}");
    }
    assert!(!theirs.iter().any(|(name, _)| name.ends_with(".bin")));
}

/// Prints how each workbook in `ZCEL_TWINS` differs from its .xlsx twin,
/// and writes what was compared into `ZCEL_TWINS_OUT`.
#[test]
#[ignore = "for looking at more files by hand"]
fn every_twin_in_the_folder() {
    let mut names: Vec<String> = std::fs::read_dir(twin(""))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| {
            let only = std::env::var("ZCEL_TWINS_ONLY");
            match only {
                Ok(end) => n.ends_with(&end),
                Err(_) => [".xlsb", ".xls", ".ods"].iter().any(|e| n.ends_with(e)),
            }
        })
        .collect();
    names.sort();
    for name in names {
        if let Err(e) = zcel_io::load(&twin(&name)) {
            println!("== {name}: {e}");
            continue;
        }
        let differences = differences(&name);
        println!(
            "== {name}: {}\n{}",
            differences.len(),
            differences.join("\n")
        );
    }
}
