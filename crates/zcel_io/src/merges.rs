//! Merged cells in xlsx: read from, and written to, each worksheet's
//! `<mergeCells>`.

use rust_xlsxwriter::Worksheet;
use zcel_core::{Book, CellRange, SheetId};

use crate::archive::Archive;
use crate::layout::elements;
use crate::report::{LoadReport, NotUnderstood};
use crate::{Error, cell_at};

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

/// Writes the sheet's merged ranges. The writer fills them with blank
/// cells, so this goes before the cells' own values and styles, which then
/// replace those blanks.
pub(crate) fn write_merges(
    book: &Book,
    sheet: SheetId,
    worksheet: &mut Worksheet,
) -> Result<(), Error> {
    let mut merges = book.merges(sheet).to_vec();
    merges.sort_unstable_by_key(|m| (m.start, m.end));
    let blank = crate::styles::default_format(&book.default_font());
    for m in merges {
        // MAX_COLS is 16 384, so every column fits in a u16.
        worksheet.merge_range(
            m.start.row,
            m.start.col as u16,
            m.end.row,
            m.end.col as u16,
            "",
            &blank,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRange, CellRef, CellStyle, HAlign, SheetId, StylePatch};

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
}
