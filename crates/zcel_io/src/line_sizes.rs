//! Heights of rows, as the book has them. The writer rounds them to whole
//! pixels of a 96 dpi screen and says someone set every height, after which
//! Excel no longer fits the row to what is typed into it. This puts the book's own on the rows it wrote
//! (`outline::with_widths` does so for columns).

use std::collections::BTreeMap;
use std::ops::Range;

use zcel_core::{Book, RowHeight, SheetId};

use crate::package::Tag;

/// The tallest a row is in Excel's files, in points, and the widest a
/// column, in characters.
pub(crate) const MAX_ROW_POINTS: f32 = 409.6;
pub(crate) const MAX_COL_CHARS: f32 = 255.;

/// A sheet's row heights.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct LineSizes {
    rows: BTreeMap<u32, RowHeight>,
    /// The height of the other rows, and whether someone set it.
    row: Option<RowHeight>,
}

impl LineSizes {
    pub(crate) fn of(book: &Book, sheet: SheetId) -> Self {
        let set = book.custom_default_row_height(sheet);
        let usual = RowHeight::fitted(book.default_row_height(sheet));
        Self {
            rows: book.row_heights(sheet).collect(),
            row: Some(set.map_or(usual, RowHeight::custom)),
        }
    }

    /// Whether the generated worksheet part `xml` says anything else. A
    /// large sheet that does not is better left as it is: packing it again
    /// takes longer than all else a save does to it.
    pub(crate) fn differ(&self, xml: &str) -> bool {
        !self.rows.is_empty() || (self.default_tag(xml)).is_some_and(|(at, tag)| xml[at] != tag)
    }

    /// A generated worksheet part with them.
    pub(crate) fn write(&self, xml: &str) -> String {
        let xml = self.write_rows(xml);
        self.write_default(xml)
    }

    /// `<sheetFormatPr>`, which the writer always writes, with the height,
    /// and where it is.
    fn default_tag(&self, xml: &str) -> Option<(Range<usize>, String)> {
        let height = self.row?;
        let start = xml.find("<sheetFormatPr")?;
        let end = start + xml[start..].find('>')? + 1;
        let mut tag = Tag::parse(&xml[start..end])?;
        tag.set("defaultRowHeight", height.points.to_string());
        if height.custom {
            tag.set("customHeight", "1");
        } else {
            tag.remove("customHeight");
        }
        Some((start..end, tag.to_xml("")))
    }

    fn write_default(&self, xml: String) -> String {
        match self.default_tag(&xml) {
            Some((at, tag)) => format!("{}{tag}{}", &xml[..at.start], &xml[at.end..]),
            None => xml,
        }
    }

    fn write_rows(&self, xml: &str) -> String {
        const OPEN: &str = "<row r=\"";
        if self.rows.is_empty() {
            return xml.to_owned();
        }
        let sized = |tag: &mut Tag, height: &RowHeight| {
            tag.set("ht", height.points.to_string());
            if height.custom {
                tag.set("customHeight", "1".to_owned());
            } else {
                tag.remove("customHeight");
            }
        };
        let new_row = |row: u32, height: &RowHeight| {
            let mut tag = Tag {
                name: "row".to_owned(),
                attrs: vec![("r".to_owned(), (row + 1).to_string())],
            };
            sized(&mut tag, height);
            tag.to_xml("")
        };
        if let Some(at) = xml.find("<sheetData/>") {
            let rows: String = self.rows.iter().map(|(r, h)| new_row(*r, h)).collect();
            let rest = &xml[at + "<sheetData/>".len()..];
            return format!("{}<sheetData>{rows}</sheetData>{rest}", &xml[..at]);
        }
        let Some(end) = xml.find("</sheetData>") else {
            return xml.to_owned();
        };
        let mut out = String::with_capacity(xml.len() + self.rows.len() * 16);
        let mut left = self.rows.iter().peekable();
        let mut done = 0;
        while left.peek().is_some()
            && let Some(start) = xml[done..end].find(OPEN).map(|i| done + i)
            && let Some(close) = xml[start..end].find('>').map(|i| start + i + 1)
            && let Some(mut tag) = Tag::parse(&xml[start..close])
            && let Some(row) = tag
                .get("r")
                .and_then(|r| r.parse::<u32>().ok()?.checked_sub(1))
        {
            out.push_str(&xml[done..start]);
            while let Some((before, height)) = left.next_if(|(r, _)| **r < row) {
                out.push_str(&new_row(*before, height));
            }
            done = close;
            let Some((_, height)) = left.next_if(|(r, _)| **r == row) else {
                out.push_str(&xml[start..close]);
                continue;
            };
            sized(&mut tag, height);
            let empty = tag.to_xml("");
            if xml[..close].ends_with("/>") {
                out.push_str(&empty);
            } else {
                out.push_str(empty.trim_end_matches("/>"));
                out.push('>');
            }
        }
        out.push_str(&xml[done..end]);
        for (row, height) in left {
            out.push_str(&new_row(*row, height));
        }
        out.push_str(&xml[end..]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A save of a million cells took 0.6 s longer while each sheet was
    /// written again, heights or not.
    #[test]
    fn a_sheet_of_usual_heights_is_left_as_it_is() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let written = r#"<worksheet><sheetFormatPr defaultRowHeight="15"/><sheetData/>"#;
        assert!(!LineSizes::of(&book, sheet).differ(written));
        assert!(LineSizes::of(&book, sheet).differ(&written.replace("15", "20.25")));
        book.set_row_height(sheet, 3, Some(RowHeight::custom(30.)));
        assert!(LineSizes::of(&book, sheet).differ(written));
    }

    #[test]
    fn rows_get_their_own_heights() {
        let sizes = LineSizes {
            rows: [
                (0, RowHeight::fitted(20.15)),
                (2, RowHeight::custom(15.)),
                (5, RowHeight::fitted(30.)),
            ]
            .into(),
            row: None,
        };
        let xml = r#"<sheetData><row r="1" spans="1:2" ht="20.25" customHeight="1"><c r="A1"/></row><row r="2"/><row r="4"><c r="A4"/></row></sheetData><x/>"#;
        assert_eq!(
            sizes.write(xml),
            r#"<sheetData><row r="1" spans="1:2" ht="20.15"><c r="A1"/></row><row r="2"/><row r="3" ht="15" customHeight="1"/><row r="4"><c r="A4"/></row><row r="6" ht="30"/></sheetData><x/>"#
        );
        let empty = LineSizes {
            rows: [(1, RowHeight::fitted(30.))].into(),
            ..LineSizes::default()
        };
        assert_eq!(
            empty.write("<sheetData/>"),
            r#"<sheetData><row r="2" ht="30"/></sheetData>"#
        );
    }
}
