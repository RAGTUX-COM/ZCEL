//! A look through an xlsx package for content the book does not model:
//! charts, embedded objects, form controls and so on. Loading reads past it,
//! and saving into the file carries it through unseen, so the load report
//! says it is there.

use std::collections::{HashMap, HashSet};
use std::io::BufRead;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::archive::Archive;
use crate::layout::attributes;
use crate::report::{LoadReport, Unsupported};

/// Adds what the package holds that zcel does not model. `drawn_charts`
/// is how many charts were read into the book and can be drawn, and
/// `read_pivots`, `read_links` and `drawn_controls` how many pivot tables,
/// links to workbooks and form controls were read into it. `previewed`
/// has the shapes on each sheet whose objects show the picture they left.
pub(crate) fn survey(
    archive: &Archive,
    drawn_charts: usize,
    read_pivots: usize,
    read_links: usize,
    drawn_controls: usize,
    previewed: &HashMap<String, HashSet<u32>>,
    report: &mut LoadReport,
) {
    // Parts counted by their content type.
    let types = archive
        .read_entry("[Content_Types].xml")
        .unwrap_or_default();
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
    // Charts zcel drew are not among the ones merely kept: newer chart
    // kinds and charts whose parts could not be read are.
    report.unsupported(
        Unsupported::Charts,
        count(&["drawingml.chart+xml", "ms-office.chartex+xml"]).saturating_sub(drawn_charts),
    );
    report.unsupported(
        Unsupported::PivotTables,
        // The ones read into the book are shown; any other is only kept.
        count(&["spreadsheetml.pivotTable+xml"]).saturating_sub(read_pivots),
    );
    report.unsupported(
        Unsupported::ExternalLinks,
        // What is left are links to programs (DDE, OLE).
        count(&["spreadsheetml.externalLink+xml"]).saturating_sub(read_links),
    );

    // Print settings are the book's; pictures in headers are not.
    let mut printing: Vec<String> = Vec::new();

    // Each worksheet part.
    let none = HashSet::new();
    let (mut sparklines, mut objects, mut controls) = (0, 0, 0);
    for (name, entry) in archive.sheet_entries().unwrap_or_default() {
        let Some(xml) = archive.read_entry(&entry) else {
            continue;
        };
        let found = scan_sheet(xml.as_bytes(), previewed.get(&name).unwrap_or(&none));
        sparklines += found.sparklines;
        objects += found.objects.len();
        controls += found.controls;
        if found.printing && !printing.contains(&name) {
            printing.push(name);
        }
    }
    // Sparklines are read into the book; the count is kept for the scan's
    // own test.
    let _ = sparklines;
    report.unsupported(Unsupported::EmbeddedObjects, objects);
    // ActiveX controls, and kinds no longer made, are only kept.
    let controls = controls.saturating_sub(drawn_controls);
    report.unsupported(Unsupported::FormControls, controls);
    report.unsupported(Unsupported::PrintSettings, printing.len());
}

/// What a worksheet part holds that the book does not.
#[derive(Debug, Default, PartialEq, Eq)]
struct SheetSurvey {
    sparklines: usize,
    /// Objects without a picture shown, by the number of their shape: a
    /// file has each twice, once for readers of the older format.
    objects: HashSet<Option<u32>>,
    controls: usize,
    /// Pictures in the header or footer (`&G`, `<legacyDrawingHF>`).
    printing: bool,
}

fn scan_sheet(source: impl BufRead, previewed: &HashSet<u32>) -> SheetSurvey {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = SheetSurvey::default();
    // Inside `<headerFooter>`, where text holding `&G` places a picture.
    let mut in_header_footer = false;
    let mut after_amp = false;
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let name = e.local_name();
                let shape = || attributes(&e).get("shapeId")?.parse::<u32>().ok();
                let is_shown = |shape: Option<u32>| shape.is_some_and(|n| previewed.contains(&n));
                match name.as_ref() {
                    "sparklineGroup" => out.sparklines += 1,
                    "oleObject" => {
                        let shape = shape();
                        if !is_shown(shape) {
                            out.objects.insert(shape);
                        }
                    }
                    "control" if !is_shown(shape()) => out.controls += 1,
                    "legacyDrawingHF" | "drawingHF" => out.printing = true,
                    "headerFooter" => in_header_footer = true,
                    _ => {}
                }
            }
            // `&G` arrives as an `&amp;` reference and then text from `G`.
            Ok(Event::GeneralRef(r)) if in_header_footer => {
                after_amp = &*r == "amp";
            }
            Ok(Event::Text(t)) if in_header_footer => {
                if after_amp && t.starts_with("G") {
                    out.printing = true;
                }
                after_amp = false;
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
            <headerFooter><oddHeader>&amp;C Report &amp;G</oddHeader></headerFooter>
            <extLst><ext><x14:sparklineGroups><x14:sparklineGroup/><x14:sparklineGroup/></x14:sparklineGroups></ext></extLst>
            </worksheet>"#;
        assert_eq!(
            scan_sheet(xml.as_bytes(), &HashSet::new()),
            SheetSurvey {
                sparklines: 2,
                objects: HashSet::new(),
                controls: 0,
                printing: true,
            }
        );
        let plain = r#"<worksheet><sheetData/><pageMargins left="0.7"/><pageSetup orientation="portrait"/><headerFooter/></worksheet>"#;
        assert_eq!(
            scan_sheet(plain.as_bytes(), &HashSet::new()),
            SheetSurvey::default()
        );
        let modelled = r#"<worksheet><sheetData/><pageSetup orientation="landscape"/><headerFooter><oddHeader>&amp;CPage &amp;P</oddHeader></headerFooter><rowBreaks><brk id="3" man="1"/></rowBreaks></worksheet>"#;
        assert!(!scan_sheet(modelled.as_bytes(), &HashSet::new()).printing);
        let pictured = r#"<worksheet><sheetData/><legacyDrawingHF r:id="rId1"/></worksheet>"#;
        assert!(scan_sheet(pictured.as_bytes(), &HashSet::new()).printing);
    }

    #[test]
    fn objects_showing_their_picture_are_not_missing() {
        let object = |n: u32| {
            format!(
                r#"<mc:AlternateContent><mc:Choice><oleObject shapeId="{n}"/></mc:Choice><mc:Fallback><oleObject shapeId="{n}"/></mc:Fallback></mc:AlternateContent>"#
            )
        };
        let xml = format!(
            r#"<worksheet><oleObjects>{}{}</oleObjects><controls><control shapeId="1027"/><control shapeId="1028"/></controls></worksheet>"#,
            object(1025),
            object(1026)
        );
        let found = scan_sheet(xml.as_bytes(), &HashSet::from([1025, 1027]));
        assert_eq!(found.objects, HashSet::from([Some(1026)]));
        assert_eq!(found.controls, 1);
    }
}
