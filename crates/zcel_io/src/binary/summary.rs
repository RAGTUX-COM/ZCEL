//! The document properties of an .xls workbook ([MS-OLEPS]): two streams
//! of a compound file, each a list of numbered values.

use std::fmt::Write;

use super::model::{DECLARATION, text_value};
use super::reader::Bytes;
use crate::delimited::Encoding;

/// The core and the extended properties as an .xlsx package has them,
/// from the bytes of `SummaryInformation` and
/// `DocumentSummaryInformation`; `None` for one with nothing to say.
pub(super) fn parts(summary: &[u8], more: &[u8]) -> [Option<String>; 2] {
    let (summary, more) = (List::read(summary), List::read(more));
    let mut core = String::new();
    let mut add = |tag: &str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            let _ = write!(core, "<{tag}>{}</{tag}>", text_value(&value));
        }
    };
    add("dc:title", summary.text(2));
    add("dc:subject", summary.text(3));
    add("dc:creator", summary.text(4));
    add("cp:keywords", summary.text(5));
    add("dc:description", summary.text(6));
    add("cp:lastModifiedBy", summary.text(8));
    add("cp:lastPrinted", summary.time(11));
    add("cp:category", more.text(2));
    add("cp:contentStatus", more.text(27));
    for (tag, number) in [("dcterms:created", 12), ("dcterms:modified", 13)] {
        if let Some(time) = summary.time(number) {
            let _ = write!(core, r#"<{tag} xsi:type="dcterms:W3CDTF">{time}</{tag}>"#);
        }
    }
    let mut app = String::new();
    for (tag, number) in [("Manager", 14), ("Company", 15)] {
        if let Some(value) = more.text(number).filter(|v| !v.is_empty()) {
            let _ = write!(app, "<{tag}>{}</{tag}>", text_value(&value));
        }
    }
    let part = |root: &str, spaces: &str, inner: String| {
        (!inner.is_empty()).then(|| format!("{DECLARATION}<{root} {spaces}>{inner}</{root}>"))
    };
    [
        part(
            "cp:coreProperties",
            r#"xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#,
            core,
        ),
        part(
            "Properties",
            r#"xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes""#,
            app,
        ),
    ]
}

/// The property that is the signature of the macros, from its length on.
pub(super) fn signature(more: &[u8]) -> Option<&[u8]> {
    Some(List::read(more).value(24, 65)?.0)
}

/// Whether the workbook has properties of its own beside those every
/// document has: they are in a second list, by names of their own.
pub(super) fn has_own(more: &[u8]) -> bool {
    let named = || -> Option<bool> {
        if Bytes(more.get(24..)?).u32()? < 2 {
            return None;
        }
        let list = List::at(more, Bytes(more.get(64..)?).u32()? as usize)?;
        // The names, in the code page's bytes, by the values' numbers.
        let (_, at) = list.places.iter().find(|(number, _)| *number == 0)?;
        let mut r = Bytes(list.data.get(*at..)?);
        let wide = list.code_page == 1200;
        for _ in 0..r.u32()? {
            r.u32()?;
            let count = r.u32()? as usize;
            let name = if wide {
                let padded = count.checked_mul(2)?.checked_next_multiple_of(4)?;
                r.take(padded)?.iter().copied().step_by(2).collect()
            } else {
                r.take(count)?.to_vec()
            };
            // Those that start so are the program's.
            if !name.starts_with(b"_PID_") {
                return Some(true);
            }
        }
        Some(false)
    };
    named().unwrap_or(false)
}

/// The first list of values in a stream.
#[derive(Default)]
struct List<'a> {
    /// The list's bytes, which the values' places count from.
    data: &'a [u8],
    places: Vec<(u32, usize)>,
    code_page: u16,
}

impl<'a> List<'a> {
    fn read(stream: &'a [u8]) -> Self {
        Self::parse(stream).unwrap_or_default()
    }

    fn parse(stream: &'a [u8]) -> Option<Self> {
        // The byte order, versions, the count of lists and the first's id.
        Self::at(stream, Bytes(stream.get(44..)?).u32()? as usize)
    }

    /// The list that starts at `start`.
    fn at(stream: &'a [u8], start: usize) -> Option<Self> {
        let data = stream.get(start..)?;
        let mut r = Bytes(data.get(4..)?);
        let count = r.u32()?;
        let mut list = Self {
            data,
            places: Vec::new(),
            code_page: 1252,
        };
        for _ in 0..count {
            let Some(place) = r.u32().zip(r.u32()) else {
                break;
            };
            list.places.push((place.0, place.1 as usize));
        }
        if let Some(mut r) = list.value(1, 2) {
            list.code_page = r.u16()?;
        }
        Some(list)
    }

    /// The bytes of the value `number`, when it is of type `kind`.
    fn value(&self, number: u32, kind: u32) -> Option<Bytes<'a>> {
        let (_, at) = self.places.iter().find(|(n, _)| *n == number)?;
        let mut r = Bytes(self.data.get(*at..)?);
        (r.u32()? == kind).then_some(r)
    }

    fn text(&self, number: u32) -> Option<String> {
        if let Some(mut r) = self.value(number, 31) {
            let count = r.u32()? as usize;
            return Some(r.utf16(count)?.trim_end_matches('\0').to_owned());
        }
        let mut r = self.value(number, 30)?;
        let size = r.u32()? as usize;
        let bytes = r.take(size)?;
        let encoding = match self.code_page {
            1200 => Encoding::Utf16Le,
            1252 => Encoding::Windows1252,
            65001 => Encoding::Utf8,
            // Better none than one with other letters in it.
            _ if !bytes.is_ascii() => return None,
            _ => Encoding::Utf8,
        };
        let text = encoding.decode(bytes);
        Some(text.trim_end_matches('\0').to_owned())
    }

    /// A time, as the package's properties write it.
    fn time(&self, number: u32) -> Option<String> {
        let mut r = self.value(number, 64)?;
        let (low, high) = (r.u32()?, r.u32()?);
        // Tenths of microseconds since 1601.
        let seconds = (u64::from(high) << 32 | u64::from(low)) / 10_000_000;
        if seconds == 0 {
            return None;
        }
        let (mut days, time) = (seconds / 86_400, seconds % 86_400);
        let leap =
            |y: u64| y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
        let mut year = 1601 + days / 146_097 * 400;
        days %= 146_097;
        while days >= 365 + u64::from(leap(year)) {
            days -= 365 + u64::from(leap(year));
            year += 1;
        }
        let february = 28 + u64::from(leap(year));
        let mut month = 1;
        for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
            if days < length {
                break;
            }
            days -= length;
            month += 1;
        }
        Some(format!(
            "{year:04}-{month:02}-{:02}T{:02}:{:02}:{:02}Z",
            days + 1,
            time / 3600,
            time / 60 % 60,
            time % 60
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list of names is a stream's second, after the one every document
    /// has.
    #[test]
    fn properties_of_ones_own_are_noticed() {
        let two = |names: &[&str]| {
            let mut list = vec![0; 4];
            list.extend(1_u32.to_le_bytes());
            list.extend(0_u32.to_le_bytes());
            list.extend(16_u32.to_le_bytes());
            list.extend((names.len() as u32).to_le_bytes());
            for (i, name) in names.iter().enumerate() {
                list.extend((i as u32 + 2).to_le_bytes());
                list.extend((name.len() as u32 + 1).to_le_bytes());
                list.extend(name.as_bytes());
                list.push(0);
            }
            let mut out = vec![0; 68];
            out[24] = 2;
            out[64] = 68;
            out.extend(list);
            out
        };
        assert!(has_own(&two(&["_PID_HLINKS", "Project"])));
        assert!(!has_own(&two(&["_PID_HLINKS"])));
        assert!(!has_own(&stream(&[(2, 30, b"\x02\0\0\0A\0")])));
        let whole = two(&["Project"]);
        for end in 0..whole.len() {
            let _ = has_own(&whole[..end]);
        }
    }

    /// A stream with one list of values, each after its type.
    fn stream(values: &[(u32, u32, &[u8])]) -> Vec<u8> {
        let mut places = Vec::new();
        let mut data = Vec::new();
        for (number, kind, value) in values {
            places.extend(number.to_le_bytes());
            places.extend((8 + values.len() as u32 * 8 + data.len() as u32).to_le_bytes());
            data.extend(kind.to_le_bytes());
            data.extend(*value);
        }
        let mut out = vec![0; 44];
        out.extend(48_u32.to_le_bytes());
        out.extend((8 + (places.len() + data.len()) as u32).to_le_bytes());
        out.extend((values.len() as u32).to_le_bytes());
        out.extend(places);
        out.extend(data);
        out
    }

    #[test]
    fn values_are_read_by_their_type_and_code_page() {
        let bytes = stream(&[
            (1, 2, &1252_u32.to_le_bytes()),
            (2, 30, b"\x06\0\0\0Caf\xE9 \0"),
            (4, 30, b"\x04\0\0\0A&B\0"),
            // 2000-02-29 12:34:56.
            (12, 64, &125_963_012_960_000_000_u64.to_le_bytes()),
            (13, 64, &0_u64.to_le_bytes()),
        ]);
        let list = List::read(&bytes);
        assert_eq!(list.text(2).as_deref(), Some("Café "));
        assert_eq!(list.time(12).as_deref(), Some("2000-02-29T12:34:56Z"));
        assert_eq!(list.time(13), None);
        let [core, app] = parts(&bytes, &[]);
        let core = core.unwrap();
        assert!(core.contains("<dc:creator>A&amp;B</dc:creator>"), "{core}");
        assert_eq!(app, None);

        // Letters of a code page zcel does not read are left out.
        let bytes = stream(&[
            (1, 2, &1251_u32.to_le_bytes()),
            (2, 30, b"\x02\0\0\0\xC0\0"),
        ]);
        assert_eq!(List::read(&bytes).text(2), None);
        for end in 0..bytes.len() {
            let _ = parts(&bytes[..end], &bytes[..end]);
        }
    }
}
