//! Column widths from an xlsx package, which calamine does not read.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use zip::ZipArchive;

/// Column ranges wider than this are styling for "every other column", not
/// widths someone set, and are skipped.
const MAX_SPAN: u32 = 256;

/// Widths, in pixels, of columns with a width set, per sheet name. Returns
/// `None` if the package cannot be read; widths are optional, so callers
/// carry on without them.
pub fn read_column_widths(path: &Path) -> Option<HashMap<String, Vec<(u32, f32)>>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let workbook = read_entry(&mut zip, "xl/workbook.xml")?;
    let rels = read_entry(&mut zip, "xl/_rels/workbook.xml.rels")?;
    let targets: HashMap<String, String> = elements(&rels, "Relationship")
        .into_iter()
        .filter_map(|mut a| Some((a.remove("Id")?, a.remove("Target")?)))
        .collect();

    let mut widths = HashMap::new();
    for mut sheet in elements(&workbook, "sheet") {
        let Some(name) = sheet.remove("name") else {
            continue;
        };
        // The relationship id attribute is namespaced, usually `r:id`.
        let Some(target) = sheet
            .iter()
            .find(|(k, _)| k.ends_with(":id"))
            .and_then(|(_, id)| targets.get(id))
        else {
            continue;
        };
        let entry = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_owned(),
            None => format!("xl/{target}"),
        };
        let Ok(file) = zip.by_name(&entry) else {
            continue;
        };
        widths.insert(name, sheet_columns(BufReader::new(file)));
    }
    Some(widths)
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let mut text = String::new();
    zip.by_name(name).ok()?.read_to_string(&mut text).ok()?;
    Some(text)
}

fn attributes(e: &BytesStart<'_>) -> HashMap<String, String> {
    e.attributes()
        .flatten()
        .filter_map(|a| {
            let value = a.normalized_value(XmlVersion::default()).ok()?;
            Some((a.key.as_ref().to_owned(), value.into_owned()))
        })
        .collect()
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

/// `<col>` widths of one worksheet, reading only up to its cell data.
fn sheet_columns(source: impl std::io::BufRead) -> Vec<(u32, f32)> {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().as_ref() {
                "col" => out.extend(col_widths(&attributes(&e))),
                "sheetData" => return out,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
        buf.clear();
    }
}

/// The zero-based columns and pixel width a `<col>` element sets.
fn col_widths(col: &HashMap<String, String>) -> Vec<(u32, f32)> {
    let custom = matches!(
        col.get("customWidth").map(String::as_str),
        Some("1" | "true")
    );
    let number = |key: &str| col.get(key).and_then(|v| v.parse::<f64>().ok());
    let (Some(min), Some(max), Some(width), true) =
        (number("min"), number("max"), number("width"), custom)
    else {
        return Vec::new();
    };
    let (min, max) = (min as u32, max as u32);
    if min == 0 || max < min || max - min >= MAX_SPAN {
        return Vec::new();
    }
    let pixels = width_to_pixels(width);
    (min - 1..max).map(|col| (col, pixels)).collect()
}

/// Converts a stored column width (characters of the default font's widest
/// digit, padding included) to pixels, as spreadsheets do for the usual
/// 11pt default font with 7-pixel digits.
fn width_to_pixels(width: f64) -> f32 {
    ((256. * width + (128. / 7f64).trunc()) / 256. * 7.).trunc() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_widths_like_spreadsheets() {
        assert_eq!(width_to_pixels(9.140625), 64.);
        assert_eq!(width_to_pixels(0.0), 0.);
    }

    #[test]
    fn reads_only_custom_widths_before_cell_data() {
        let xml = r#"<worksheet><cols>
            <col min="1" max="1" width="20.7109375" customWidth="1"/>
            <col min="3" max="4" width="9.140625" customWidth="1"/>
            <col min="5" max="5" width="30" style="2"/>
            <col min="6" max="16384" width="12" customWidth="1"/>
            </cols><sheetData><row r="1"/></sheetData>
            <cols><col min="9" max="9" width="50" customWidth="1"/></cols></worksheet>"#;
        assert_eq!(
            sheet_columns(xml.as_bytes()),
            [(0, 145.), (2, 64.), (3, 64.)]
        );
    }
}
