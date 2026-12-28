//! Heights of rows and widths of columns, as the book has them. The writer
//! rounds both to whole pixels of a 96 dpi screen and says someone set
//! every height, after which Excel no longer fits the row to what is typed
//! into it. This puts the book's own on the rows and columns it wrote.

use std::collections::BTreeMap;

use zcel_core::{Book, RowHeight, SheetId};

use crate::package::Tag;

/// The tallest a row is in Excel's files, in points, and the widest a
/// column, in characters.
pub(crate) const MAX_ROW_POINTS: f32 = 409.6;
pub(crate) const MAX_COL_CHARS: f64 = 255.;

/// A width as Excel writes it: in full when it is a whole number of 256ths
/// of a character, as Excel's own are.
pub(crate) fn chars(width: f32) -> String {
    let exact = f64::from(width);
    if (exact * 256.).fract() == 0. {
        exact.to_string()
    } else {
        width.to_string()
    }
}

/// A sheet's row heights and column widths.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct LineSizes {
    rows: BTreeMap<u32, RowHeight>,
    cols: BTreeMap<u32, f32>,
    /// The height of the other rows, and whether someone set it.
    row: Option<RowHeight>,
    /// The width of the other columns, where it is known.
    col: Option<f32>,
}

impl LineSizes {
    pub(crate) fn of(book: &Book, sheet: SheetId) -> Self {
        let set = book.custom_default_row_height(sheet);
        let usual = RowHeight::fitted(book.default_row_height(sheet));
        Self {
            rows: book.row_heights(sheet).collect(),
            cols: book.col_widths(sheet).collect(),
            row: Some(set.map_or(usual, RowHeight::custom)),
            col: book.plain_col_width(sheet),
        }
    }

    /// A generated worksheet part with them.
    pub(crate) fn write(&self, xml: &str) -> String {
        let xml = self.write_cols(xml);
        let xml = self.write_rows(&xml);
        self.write_default(xml)
    }

    /// The height on `<sheetFormatPr>`, which the writer always writes.
    fn write_default(&self, xml: String) -> String {
        let element = self.row.and_then(|height| {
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
        });
        match element {
            Some((at, tag)) => format!("{}{tag}{}", &xml[..at.start], &xml[at.end..]),
            None => xml,
        }
    }

    fn write_cols(&self, xml: &str) -> String {
        const OPEN: &str = "<cols>";
        let Some(start) = xml.find(OPEN).map(|i| i + OPEN.len()) else {
            return xml.to_owned();
        };
        let Some(end) = xml[start..].find("</cols>").map(|i| start + i) else {
            return xml.to_owned();
        };
        let mut out = xml[..start].to_owned();
        for part in xml[start..end].split_inclusive('>') {
            let bounds = Tag::parse(part).and_then(|tag| {
                let at = |key| tag.get(key)?.parse::<u32>().ok()?.checked_sub(1);
                Some((at("min")?, at("max")?, tag))
            });
            let Some((min, max, tag)) = bounds else {
                out.push_str(part);
                continue;
            };
            // Columns a pixel rounds to one width may differ in theirs.
            let mut from = min;
            while from <= max {
                let width = self.cols.get(&from);
                let mut to = from;
                while to < max && self.cols.get(&(to + 1)) == width {
                    to += 1;
                }
                let mut tag = tag.clone();
                tag.set("min", (from + 1).to_string());
                tag.set("max", (to + 1).to_string());
                if let Some(width) = width {
                    tag.set("width", chars(*width));
                    tag.set("customWidth", "1");
                } else if let Some(width) = self.col
                    && tag.get("customWidth").is_none()
                {
                    tag.set("width", chars(width));
                }
                out.push_str(&tag.to_xml(""));
                from = to + 1;
            }
        }
        out.push_str(&xml[end..]);
        out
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

    #[test]
    fn rows_and_columns_get_their_own_sizes() {
        let sizes = LineSizes {
            rows: [
                (0, RowHeight::fitted(20.15)),
                (2, RowHeight::custom(15.)),
                (5, RowHeight::fitted(30.)),
            ]
            .into(),
            cols: [(0, 10.074_219), (1, 10.1), (2, 10.1)].into(),
            row: None,
            col: None,
        };
        let xml = r#"<cols><col min="1" max="3" width="10.1" customWidth="1"/><col min="5" max="5" width="9.1" hidden="1"/></cols><sheetData><row r="1" spans="1:2" ht="20.25" customHeight="1"><c r="A1"/></row><row r="2"/><row r="4"><c r="A4"/></row></sheetData><x/>"#;
        assert_eq!(
            sizes.write(xml),
            r#"<cols><col min="1" max="1" width="10.07421875" customWidth="1"/><col min="2" max="3" width="10.1" customWidth="1"/><col min="5" max="5" width="9.1" hidden="1"/></cols><sheetData><row r="1" spans="1:2" ht="20.15"><c r="A1"/></row><row r="2"/><row r="3" ht="15" customHeight="1"/><row r="4"><c r="A4"/></row><row r="6" ht="30"/></sheetData><x/>"#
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
