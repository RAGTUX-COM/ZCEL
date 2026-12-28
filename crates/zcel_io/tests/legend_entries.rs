//! Entries deleted from a chart's legend, which stay deleted in the file.

use std::path::Path;
use std::sync::Arc;

use zcel_core::chart::{Chart, ChartForm, LegendPos, Part, Trendline};
use zcel_core::{Anchor, Book, CellRange, CellRef, DrawingKind, Follows, Marker};

/// Three series, the first and the last with a trendline.
fn charted(book: &Book) -> Chart {
    let range = CellRange::new(CellRef::new(0, 0), CellRef::new(4, 3));
    let sheet = book.first_sheet();
    let mut chart = book
        .chart_from_range(sheet, range, ChartForm::ClusteredColumn)
        .unwrap();
    chart.legend = Some(LegendPos::Bottom);
    for n in [0, 2] {
        chart.plots[0].series[n].set_trendlines(vec![Trendline::default()]);
    }
    chart
}

fn read(book: &Book) -> Chart {
    let drawing = book.drawings(book.first_sheet()).next().unwrap();
    match &drawing.kind {
        DrawingKind::Chart(chart) => Chart::clone(chart),
        other => panic!("{other:?}"),
    }
}

/// Written new, then saved again over that file with one more gone. Kept
/// for Excel to read where a folder is named for it: it says four entries
/// of the first file, and three of the second.
#[test]
fn deleted_entries_are_saved_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let kept = std::env::var_os("ZCEL_ORACLE_DIR");
    let out = kept.as_deref().map_or(dir.path(), Path::new);
    let (new, again) = (out.join("entries-new.xlsx"), out.join("entries-again.xlsx"));
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, line) in ["M N S E", "a 1 2 3", "b 2 4 5", "c 4 5 6", "d 3 7 9"]
        .iter()
        .enumerate()
    {
        for (col, text) in line.split(' ').enumerate() {
            book.set_input(sheet, CellRef::new(row as u32, col as u32), text)
                .unwrap();
        }
    }
    let mut chart = charted(&book);
    assert!(chart.delete_part(Part::LegendEntry(1)));
    let place = Anchor::TwoCell {
        from: Marker::new(4, 0, 1, 0),
        to: Marker::new(11, 0, 16, 0),
        follows: Follows::MoveAndSize,
        size: None,
    };
    let kind = DrawingKind::Chart(Arc::new(chart.clone()));
    let id = book.add_drawing(sheet, place, kind, None).unwrap();
    zcel_io::save_as(&book, sheet, &new, None).unwrap();
    assert_eq!(read(&zcel_io::load(&new).unwrap().book).legend_hidden, [1]);
    assert!(chart.delete_part(Part::LegendEntry(3)));
    assert!(book.set_chart(sheet, id, chart));
    zcel_io::save_as(&book, sheet, &again, Some(&new)).unwrap();
    let back = read(&zcel_io::load(&again).unwrap().book);
    assert_eq!(back.legend_hidden, [1, 3]);
    assert_eq!(back.all_series().count(), 3);
}
