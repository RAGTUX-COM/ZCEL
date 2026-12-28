//! The document's properties: two streams beside the workbook's, each a
//! list of numbered values ([MS-OLEPS]). It is the way back from
//! `summary.rs`.

use super::super::super::source::{links, part};
use super::super::super::xml::Node;
use super::records::Put;
use crate::archive::Archive;
use crate::cells::unescape_excel;

const SUMMARY: &str = "/\u{5}SummaryInformation";
const MORE: &str = "/\u{5}DocumentSummaryInformation";
/// The kinds of lists, `F29F85E0-…` and `D5CDD502-…`.
const OF_SUMMARY: [u8; 16] = [
    0xE0, 0x85, 0x9F, 0xF2, 0xF9, 0x4F, 0x68, 0x10, 0xAB, 0x91, 8, 0, 0x2B, 0x27, 0xB3, 0xD9,
];
const OF_MORE: [u8; 16] = [
    2, 0xD5, 0xCD, 0xD5, 0x9C, 0x2E, 0x1B, 0x10, 0x93, 0x97, 8, 0, 0x2B, 0x2C, 0xF9, 0xAE,
];

/// The names of the streams and their bytes, with the `signature` of the
/// macros among them.
pub(super) fn streams(archive: &Archive, signature: Option<&[u8]>) -> [(&'static str, Vec<u8>); 2] {
    let of_package = links(archive, "");
    let list = |kind: &str| -> Node {
        let link = of_package.values().find(|link| link.kind == kind);
        link.and_then(|link| part(archive, &link.target))
            .unwrap_or_default()
    };
    let (core, app) = (list("core-properties"), list("extended-properties"));
    let said = |root: &Node, name: &str| {
        let text = root.child(name)?.text();
        Some(unescape_excel(&text).into_owned()).filter(|t| !t.is_empty())
    };
    let texts = |root: &Node, names: &[(u32, &str)]| -> Vec<(u32, String)> {
        names
            .iter()
            .filter_map(|(number, name)| Some((*number, said(root, name)?)))
            .collect()
    };
    let summary = texts(
        &core,
        &[
            (2, "dc:title"),
            (3, "dc:subject"),
            (4, "dc:creator"),
            (5, "cp:keywords"),
            (6, "dc:description"),
            (8, "cp:lastModifiedBy"),
        ],
    );
    let times: Vec<(u32, u64)> = [
        (11, "cp:lastPrinted"),
        (12, "dcterms:created"),
        (13, "dcterms:modified"),
    ]
    .into_iter()
    .filter_map(|(number, name)| Some((number, ticks(&said(&core, name)?)?)))
    .collect();
    let mut more = texts(&core, &[(2, "cp:category"), (27, "cp:contentStatus")]);
    more.extend(texts(&app, &[(14, "Manager"), (15, "Company")]));
    more.sort_by_key(|(number, _)| *number);
    [
        (SUMMARY, stream(OF_SUMMARY, &summary, &times, None)),
        (MORE, stream(OF_MORE, &more, &[], signature)),
    ]
}

/// A stream of one list: texts, and times after them or a signature.
fn stream(
    kind: [u8; 16],
    texts: &[(u32, String)],
    times: &[(u32, u64)],
    signature: Option<&[u8]>,
) -> Vec<u8> {
    // Letters of the usual Windows page, or any.
    let page = |text: &String| encoding_rs::WINDOWS_1252.encode(text).2;
    let narrow = !texts.iter().any(|(_, text)| page(text));
    let mut values: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut data = Vec::new();
    data.u32(2);
    data.u32(if narrow { 1252 } else { 65001 });
    values.push((1, data));
    for (number, text) in texts {
        let mut bytes = if narrow {
            encoding_rs::WINDOWS_1252.encode(text).0.into_owned()
        } else {
            text.clone().into_bytes()
        };
        bytes.push(0);
        let mut data = Vec::new();
        data.u32(30);
        data.u32(bytes.len() as u32);
        data.extend(bytes);
        data.resize(data.len().next_multiple_of(4), 0);
        values.push((*number, data));
    }
    for (number, time) in times {
        let mut data = Vec::new();
        data.u32(64);
        data.extend(time.to_le_bytes());
        values.push((*number, data));
    }
    if let Some(signature) = signature {
        let mut data = Vec::new();
        data.u32(65);
        data.extend(signature);
        values.push((24, data));
    }
    let mut out = Vec::new();
    // The byte order, and the system of Windows 10.
    out.extend([0xFE, 0xFF, 0, 0, 0x0A, 0, 2, 0]);
    out.extend([0; 16]);
    out.u32(1);
    out.extend(kind);
    out.u32(48);
    let mut at = 8 + 8 * values.len();
    let size = at + values.iter().map(|(_, data)| data.len()).sum::<usize>();
    out.u32(size as u32);
    out.u32(values.len() as u32);
    for (number, data) in &values {
        out.u32(*number);
        out.u32(at as u32);
        at += data.len();
    }
    values.iter().for_each(|(_, data)| out.extend(data));
    out
}

/// A time like `2026-12-27T10:00:00Z` in tenths of microseconds since 1601.
fn ticks(text: &str) -> Option<u64> {
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .map_while(|p| p.parse::<u64>().ok());
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let mut next = || parts.next().unwrap_or(0);
    let (hour, minute, second) = (next(), next(), next());
    if !(1601..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days, the year starting in March.
    let (y, m) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day;
    // Those of the first of January 1601.
    let days = days.checked_sub(584_695)?;
    Some((((days * 24 + hour) * 60 + minute) * 60 + second) * 10_000_000)
}

#[cfg(test)]
mod tests {
    use super::super::super::super::summary;
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        assert_eq!(ticks("1601-01-01T00:00:00Z"), Some(0));
        assert_eq!(ticks("2000-02-29T12:34:56Z"), Some(125_963_012_960_000_000));
        assert_eq!(ticks("2000-13-01T00:00:00Z"), None);
        for title in ["Café", "Ж <b>"] {
            let texts = [(2, title.to_owned()), (4, "An author".to_owned())];
            let times = [(12, ticks("2026-12-27T10:20:30Z").unwrap())];
            let bytes = stream(OF_SUMMARY, &texts, &times, None);
            let [core, _] = summary::parts(&bytes, &[]);
            let core = core.unwrap();
            let title = title.replace('<', "&lt;").replace('>', "&gt;");
            assert!(
                core.contains(&format!("<dc:title>{title}</dc:title>")),
                "{core}"
            );
            assert!(core.contains("2026-12-27T10:20:30Z"), "{core}");
        }
    }
}
