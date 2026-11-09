//! Cell values read straight from a worksheet part. calamine reads them
//! normally; this is the fallback for a sheet it refuses, such as one whose
//! cached values include an error it does not know (`#SPILL!`, `#CALC!`).

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::Event;
use zcel_core::{CellError, CellRef};
use zip::ZipArchive;

use crate::layout::{attributes, read_entry, sheet_entries};
use crate::text_input;

/// Every occupied cell of the sheet named `sheet`, as typed input, or
/// `None` if the package or the sheet cannot be found.
pub(crate) fn read_inputs(path: &Path, sheet: &str) -> Option<Vec<(CellRef, String)>> {
    let mut zip = ZipArchive::new(File::open(path).ok()?).ok()?;
    let entry = sheet_entries(&mut zip)?
        .into_iter()
        .find(|(name, _)| name == sheet)?
        .1;
    let strings = read_entry(&mut zip, "xl/sharedStrings.xml")
        .map(|xml| shared_strings(&xml))
        .unwrap_or_default();
    let file = zip.by_name(&entry).ok()?;
    Some(sheet_inputs(BufReader::new(file), &strings))
}

/// The texts of `<sst>`, in order; rich text runs are joined and phonetic
/// guides skipped.
fn shared_strings(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    let mut in_phonetic = 0u32;
    let mut in_text = false;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "si" => current = Some(String::new()),
                "rPh" => in_phonetic += 1,
                "t" if in_phonetic == 0 => in_text = true,
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "si" => out.push(String::new()),
            Ok(Event::Text(t)) => {
                if let (true, Some(s)) = (in_text, &mut current) {
                    s.push_str(&t.xml10_content());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let (true, Some(s)) = (in_text, &mut current) {
                    push_reference(s, &r);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "si" => out.push(current.take().unwrap_or_default()),
                "rPh" => in_phonetic = in_phonetic.saturating_sub(1),
                "t" => in_text = false,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

fn push_reference(s: &mut String, r: &quick_xml::events::BytesRef<'_>) {
    if let Ok(Some(c)) = r.resolve_char_ref() {
        s.push(c);
    } else if let Some(text) = resolve_predefined_entity(&r.xml10_content()) {
        s.push_str(text);
    }
}

/// Each `<c>` of `<sheetData>` with a value, as typed input.
fn sheet_inputs(source: impl BufRead, strings: &[String]) -> Vec<(CellRef, String)> {
    let mut reader = Reader::from_reader(source);
    let mut buf = Vec::new();
    let mut out = Vec::new();
    // The open cell: its reference, its `t` attribute and its value so far.
    let mut cell: Option<(CellRef, Option<String>, String)> = None;
    let mut in_inline = false;
    let mut in_phonetic = 0u32;
    let mut in_value = false;
    loop {
        let event = reader.read_event_into(&mut buf);
        match event {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == "c" => {
                let mut attrs = attributes(&e);
                cell = attrs
                    .get("r")
                    .and_then(|r| r.parse::<CellRef>().ok())
                    .map(|at| (at, attrs.remove("t"), String::new()));
            }
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "v" => in_value = true,
                "is" => in_inline = true,
                "rPh" => in_phonetic += 1,
                "t" if in_inline && in_phonetic == 0 => in_value = true,
                _ => {}
            },
            Ok(Event::Text(t)) => {
                if let (true, Some((_, _, value))) = (in_value, &mut cell) {
                    value.push_str(&t.xml10_content());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let (true, Some((_, _, value))) = (in_value, &mut cell) {
                    push_reference(value, &r);
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "v" | "t" => in_value = false,
                "is" => in_inline = false,
                "rPh" => in_phonetic = in_phonetic.saturating_sub(1),
                "c" => {
                    if let Some((at, kind, value)) = cell.take()
                        && let Some(input) = input(kind.as_deref(), &value, strings)
                    {
                        out.push((at, input));
                    }
                }
                "sheetData" => return out,
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
        buf.clear();
    }
}

/// Typed input for a cell of type `kind` (the `t` attribute) whose value
/// text is `raw`, following what calamine gives for the same cell.
fn input(kind: Option<&str>, raw: &str, strings: &[String]) -> Option<String> {
    let raw = raw.trim();
    match kind {
        Some("s") => strings
            .get(raw.parse::<usize>().ok()?)
            .map(|s| text_input(s)),
        Some("str" | "inlineStr" | "d") => (!raw.is_empty()).then(|| text_input(raw)),
        Some("b") => Some(if raw == "1" || raw.eq_ignore_ascii_case("true") {
            "TRUE".to_owned()
        } else {
            "FALSE".to_owned()
        }),
        // An error zcel does not know at all is kept as `#N/A`.
        Some("e") => Some(CellError::parse(raw).unwrap_or(CellError::NA).to_string()),
        _ => raw.parse::<f64>().ok().map(|n| n.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn reads_every_kind_of_cell_value() {
        let strings = shared_strings(
            r#"<sst><si><t>Item</t></si><si><r><t>Two </t></r><r><rPr/><t>runs</t></r><rPh><t>skip</t></rPh></si><si><t>a &amp; b &#x41;</t></si><si/></sst>"#,
        );
        assert_eq!(strings, ["Item", "Two runs", "a & b A", ""]);
        let sheet = r#"<worksheet><sheetData>
            <row r="1">
              <c r="A1" t="s"><v>0</v></c>
              <c r="B1" t="s"><v>1</v></c>
              <c r="C1"><v>1200.5</v></c>
              <c r="D1" t="n"><v>7</v></c>
              <c r="E1" t="b"><v>1</v></c>
              <c r="F1" t="e"><f>SORT(X1:X3)</f><v>#SPILL!</v></c>
              <c r="G1" t="e"><v>#N/A</v></c>
              <c r="H1" t="str"><f>CONCAT(A1,"!")</f><v>Item!</v></c>
              <c r="I1" t="inlineStr"><is><t>in &lt;line&gt;</t></is></c>
              <c r="J1" s="3"/>
              <c r="K1" t="str"><f>""</f><v></v></c>
              <c r="L1" t="e"><v>#FIELD!</v></c>
              <c r="L2" t="e"><v>#NULL!</v></c>
              <c r="L3" t="e"><v>#FUTURE!</v></c>
              <c r="M1" t="d"><v>2026-11-08</v></c>
              <c r="N1"><v>12</v></c>
            </row></sheetData><mergeCells><mergeCell ref="A1:B1"/></mergeCells></worksheet>"#;
        let cells = sheet_inputs(sheet.as_bytes(), &strings);
        let want: Vec<(CellRef, String)> = [
            ("A1", "Item"),
            ("B1", "Two runs"),
            ("C1", "1200.5"),
            ("D1", "7"),
            ("E1", "TRUE"),
            ("F1", "#SPILL!"),
            ("G1", "#N/A"),
            ("H1", "Item!"),
            ("I1", "in <line>"),
            ("L1", "#FIELD!"),
            ("L2", "#NULL!"),
            ("L3", "#N/A"),
            ("M1", "'2026-11-08"),
            ("N1", "12"),
        ]
        .iter()
        .map(|(a, v)| (at(a), (*v).to_owned()))
        .collect();
        assert_eq!(cells, want);
    }
}
