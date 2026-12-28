//! Row and column groups in the files zcel writes: `outlineLevel` on each
//! grouped `<row>` and `<col>`, the deepest levels on `<sheetFormatPr>`,
//! the side of the summary lines in `<outlinePr>`, and `collapsed` on the
//! lines the book marks so.
//!
//! The writer has the levels and the side. It marks a line collapsed only
//! as the line after a group it hides, while Excel's marks can be on any
//! line (the line before a group when summaries are above, or a line whose
//! group has since gone), so those are written into the sheet afterwards.

use rust_xlsxwriter::Worksheet;
use zcel_core::print::{DEFAULT_COL_CHARS, base_col_px};
use zcel_core::{Axis, Book, ColWidth, DefaultColWidth, MAX_OUTLINE_LEVEL, SheetId};

use crate::Error;
use crate::package::{Tag, children, local, split_element};

/// Gives the writer the sheet's groups: each run of lines at a level or
/// deeper is one more group, which adds up to every line's level.
pub(crate) fn write_groups(
    book: &Book,
    sheet: SheetId,
    worksheet: &mut Worksheet,
) -> Result<(), Error> {
    for axis in [Axis::Rows, Axis::Cols] {
        let levels: Vec<(u32, u8)> = book.outline_levels(sheet, axis).collect();
        for depth in 1..=MAX_OUTLINE_LEVEL {
            let mut run: Option<(u32, u32)> = None;
            let close = |run: (u32, u32), worksheet: &mut Worksheet| match axis {
                Axis::Rows => worksheet.group_rows(run.0, run.1).map(drop),
                // MAX_COLS is 16 384, so every column fits in a u16.
                Axis::Cols => worksheet
                    .group_columns(run.0 as u16, run.1 as u16)
                    .map(drop),
            };
            for &(line, level) in &levels {
                if level < depth {
                    continue;
                }
                run = match run {
                    Some((first, last)) if last + 1 == line => Some((first, line)),
                    Some(done) => {
                        close(done, worksheet)?;
                        Some((line, line))
                    }
                    None => Some((line, line)),
                };
            }
            match run {
                Some(done) => close(done, worksheet)?,
                None => break,
            }
        }
    }
    if book.outline_summary_before(sheet, Axis::Rows) {
        worksheet.group_symbols_above(true);
    }
    if book.outline_summary_before(sheet, Axis::Cols) {
        worksheet.group_symbols_to_left(true);
    }
    Ok(())
}

/// What of a sheet's groups is written into its part once the writer is
/// done: the rows and columns marked collapsed, zero-based and in order,
/// and the deepest level on each axis, which the writer leaves out for
/// rows and columns it holds nothing else about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Collapsed {
    rows: Vec<u32>,
    cols: Vec<u32>,
    row_depth: u8,
    col_depth: u8,
}

impl Collapsed {
    /// The sheet's marks and depths, if it has any.
    pub(crate) fn of(book: &Book, sheet: SheetId) -> Option<Self> {
        let marks = Self {
            rows: book.outline_collapsed(sheet, Axis::Rows).collect(),
            cols: book.outline_collapsed(sheet, Axis::Cols).collect(),
            row_depth: book.outline_depth(sheet, Axis::Rows),
            col_depth: book.outline_depth(sheet, Axis::Cols),
        };
        (marks != Self::default()).then_some(marks)
    }

    /// A generated worksheet part with the marks on its rows and columns
    /// and the depths on its `<sheetFormatPr>`.
    pub(crate) fn write(&self, xml: &str) -> String {
        let xml = with_depths(xml, self.row_depth, self.col_depth);
        let xml = mark_cols(&xml, &self.cols, "collapsed");
        if self.rows.is_empty() {
            return xml;
        }
        mark_rows(
            &xml,
            self.rows.iter().copied(),
            " collapsed=\"1\"",
            u32::MAX,
        )
    }
}

/// The part with `outlineLevelRow` and `outlineLevelCol` on its
/// `<sheetFormatPr>` as given, left out when 0.
fn with_depths(xml: &str, rows: u8, cols: u8) -> String {
    let Some(start) = xml.find("<sheetFormatPr") else {
        return xml.to_owned();
    };
    let Some(end) = xml[start..].find('>').map(|i| start + i + 1) else {
        return xml.to_owned();
    };
    let Some(mut tag) = Tag::parse(&xml[start..end]) else {
        return xml.to_owned();
    };
    for (key, depth) in [("outlineLevelRow", rows), ("outlineLevelCol", cols)] {
        tag.attrs.retain(|(k, _)| k != key);
        if depth > 0 {
            tag.set(key, depth.to_string());
        }
    }
    format!("{}{}{}", &xml[..start], tag.to_xml(""), &xml[end..])
}

/// A generated worksheet part whose rows from `first` on are all hidden,
/// and which says that rows without an element are (`zeroHeight`): the
/// rows above all have one, and those that have one below say they are
/// hidden.
pub(crate) fn hide_rest(xml: &str, first: u32) -> String {
    mark_rows(xml, 0..first, "", first)
}

/// The part with ` collapsed="1"`, or whatever `mark` is, on each of
/// `rows`; a row the part has no element for gets one, in its place. The
/// elements from the row `hidden` on are marked hidden.
fn mark_rows(xml: &str, rows: impl Iterator<Item = u32>, mark: &str, hidden: u32) -> String {
    let new_row = |row: u32| format!("<row r=\"{}\"{mark}/>", row + 1);
    if let Some(at) = xml.find("<sheetData/>") {
        let rows: String = rows.map(new_row).collect();
        return format!(
            "{}<sheetData>{rows}</sheetData>{}",
            &xml[..at],
            &xml[at + "<sheetData/>".len()..]
        );
    }
    let Some(end) = xml.find("</sheetData>") else {
        return xml.to_owned();
    };
    let mut out = String::with_capacity(xml.len() + rows.size_hint().0 * 32);
    let mut left = rows.peekable();
    let mut done = 0;
    const OPEN: &str = "<row r=\"";
    while let Some(found) = xml[done..end].find(OPEN) {
        let start = done + found;
        let number = start + OPEN.len();
        let Some(len) = xml[number..].find('"') else {
            break;
        };
        // Rows are numbered from 1 in the file.
        let Some(row) = xml[number..number + len]
            .parse::<u32>()
            .ok()
            .and_then(|r| r.checked_sub(1))
        else {
            break;
        };
        out.push_str(&xml[done..start]);
        while let Some(before) = left.next_if(|r| *r < row) {
            out.push_str(&new_row(before));
        }
        let Some(close) = xml[start..].find('>').map(|i| start + i) else {
            done = start;
            break;
        };
        // The end of the start tag, before the slash of an empty element.
        let tag_end = if xml[..close].ends_with('/') {
            close - 1
        } else {
            close
        };
        out.push_str(&xml[start..tag_end]);
        if left.next_if_eq(&row).is_some() {
            out.push_str(mark);
        }
        if row >= hidden && !xml[start..tag_end].contains(" hidden=\"") {
            out.push_str(" hidden=\"1\"");
        }
        done = tag_end;
    }
    out.push_str(&xml[done..end]);
    for row in left {
        out.push_str(&new_row(row));
    }
    out.push_str(&xml[end..]);
    out
}

/// The `<col>` elements of a worksheet part, and where in it the element
/// around them starts and ends: where it belongs, if there is none.
fn col_elements(xml: &str) -> Option<(usize, usize, Vec<Tag>)> {
    if let (Some(start), Some(close)) = (xml.find("<cols>"), xml.find("</cols>")) {
        let end = close + "</cols>".len();
        let elements = children(&xml[start..end])
            .iter()
            .filter_map(|c| Tag::parse(&c.xml))
            .collect();
        return Some((start, end, elements));
    }
    let at = xml.find("<sheetData")?;
    Some((at, at, Vec::new()))
}

/// The columns a `<col>` is for, numbered from 1.
fn span(tag: &Tag) -> Option<(u32, u32)> {
    let number = |key: &str| tag.get(key).and_then(|v| v.parse::<u32>().ok());
    number("min").zip(number("max"))
}

/// The part with every column of `cols`, which come in order, in an element
/// that `write` was given with what the column has, and all others in ones
/// it was given with `None`. An element covering columns that have
/// different things is split, and a column with no `<col>` gets one.
fn with_cols<T: PartialEq>(
    xml: &str,
    cols: impl Iterator<Item = (u32, T)>,
    write: impl Fn(&mut Tag, Option<&T>),
) -> String {
    let Some((start, end, elements)) = col_elements(xml) else {
        return xml.to_owned();
    };
    let mut out = String::new();
    let mut put = |from: &Tag, min: u32, max: u32, what: Option<&T>| {
        let mut tag = from.clone();
        tag.set("min", min.to_string());
        tag.set("max", max.to_string());
        write(&mut tag, what);
        out.push_str(&tag.to_xml(""));
    };
    let bare = Tag {
        name: "col".to_owned(),
        attrs: Vec::new(),
    };
    // From 1, as the file numbers them.
    let mut left = cols.map(|(c, what)| (c + 1, what)).peekable();
    for element in &elements {
        let Some((min, max)) = span(element) else {
            continue;
        };
        while let Some((col, what)) = left.next_if(|(c, _)| *c < min) {
            put(&bare, col, col, Some(&what));
        }
        let mut next = min;
        while let Some((col, what)) = left.next_if(|(c, _)| *c <= max) {
            if next < col {
                put(element, next, col - 1, None);
            }
            let mut last = col;
            while last < max
                && left
                    .next_if(|(c, w)| *c == last + 1 && *w == what)
                    .is_some()
            {
                last += 1;
            }
            put(element, col, last, Some(&what));
            next = last + 1;
        }
        if next <= max {
            put(element, next, max, None);
        }
    }
    for (col, what) in left {
        put(&bare, col, col, Some(&what));
    }
    if out.is_empty() {
        return xml.to_owned();
    }
    format!("{}<cols>{out}</cols>{}", &xml[..start], &xml[end..])
}

/// The width a file gives a column that has an element for another reason
/// (a style, a group) and none of its own: that of the sheet's others, as
/// a screen at 100% counts them in new books' font, or as the file says it
/// of a column nobody sized (`plain`).
pub(crate) fn usual_width(default: DefaultColWidth, plain: Option<f32>) -> f32 {
    const DIGIT: f32 = 7.;
    if let (None, Some(width)) = (default.width, plain) {
        return width;
    }
    match (default.width, default.base) {
        (Some(width), _) => width,
        (None, Some(base)) => (base_col_px(base, DIGIT) / DIGIT * 256.).floor() / 256.,
        (None, None) => DEFAULT_COL_CHARS,
    }
}

/// Whether a column nobody sized and `width` wide is one of the sheet's
/// usual ones: on scaled screens the pixels round to a little more or less
/// than at 100%. Other programs give columns any width without saying that
/// someone set it.
pub(crate) fn is_usual_width(default: DefaultColWidth, width: f32) -> bool {
    match default.width {
        Some(usual) => width == usual,
        None => (width - usual_width(default, None)).abs() < 0.5,
    }
}

/// The part with exactly these widths on these columns, which come in
/// order: the writer counts them in pixels of a 7-pixel digit, and says of
/// all but those of 64 that someone set them. The other columns that have
/// an element get the `usual` width there: Excel does not give them the
/// sheet's default, and hides those without any.
pub(crate) fn with_widths(xml: &str, widths: &[(u32, ColWidth)], usual: f32) -> String {
    let text = |width: f32| {
        // Files have widths to a 256th, which `f64` prints in full; any
        // other is printed as short as it was read.
        if (width * 256.).fract() == 0. {
            f64::from(width).to_string()
        } else {
            width.to_string()
        }
    };
    let flag = |tag: &mut Tag, key: &str, on: bool| match on {
        true => tag.set(key, "1"),
        false => tag.remove(key),
    };
    with_cols(xml, widths.iter().copied(), |tag, width| match width {
        Some(width) => {
            tag.set("width", text(width.chars));
            flag(tag, "bestFit", width.fitted);
            flag(tag, "customWidth", width.custom);
        }
        // A hidden one keeps the width of nothing Excel gives it too.
        None if tag.has("hidden") => {}
        None => tag.set("width", text(usual)),
    })
}

/// The part with `key="1"` on each of `cols`, which come in order.
fn mark_cols(xml: &str, cols: &[u32], key: &str) -> String {
    if cols.is_empty() {
        return xml.to_owned();
    }
    with_cols(xml, cols.iter().map(|c| (*c, ())), |tag, marked| {
        if marked.is_some() {
            tag.set(key, "1");
        }
    })
}

/// The children of a file's `<sheetPr>` with the sides of the outline's
/// summary lines as the generated `<outlinePr>` has them (`built`; none
/// when both are Excel's defaults). What else the file's `<outlinePr>`
/// says (`applyStyles`, `showOutlineSymbols`) stays.
pub(crate) fn with_summary_sides(inner: &str, built: Option<&Tag>) -> String {
    const SIDES: [&str; 2] = ["summaryBelow", "summaryRight"];
    let side = |key: &str| built.and_then(|t| t.get(key));
    let set = |tag: &mut Tag| {
        for key in SIDES {
            tag.attrs.retain(|(k, _)| k != key);
            if let Some(value) = side(key) {
                tag.set(key, value);
            }
        }
    };
    let kids = children(&format!("<sheetPr>{inner}</sheetPr>"));
    let mut out = Vec::new();
    let mut done = false;
    for kid in &kids {
        if local(&kid.name) != "outlinePr" {
            out.push(kid.xml.clone());
            continue;
        }
        done = true;
        let Some((mut tag, rest)) = split_element(&kid.xml) else {
            out.push(kid.xml.clone());
            continue;
        };
        set(&mut tag);
        if !tag.attrs.is_empty() || !rest.is_empty() {
            out.push(tag.to_xml(rest));
        }
    }
    if !done && SIDES.iter().any(|key| side(key).is_some()) {
        let mut tag = Tag {
            name: "outlinePr".to_owned(),
            attrs: Vec::new(),
        };
        set(&mut tag);
        let at = kids
            .iter()
            .position(|k| local(&k.name) != "tabColor")
            .unwrap_or(kids.len());
        out.insert(at, tag.to_xml(""));
    }
    out.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_are_put_on_their_columns_as_they_are() {
        let xml = r#"<worksheet><cols><col min="2" max="5" width="9.14" style="1"/></cols><sheetData/></worksheet>"#;
        let (custom, fitted) = (ColWidth::custom, ColWidth::fitted);
        let said = ColWidth {
            custom: false,
            ..custom(9.140_625)
        };
        let widths = [
            (0, custom(3.2)),
            (2, fitted(9.152_344)),
            (3, fitted(9.152_344)),
            (5, said),
        ];
        assert_eq!(
            with_widths(xml, &widths, 20.),
            concat!(
                r#"<worksheet><cols><col min="1" max="1" width="3.2" customWidth="1"/>"#,
                r#"<col min="2" max="2" width="20" style="1"/>"#,
                r#"<col min="3" max="4" width="9.15234375" style="1" bestFit="1" customWidth="1"/>"#,
                r#"<col min="5" max="5" width="20" style="1"/>"#,
                r#"<col min="6" max="6" width="9.140625"/></cols>"#,
                r#"<sheetData/></worksheet>"#
            )
        );
        let default = |base, width| usual_width(DefaultColWidth { base, width }, None);
        assert_eq!(default(None, None), 9.140_625);
        assert_eq!(default(Some(10), None), 11.425_781);
        assert_eq!(default(Some(10), Some(4.)), 4.);
    }

    fn collapsed(xml: &str, rows: &[u32]) -> String {
        mark_rows(xml, rows.iter().copied(), " collapsed=\"1\"", u32::MAX)
    }

    #[test]
    fn rows_above_hidden_ones_have_an_element_and_those_below_say_so() {
        let xml = |rows: &str| format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
        let cell = r#"<c r="B6"><v>1</v></c>"#;
        assert_eq!(
            hide_rest(
                &xml(&format!(
                    r#"<row r="2" ht="20"/><row r="5" hidden="1"/><row r="6">{cell}</row>"#
                )),
                3
            ),
            xml(&format!(
                r#"<row r="1"/><row r="2" ht="20"/><row r="3"/><row r="5" hidden="1"/><row r="6" hidden="1">{cell}</row>"#
            ))
        );
        assert_eq!(
            hide_rest("<worksheet><sheetData/></worksheet>", 1),
            xml(r#"<row r="1"/>"#)
        );
        assert_eq!(hide_rest(&xml(""), 0), xml(""));
    }

    #[test]
    fn summary_sides_replace_the_files_and_keep_its_other_settings() {
        let above = Tag::parse(r#"<outlinePr summaryBelow="0"/>"#).unwrap();
        assert_eq!(
            with_summary_sides(
                r#"<tabColor rgb="FFFF0000"/><outlinePr applyStyles="1" summaryRight="0"/><pageSetUpPr fitToPage="1"/>"#,
                Some(&above)
            ),
            r#"<tabColor rgb="FFFF0000"/><outlinePr applyStyles="1" summaryBelow="0"/><pageSetUpPr fitToPage="1"/>"#
        );
        assert_eq!(
            with_summary_sides(r#"<outlinePr summaryBelow="0"/><pageSetUpPr/>"#, None),
            "<pageSetUpPr/>"
        );
        assert_eq!(
            with_summary_sides(r#"<tabColor rgb="FFFF0000"/><pageSetUpPr/>"#, Some(&above)),
            r#"<tabColor rgb="FFFF0000"/><outlinePr summaryBelow="0"/><pageSetUpPr/>"#
        );
        assert_eq!(with_summary_sides("", None), "");
    }

    #[test]
    fn the_deepest_levels_go_on_the_sheet_format() {
        let xml = r#"<worksheet><sheetFormatPr defaultRowHeight="15" outlineLevelRow="1"/><sheetData/></worksheet>"#;
        assert_eq!(
            with_depths(xml, 3, 2),
            r#"<worksheet><sheetFormatPr defaultRowHeight="15" outlineLevelRow="3" outlineLevelCol="2"/><sheetData/></worksheet>"#
        );
        assert_eq!(
            with_depths(xml, 0, 0),
            r#"<worksheet><sheetFormatPr defaultRowHeight="15"/><sheetData/></worksheet>"#
        );
    }

    #[test]
    fn rows_are_marked_where_they_are_or_added_in_their_place() {
        let xml = r#"<worksheet><sheetData><row r="2" spans="1:1"><c r="A2"><v>1</v></c></row><row r="4" hidden="1" outlineLevel="1"/><row r="9"><c r="A9"><v>2</v></c></row></sheetData></worksheet>"#;
        assert_eq!(
            collapsed(xml, &[0, 1, 3, 5, 11]),
            concat!(
                r#"<worksheet><sheetData><row r="1" collapsed="1"/>"#,
                r#"<row r="2" spans="1:1" collapsed="1"><c r="A2"><v>1</v></c></row>"#,
                r#"<row r="4" hidden="1" outlineLevel="1" collapsed="1"/>"#,
                r#"<row r="6" collapsed="1"/><row r="9"><c r="A9"><v>2</v></c></row>"#,
                r#"<row r="12" collapsed="1"/></sheetData></worksheet>"#
            )
        );
        assert_eq!(
            collapsed("<worksheet><sheetData/></worksheet>", &[2]),
            r#"<worksheet><sheetData><row r="3" collapsed="1"/></sheetData></worksheet>"#
        );
        assert_eq!(collapsed(xml, &[]), xml);
    }

    #[test]
    fn columns_are_marked_splitting_the_spans_they_are_in() {
        let xml = r#"<worksheet><cols><col min="2" max="4" width="9.14" outlineLevel="1"/><col min="8" max="8" width="20" customWidth="1"/></cols><sheetData/></worksheet>"#;
        assert_eq!(
            mark_cols(xml, &[2, 5, 7, 9], "collapsed"),
            concat!(
                r#"<worksheet><cols><col min="2" max="2" width="9.14" outlineLevel="1"/>"#,
                r#"<col min="3" max="3" width="9.14" outlineLevel="1" collapsed="1"/>"#,
                r#"<col min="4" max="4" width="9.14" outlineLevel="1"/>"#,
                r#"<col min="6" max="6" collapsed="1"/>"#,
                r#"<col min="8" max="8" width="20" customWidth="1" collapsed="1"/>"#,
                r#"<col min="10" max="10" collapsed="1"/></cols><sheetData/></worksheet>"#
            )
        );
        assert_eq!(
            mark_cols("<worksheet><sheetData/></worksheet>", &[0], "collapsed",),
            r#"<worksheet><cols><col min="1" max="1" collapsed="1"/></cols><sheetData/></worksheet>"#
        );
    }

    #[test]
    fn fitted_widths_are_marked_and_read_back() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (col, width) in [
            (1, zcel_core::ColWidth::fitted(12.)),
            (2, zcel_core::ColWidth::custom(12.)),
            (3, zcel_core::ColWidth::fitted(12.)),
        ] {
            book.put_col_width(sheet, col, Some(width));
        }
        book.set_input(sheet, zcel_core::CellRef::new(0, 1), "1")
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fitted.xlsx");
        crate::save(&book, sheet, &path).unwrap();
        let again = crate::load(&path).unwrap().book;
        let sheet = again.first_sheet();
        let read: Vec<_> = again.col_width_settings(sheet).collect();
        let fitted: Vec<_> = read.iter().map(|(c, w)| (*c, w.fitted)).collect();
        assert_eq!(fitted, [(1, true), (2, false), (3, true)]);
    }
}
