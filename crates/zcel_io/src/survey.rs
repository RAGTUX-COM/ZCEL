//! A look through an xlsx package for content the book does not model:
//! charts, pictures, comments, tables and so on. Loading reads past it,
//! and saving into the file carries it through unseen, so the load report
//! says it is there.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use zip::ZipArchive;

use crate::layout::{attributes, read_entry, sheet_entries};
use crate::report::{LoadReport, Unsupported};

/// Adds what the package at `path` holds that zcel does not model.
pub(crate) fn survey(path: &Path, report: &mut LoadReport) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let Ok(mut zip) = ZipArchive::new(file) else {
        return;
    };

    // Parts counted by their content type.
    let types = read_entry(&mut zip, "[Content_Types].xml").unwrap_or_default();
    let mut by_type: HashMap<String, usize> = HashMap::new();
    for a in elements(&types, "Override") {
        if let Some(t) = a.get("ContentType") {
            *by_type.entry(t.clone()).or_default() += 1;
        }
    }
    let count = |suffixes: &[&str]| -> usize {
        by_type
            .iter()
            .filter(|(t, _)| suffixes.iter().any(|s| t.ends_with(s)))
            .map(|(_, n)| n)
            .sum()
    };
    report.unsupported(
        Unsupported::Charts,
        count(&["drawingml.chart+xml", "ms-office.chartex+xml"]),
    );
    report.unsupported(Unsupported::Tables, count(&["spreadsheetml.table+xml"]));
    report.unsupported(
        Unsupported::PivotTables,
        count(&["spreadsheetml.pivotTable+xml"]),
    );
    report.unsupported(
        Unsupported::ExternalLinks,
        count(&["spreadsheetml.externalLink+xml"]),
    );

    // Comments: threaded ones come with legacy notes as their fallback, so
    // a file with any threaded comments is counted by those alone.
    let names: Vec<String> = zip
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.into_owned()))
        .collect();
    let part_names = |dir: &str| -> Vec<String> {
        names
            .iter()
            .filter(|n| n.starts_with(dir) && n.ends_with(".xml"))
            .cloned()
            .collect()
    };
    let threaded = part_names("xl/threadedComments/");
    if threaded.is_empty() {
        let notes = part_names("xl/")
            .into_iter()
            .filter(|n| {
                n.rsplit('/')
                    .next()
                    .is_some_and(|f| f.starts_with("comments"))
            })
            .map(|n| count_elements(&mut zip, &n, &["comment"]))
            .sum();
        report.unsupported(Unsupported::Notes, notes);
    } else {
        let comments = threaded
            .iter()
            .map(|n| count_elements(&mut zip, n, &["threadedComment"]))
            .sum();
        report.unsupported(Unsupported::Comments, comments);
    }

    // Shapes and pictures sit in drawings; charts are their own parts.
    let (mut shapes, mut pictures) = (0, 0);
    for name in part_names("xl/drawings/") {
        shapes += count_elements(&mut zip, &name, &["sp", "cxnSp"]);
        pictures += count_elements(&mut zip, &name, &["pic"]);
    }
    report.unsupported(Unsupported::Shapes, shapes);
    report.unsupported(Unsupported::Pictures, pictures);

    if let Some(strings) = read_entry(&mut zip, "xl/sharedStrings.xml") {
        report.unsupported(Unsupported::RichText, rich_strings(&strings));
    }

    // The workbook part: protection, and print areas and titles by sheet.
    let workbook = read_entry(&mut zip, "xl/workbook.xml").unwrap_or_default();
    if !elements(&workbook, "workbookProtection").is_empty() {
        report.unsupported(Unsupported::WorkbookProtection, 1);
    }
    let sheet_names: Vec<String> = elements(&workbook, "sheet")
        .into_iter()
        .filter_map(|mut a| a.remove("name"))
        .collect();
    let mut printing: Vec<String> = Vec::new();
    for a in elements(&workbook, "definedName") {
        let is_print = a
            .get("name")
            .is_some_and(|n| n == "_xlnm.Print_Area" || n == "_xlnm.Print_Titles");
        let sheet = a
            .get("localSheetId")
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| sheet_names.get(i));
        if let (true, Some(sheet)) = (is_print, sheet)
            && !printing.contains(sheet)
        {
            printing.push(sheet.clone());
        }
    }

    // Each worksheet part.
    let (mut hyperlinks, mut sparklines, mut protected, mut objects, mut controls) =
        (0, 0, 0, 0, 0);
    for (name, entry) in sheet_entries(&mut zip).unwrap_or_default() {
        let Ok(file) = zip.by_name(&entry) else {
            continue;
        };
        let found = scan_sheet(BufReader::new(file));
        hyperlinks += found.hyperlinks;
        sparklines += found.sparklines;
        protected += usize::from(found.protected);
        objects += found.objects;
        controls += found.controls;
        if found.printing && !printing.contains(&name) {
            printing.push(name);
        }
    }
    report.unsupported(Unsupported::Hyperlinks, hyperlinks);
    report.unsupported(Unsupported::Sparklines, sparklines);
    report.unsupported(Unsupported::EmbeddedObjects, objects);
    report.unsupported(Unsupported::FormControls, controls);
    report.unsupported(Unsupported::PrintSettings, printing.len());
    report.unsupported(Unsupported::SheetProtection, protected);
}

/// What a worksheet part holds that the book does not.
#[derive(Debug, Default, PartialEq, Eq)]
struct SheetSurvey {
    hyperlinks: usize,
    sparklines: usize,
    protected: bool,
    objects: usize,
    controls: usize,
    /// Page setup beyond the defaults, header or footer text, or page
    /// breaks.
    printing: bool,
}

fn scan_sheet(source: impl BufRead) -> SheetSurvey {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = SheetSurvey::default();
    // Inside `<headerFooter>`, where any child element is header or footer
    // text.
    let mut in_header_footer = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = e.local_name();
                match name.as_ref() {
                    "hyperlink" => out.hyperlinks += 1,
                    "sparklineGroup" => out.sparklines += 1,
                    "sheetProtection" => out.protected = true,
                    "oleObject" => out.objects += 1,
                    "control" => out.controls += 1,
                    "brk" => out.printing = true,
                    "headerFooter" => in_header_footer = true,
                    "pageSetup" => {
                        let a = attributes(&e);
                        let scaled = a.get("scale").is_some_and(|s| s != "100");
                        let fitted = ["fitToWidth", "fitToHeight"]
                            .iter()
                            .any(|k| a.get(*k).is_some_and(|v| v != "1"));
                        let landscape = a.get("orientation").is_some_and(|o| o == "landscape");
                        if scaled || fitted || landscape {
                            out.printing = true;
                        }
                    }
                    _ if in_header_footer => out.printing = true,
                    _ => {}
                }
            }
            Ok(Event::End(e)) if e.local_name().as_ref() == "headerFooter" => {
                in_header_footer = false;
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
        buf.clear();
    }
}

/// How many elements named one of `tags` the entry holds; `0` if it
/// cannot be read.
fn count_elements(zip: &mut ZipArchive<File>, entry: &str, tags: &[&str]) -> usize {
    let Ok(file) = zip.by_name(entry) else {
        return 0;
    };
    let mut reader = Reader::from_reader(BufReader::new(file));
    let mut buf = Vec::new();
    let mut count = 0;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                if tags.contains(&e.local_name().as_ref()) {
                    count += 1;
                }
            }
            Ok(Event::Eof) | Err(_) => return count,
            _ => {}
        }
        buf.clear();
    }
}

/// Shared strings made of more than one formatting run.
fn rich_strings(xml: &str) -> usize {
    let mut reader = Reader::from_str(xml);
    let (mut count, mut runs) = (0, 0);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "si" => runs = 0,
                "r" => runs += 1,
                _ => {}
            },
            Ok(Event::End(e)) if e.local_name().as_ref() == "si" => {
                if runs > 1 {
                    count += 1;
                }
            }
            Ok(Event::Eof) | Err(_) => return count,
            _ => {}
        }
    }
}

/// Attributes of every element named `tag` in `xml`.
fn elements(xml: &str, tag: &str) -> Vec<HashMap<String, String>> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == tag => {
                out.push(attributes(&e));
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_scan_finds_what_the_book_lacks() {
        let xml = r#"<worksheet xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main">
            <sheetProtection sheet="1"/>
            <sheetData/>
            <hyperlinks><hyperlink ref="A1" r:id="rId1"/><hyperlink ref="A2" location="Sheet2!A1"/></hyperlinks>
            <pageMargins left="0.7"/>
            <pageSetup orientation="portrait" scale="100"/>
            <headerFooter><oddHeader>&amp;C Report</oddHeader></headerFooter>
            <extLst><ext><x14:sparklineGroups><x14:sparklineGroup/><x14:sparklineGroup/></x14:sparklineGroups></ext></extLst>
            </worksheet>"#;
        assert_eq!(
            scan_sheet(xml.as_bytes()),
            SheetSurvey {
                hyperlinks: 2,
                sparklines: 2,
                protected: true,
                objects: 0,
                controls: 0,
                printing: true,
            }
        );
        let plain = r#"<worksheet><sheetData/><pageMargins left="0.7"/><pageSetup orientation="portrait"/><headerFooter/></worksheet>"#;
        assert_eq!(scan_sheet(plain.as_bytes()), SheetSurvey::default());
        let landscape =
            r#"<worksheet><sheetData/><pageSetup orientation="landscape"/></worksheet>"#;
        assert!(scan_sheet(landscape.as_bytes()).printing);
    }

    #[test]
    fn rich_strings_have_more_than_one_run() {
        let xml = r#"<sst><si><t>plain</t></si><si><r><t>one run</t></r></si><si><r><t>two</t></r><r><rPr><b/></rPr><t> runs</t></r></si></sst>"#;
        assert_eq!(rich_strings(xml), 1);
    }
}
