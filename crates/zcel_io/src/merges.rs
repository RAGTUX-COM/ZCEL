//! Merged cells in xlsx: read from, and written to, each worksheet's
//! `<mergeCells>`.

use std::fmt::Write;

use zcel_core::{Axis, Book, CellRange, CellRef, CellStyle, MAX_COLS, MAX_ROWS, SheetId};

use crate::archive::Archive;
use crate::cell_at;
use crate::layout::elements;
use crate::report::{LoadReport, NotUnderstood};

/// Merges the cells each worksheet merges (`<mergeCell ref>`); `sheets`
/// gives each sheet's name, zip entry and id. Merges that overlap one
/// already read, or that are too large or cannot be read, are left out and
/// reported.
pub(crate) fn read_merges(
    archive: &Archive,
    sheets: &[(&str, &str, SheetId)],
    book: &mut Book,
    report: &mut LoadReport,
) {
    for &(name, entry, sheet) in sheets {
        let Some(xml) = archive.read_entry(entry) else {
            continue;
        };
        let mut skipped = 0;
        for merge in elements(&xml, "mergeCell") {
            let Some(text) = merge.get("ref") else {
                continue;
            };
            let (a, b) = text.split_once(':').unwrap_or((text, text));
            let corner = |s: &str| {
                let (row, col) = crate::cells::position(s)?;
                cell_at(row as usize, col as usize)
            };
            match (corner(a), corner(b)) {
                (Some(start), Some(end))
                    if book.merge(sheet, CellRange::new(start, end)).is_ok() => {}
                _ => skipped += 1,
            }
        }
        report.not_understood(NotUnderstood::Merges, Some(name), skipped);
    }
}

/// The sheet's `<mergeCells>`; `None` when it merges nothing. As Excel
/// does, only the ranges are written: the cells in them are those that
/// have something of their own, and the looks of a merged column or row
/// are the column's or the row's. The writer's own way fills each range
/// with blank cells, a million for a column.
pub(crate) fn element(book: &Book, sheet: SheetId) -> Option<String> {
    let mut merges = book.merges(sheet).to_vec();
    if merges.is_empty() {
        return None;
    }
    merges.sort_unstable_by_key(|m| (m.start, m.end));
    let mut out = format!(r#"<mergeCells count="{}">"#, merges.len());
    for m in merges {
        let _ = write!(out, r#"<mergeCell ref="{}:{}"/>"#, m.start, m.end);
    }
    Some(out + "</mergeCells>")
}

/// The looks to write for whole columns or rows (`axis`) that merges
/// cover from end to end, with their lines: a look given to such a merge
/// in zcel is a layer over the block, which the cells listed for saving
/// follow only as far as the sheet is used, where Excel writes it as the
/// column's or the row's. The last cell of a line has nothing of its own
/// but by that layer, or by one on the cell itself.
pub(crate) fn line_styles(book: &Book, sheet: SheetId, axis: Axis) -> Vec<(u32, CellStyle)> {
    let mut styles = Vec::new();
    for m in book.merges(sheet) {
        let (whole, first, last) = match axis {
            Axis::Cols => (m.rows() == MAX_ROWS, m.start.col, m.end.col),
            Axis::Rows => (m.cols() == MAX_COLS, m.start.row, m.end.row),
        };
        if !whole {
            continue;
        }
        for line in first..=last {
            let end = match axis {
                Axis::Cols => CellRef::new(MAX_ROWS - 1, line),
                Axis::Rows => CellRef::new(line, MAX_COLS - 1),
            };
            let style = book.style_at(sheet, end);
            if !style.is_default() {
                styles.push((line, style));
            }
        }
    }
    styles
}

#[cfg(test)]
mod tests {
    use zcel_core::{
        Book, CellRange, CellRef, CellStyle, Color, HAlign, MAX_COLS, MAX_ROWS, SheetId, StylePatch,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap();
        CellRange::new(at(a), at(b))
    }

    fn sorted(book: &Book, sheet: SheetId) -> Vec<String> {
        let mut out: Vec<String> = book.merges(sheet).iter().map(ToString::to_string).collect();
        out.sort();
        out
    }

    #[test]
    fn merged_cells_round_trip() {
        let mut book = Book::new();
        let first = book.first_sheet();
        let second = book.add_sheet(Some("Other"), None).unwrap();
        book.set_input(first, at("A1"), "Title").unwrap();
        book.set_input(first, at("C3"), "=1+1").unwrap();
        book.merge(first, range("A1:D1")).unwrap();
        book.merge(first, range("C3:D6")).unwrap();
        book.merge(second, range("B2:B3")).unwrap();
        let centered = StylePatch {
            h_align: Some(HAlign::Center),
            ..StylePatch::default()
        };
        book.set_style(first, range("A1:D1"), centered);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("merged.xlsx");
        crate::save(&book, first, &path).unwrap();
        let again = crate::load(&path).unwrap().book;
        let (one, two) = (again.first_sheet(), again.sheet_by_name("Other").unwrap());
        assert_eq!(sorted(&again, one), ["A1:D1", "C3:D6"]);
        assert_eq!(sorted(&again, two), ["B2:B3"]);
        assert_eq!(again.input(one, at("A1")).as_deref(), Some("Title"));
        assert_eq!(again.input(one, at("C3")).as_deref(), Some("=1+1"));
        assert_eq!(again.len(one), 2, "the other merged cells stay empty");
        assert_eq!(again.style_at(one, at("A1")).h_align, HAlign::Center);
        assert_eq!(again.style_at(one, at("C4")), CellStyle::default());

        // CSV has no merged cells: it holds just the values.
        let csv = crate::read_csv(&crate::write_csv(&again, one)).unwrap();
        assert!(csv.merges(csv.first_sheet()).is_empty());
        assert_eq!(csv.len(csv.first_sheet()), 2);
    }

    /// As Excel writes them, merged columns and rows are their ranges and
    /// the columns' and rows' looks, not a cell for each place in them: a
    /// column's million blanks took over a gigabyte.
    #[test]
    fn whole_columns_and_rows_are_merged_without_their_cells() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let fill = StylePatch {
            fill: Some(Some(Color::rgb(0xFFFF00))),
            ..StylePatch::default()
        };
        let mut merges = Vec::new();
        for i in 0..200 {
            let column = CellRange::new(
                CellRef::new(300, i * 3),
                CellRef::new(MAX_ROWS - 1, i * 3 + 1),
            );
            let row = CellRange::new(CellRef::new(i, 0), CellRef::new(i, MAX_COLS - 1));
            merges.extend([column, row]);
        }
        // From the first row on too.
        let whole = CellRange::new(CellRef::new(0, 700), CellRef::new(MAX_ROWS - 1, 701));
        let other = book.add_sheet(Some("Whole"), None).unwrap();
        book.merge(other, whole).unwrap();
        book.set_style(other, whole, fill);
        book.set_input(other, whole.start, "heading").unwrap();
        for range in &merges {
            book.merge(s, *range).unwrap();
        }
        book.set_style(s, merges[1], fill);
        book.set_input(s, merges[2].start, "column").unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("whole.xlsx");
        let started = std::time::Instant::now();
        crate::save(&book, s, &path).unwrap();
        assert!(started.elapsed().as_secs() < 30);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        for i in 0..zip.len() {
            let part = zip.by_index(i).unwrap();
            assert!(
                part.size() < 100_000,
                "{:?} is {}",
                part.name(),
                part.size()
            );
        }
        let again = crate::load(&path).unwrap().book;
        let (one, two) = (again.first_sheet(), again.sheet_by_name("Whole").unwrap());
        assert_eq!(sorted(&again, one), sorted(&book, s));
        assert_eq!(sorted(&again, two), sorted(&book, other));
        for (sheet, theirs, cells) in [
            (s, one, [merges[1].start, merges[1].end, merges[2].start]),
            (
                other,
                two,
                [whole.start, whole.end, CellRef::new(5000, 701)],
            ),
        ] {
            for at in cells {
                assert_eq!(again.style_at(theirs, at), book.style_at(sheet, at), "{at}");
                assert_eq!(again.input(theirs, at), book.input(sheet, at), "{at}");
            }
        }
    }
}
