//! Sparklines in the package: the `x14:sparklineGroups` extension of a
//! worksheet, read into the book and written from it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;

use zip::ZipArchive;

use zcel_core::{
    AxisBound, Book, CellRef, Color, EmptyAs, Sparkline, SparklineColors, SparklineGroup,
    SparklineKind,
};

use super::{
    Doc, Rels, Tag, WORKBOOK, WORKBOOK_RELS, WORKSHEET_ORDER, children, inner_text, local,
    malformed, merge_children, parse_part, required, rewrite_zip, sheet_entries, zip_error,
};
use crate::Error;
use crate::archive::Archive;
use crate::styles::Palette;

/// The extension that holds a sheet's sparklines, in capitals as other
/// extensions are compared.
pub(crate) const URI: &str = "{05C60535-1F16-4FD2-B633-F4F36F0B64E0}";
/// The same as Excel spells it: Excel matches the name exactly, and passes
/// over sparklines under any other spelling without a word.
const EXCEL_URI: &str = "{05C60535-1F16-4fd2-B633-F4F36F0B64E0}";
const X14_NS: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM_NS: &str = "http://schemas.microsoft.com/office/excel/2006/main";

/// The sparkline groups of every worksheet that has any, by sheet name.
/// `None` if the package cannot be read.
pub(crate) fn read(
    archive: &Archive,
    palette: &Palette,
) -> Option<HashMap<String, Vec<SparklineGroup>>> {
    let mut out = HashMap::new();
    for (name, entry) in archive.sheet_entries()? {
        let Some(xml) = archive.read_entry(&entry) else {
            continue;
        };
        // Most sheets have none; the name is in every one that does.
        if !xml.contains("sparklineGroup") {
            continue;
        }
        let groups = Doc::parse(&xml)
            .and_then(|doc| doc.child("extLst").map(|e| children(&e.xml)))
            .unwrap_or_default()
            .into_iter()
            .filter(|ext| {
                Tag::parse(&ext.xml)
                    .and_then(|t| t.get("uri"))
                    .is_some_and(|uri| uri.eq_ignore_ascii_case(URI))
            })
            .flat_map(|ext| children(&ext.xml))
            .filter(|c| local(&c.name) == "sparklineGroups")
            .flat_map(|groups| children(&groups.xml))
            .filter_map(|group| read_group(&group.xml, palette))
            .collect::<Vec<_>>();
        if !groups.is_empty() {
            out.insert(name, groups);
        }
    }
    Some(out)
}

fn read_group(xml: &str, palette: &Palette) -> Option<SparklineGroup> {
    let tag = Tag::parse(xml)?;
    let flag = |key: &str| matches!(tag.get(key).as_deref(), Some("1" | "true"));
    let number = |key: &str| tag.get(key).and_then(|v| v.parse::<f64>().ok());
    let bound = |kind: &str, manual: &str| match tag.get(kind).as_deref() {
        Some("group") => AxisBound::Group,
        Some("custom") => AxisBound::Custom(number(manual).unwrap_or(0.)),
        _ => AxisBound::Individual,
    };
    let mut group = SparklineGroup {
        kind: match tag.get("type").as_deref() {
            Some("column") => SparklineKind::Column,
            Some("stacked") => SparklineKind::WinLoss,
            _ => SparklineKind::Line,
        },
        line_weight: number("lineWeight").map(|w| w as f32),
        markers: flag("markers"),
        high: flag("high"),
        low: flag("low"),
        first: flag("first"),
        last: flag("last"),
        negative: flag("negative"),
        show_axis: flag("displayXAxis"),
        show_hidden: flag("displayHidden"),
        right_to_left: flag("rightToLeft"),
        empty_as: match tag.get("displayEmptyCellsAs").as_deref() {
            Some("span") => EmptyAs::Span,
            Some("gap") => EmptyAs::Gap,
            // Zero is the schema's default.
            _ => EmptyAs::Zero,
        },
        min: bound("minAxisType", "manualMin"),
        max: bound("maxAxisType", "manualMax"),
        ..SparklineGroup::default()
    };
    for child in children(xml) {
        let color = || {
            let attrs: HashMap<String, String> = Tag::parse(&child.xml)?
                .attrs
                .iter()
                .map(|(k, _)| k.clone())
                .filter_map(|k| Some((k.clone(), Tag::parse(&child.xml)?.get(&k)?)))
                .collect();
            palette.color(&attrs)
        };
        let colors = &mut group.colors;
        let slot = match local(&child.name) {
            "colorSeries" => Some(&mut colors.series),
            "colorNegative" => Some(&mut colors.negative),
            "colorAxis" => Some(&mut colors.axis),
            "colorMarkers" => Some(&mut colors.markers),
            "colorFirst" => Some(&mut colors.first),
            "colorLast" => Some(&mut colors.last),
            "colorHigh" => Some(&mut colors.high),
            "colorLow" => Some(&mut colors.low),
            _ => None,
        };
        if let Some(slot) = slot {
            if let Some(color) = color() {
                *slot = color;
            }
            continue;
        }
        match local(&child.name) {
            // The dates the points are spaced by.
            "f" => group.date_axis = Some(inner_text(&child.xml)),
            "sparklines" => {
                for sparkline in children(&child.xml) {
                    let parts = children(&sparkline.xml);
                    let text = |name: &str| {
                        parts
                            .iter()
                            .find(|c| local(&c.name) == name)
                            .map(|c| inner_text(&c.xml))
                    };
                    let at = text("sqref").and_then(|s| {
                        let cell = s.split([' ', ':']).next()?;
                        cell.replace('$', "").parse::<CellRef>().ok()
                    });
                    // One with no range is a placeholder Excel keeps for
                    // a cell whose data went; it draws nothing.
                    if let (Some(at), Some(formula)) = (at, text("f").filter(|f| !f.is_empty())) {
                        group.sparklines.push(Sparkline { at, formula });
                    }
                }
            }
            _ => {}
        }
    }
    Some(group)
}

fn color_xml(name: &str, c: Color) -> String {
    match c.theme() {
        Some((index, tint)) if tint != 0. => {
            format!(r#"<x14:{name} theme="{index}" tint="{tint}"/>"#)
        }
        Some((index, _)) => format!(r#"<x14:{name} theme="{index}"/>"#),
        None => format!(r#"<x14:{name} rgb="FF{:06X}"/>"#, c.to_rgb()),
    }
}

/// Text as element content: quotes stay as they are, as Excel writes them.
fn text_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The extension element holding `groups`.
fn extension_xml(groups: &[&SparklineGroup]) -> String {
    let mut out = format!(
        r#"<ext xmlns:x14="{X14_NS}" uri="{EXCEL_URI}"><x14:sparklineGroups xmlns:xm="{XM_NS}">"#
    );
    for group in groups {
        let mut attrs = String::new();
        let mut put = |key: &str, value: &str| attrs.push_str(&format!(r#" {key}="{value}""#));
        if let AxisBound::Custom(v) = group.max {
            put("manualMax", &crate::numbers::text(v));
        }
        if let AxisBound::Custom(v) = group.min {
            put("manualMin", &crate::numbers::text(v));
        }
        if let Some(w) = group.line_weight {
            put("lineWeight", &w.to_string());
        }
        match group.kind {
            SparklineKind::Line => {}
            SparklineKind::Column => put("type", "column"),
            SparklineKind::WinLoss => put("type", "stacked"),
        }
        if group.date_axis.is_some() {
            put("dateAxis", "1");
        }
        match group.empty_as {
            EmptyAs::Gap => put("displayEmptyCellsAs", "gap"),
            EmptyAs::Span => put("displayEmptyCellsAs", "span"),
            EmptyAs::Zero => {}
        }
        for (key, on) in [
            ("markers", group.markers),
            ("high", group.high),
            ("low", group.low),
            ("first", group.first),
            ("last", group.last),
            ("negative", group.negative),
            ("displayXAxis", group.show_axis),
            ("displayHidden", group.show_hidden),
        ] {
            if on {
                put(key, "1");
            }
        }
        let axis_type = |bound: AxisBound| match bound {
            AxisBound::Individual => None,
            AxisBound::Group => Some("group"),
            AxisBound::Custom(_) => Some("custom"),
        };
        if let Some(kind) = axis_type(group.min) {
            put("minAxisType", kind);
        }
        if let Some(kind) = axis_type(group.max) {
            put("maxAxisType", kind);
        }
        if group.right_to_left {
            put("rightToLeft", "1");
        }
        out.push_str(&format!("<x14:sparklineGroup{attrs}>"));
        let SparklineColors {
            series,
            negative,
            axis,
            markers,
            first,
            last,
            high,
            low,
        } = group.colors;
        for (name, color) in [
            ("colorSeries", series),
            ("colorNegative", negative),
            ("colorAxis", axis),
            ("colorMarkers", markers),
            ("colorFirst", first),
            ("colorLast", last),
            ("colorHigh", high),
            ("colorLow", low),
        ] {
            out.push_str(&color_xml(name, color));
        }
        if let Some(dates) = &group.date_axis {
            out.push_str(&format!("<xm:f>{}</xm:f>", text_xml(dates)));
        }
        out.push_str("<x14:sparklines>");
        for sparkline in &group.sparklines {
            out.push_str(&format!(
                "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>",
                text_xml(&sparkline.formula),
                sparkline.at
            ));
        }
        out.push_str("</x14:sparklines></x14:sparklineGroup>");
    }
    out.push_str("</x14:sparklineGroups></ext>");
    out
}

/// The generated package with each sheet's sparklines in its extension
/// list. A book without sparklines is returned as it is.
pub(crate) fn with_sparklines(generated: Vec<u8>, book: &Book) -> Result<Vec<u8>, Error> {
    let sheets = book.sheet_ids();
    if sheets
        .iter()
        .all(|&s| book.sparklines(s).is_none_or(|s| s.is_empty()))
    {
        return Ok(generated);
    }
    let mut zip = ZipArchive::new(Cursor::new(&generated[..])).map_err(zip_error)?;
    let workbook = parse_part(&mut zip, WORKBOOK)?;
    let rels =
        Rels::parse(&required(&mut zip, WORKBOOK_RELS)?).ok_or_else(|| malformed(WORKBOOK_RELS))?;
    let mut replaced: HashMap<String, Vec<u8>> = HashMap::new();
    for (entry, &sheet) in sheet_entries(&workbook, &rels).iter().zip(&sheets) {
        let Some(sparklines) = book.sparklines(sheet).filter(|s| !s.is_empty()) else {
            continue;
        };
        let groups: Vec<&SparklineGroup> = sparklines.groups().iter().map(|g| &**g).collect();
        let doc = parse_part(&mut zip, &entry.part)?;
        // After whatever extensions the writer made itself.
        let mut extensions: Vec<String> = doc
            .child("extLst")
            .map(|e| children(&e.xml))
            .unwrap_or_default()
            .into_iter()
            .map(|ext| ext.xml)
            .collect();
        extensions.push(extension_xml(&groups));
        let mut replace: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        replace.insert(
            "extLst",
            vec![format!("<extLst>{}</extLst>", extensions.concat())],
        );
        let body = merge_children(&doc.children, &replace, WORKSHEET_ORDER);
        let xml = format!("{}{}", doc.prolog, doc.root.to_xml(&body.concat()));
        replaced.insert(entry.part.clone(), xml.into_bytes());
    }
    drop(zip);
    let mut zip = ZipArchive::new(Cursor::new(&generated[..])).map_err(zip_error)?;
    rewrite_zip(&mut zip, replaced, &HashSet::new(), Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUP: &str = r#"<x14:sparklineGroup manualMax="12.5" manualMin="0" lineWeight="2.25" type="column" dateAxis="1" displayEmptyCellsAs="gap" markers="1" high="1" low="1" first="1" last="1" negative="1" displayXAxis="1" displayHidden="1" minAxisType="group" maxAxisType="custom" rightToLeft="1"><x14:colorSeries theme="4" tint="-0.499984740745262"/><x14:colorNegative theme="5"/><x14:colorAxis rgb="FF000000"/><x14:colorMarkers rgb="FF00B050"/><x14:colorFirst theme="4" tint="0.39997558519241921"/><x14:colorLast theme="4" tint="0.39997558519241921"/><x14:colorHigh theme="4"/><x14:colorLow theme="4"/><xm:f>'Q &amp; A'!A9:E9</xm:f><x14:sparklines><x14:sparkline><xm:f>'Q &amp; A'!A1:E1</xm:f><xm:sqref>F1</xm:sqref></x14:sparkline><x14:sparkline><xm:sqref>F2</xm:sqref></x14:sparkline><x14:sparkline><xm:f>'Q &amp; A'!A3:E3</xm:f><xm:sqref>$F$3</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>"#;

    fn palette() -> Palette {
        Palette::new("<styleSheet/>", None)
    }

    #[test]
    fn a_group_is_read_whole_and_written_back_the_same() {
        let group = read_group(GROUP, &palette()).unwrap();
        assert_eq!(group.kind, SparklineKind::Column);
        assert_eq!(group.line_weight, Some(2.25));
        assert!(group.markers && group.high && group.low && group.first && group.last);
        assert!(group.negative && group.show_axis && group.show_hidden && group.right_to_left);
        assert_eq!(group.empty_as, EmptyAs::Gap);
        assert_eq!(group.min, AxisBound::Group);
        assert_eq!(group.max, AxisBound::Custom(12.5));
        assert_eq!(group.date_axis.as_deref(), Some("'Q & A'!A9:E9"));
        assert_eq!(group.colors.markers.to_rgb(), 0x00B050);
        assert_eq!(group.colors.series.theme().map(|t| t.0), Some(4));
        let cells: Vec<String> = group.sparklines.iter().map(|s| s.at.to_string()).collect();
        assert_eq!(cells, ["F1", "F3"], "one with no range draws nothing");
        assert_eq!(group.sparklines[0].formula, "'Q & A'!A1:E1");

        let xml = extension_xml(&[&group]);
        let written = children(&children(&xml)[0].xml);
        assert_eq!(written.len(), 1);
        assert_eq!(read_group(&written[0].xml, &palette()), Some(group));
        assert!(xml.contains(r#"<x14:colorSeries theme="4" tint="-0.499985"/>"#));
        assert!(xml.contains("<xm:f>'Q &amp; A'!A1:E1</xm:f><xm:sqref>F1</xm:sqref>"));
        // Excel overlooks the extension under any other spelling.
        assert!(xml.contains(r#"uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}""#));
    }

    #[test]
    fn defaults_are_a_line_with_zero_for_empty_cells() {
        let group = read_group(
            r#"<x14:sparklineGroup><x14:sparklines><x14:sparkline><xm:f>A1:A9</xm:f><xm:sqref>B1</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup>"#,
            &palette(),
        )
        .unwrap();
        assert_eq!(group.kind, SparklineKind::Line);
        assert_eq!(group.empty_as, EmptyAs::Zero);
        assert_eq!(
            (group.min, group.max),
            (AxisBound::Individual, AxisBound::Individual)
        );
        assert_eq!(group.colors, SparklineColors::default());
        let xml = extension_xml(&[&group]);
        assert!(xml.contains("<x14:sparklineGroup><x14:colorSeries rgb=\"FF376092\"/>"));
    }
}
