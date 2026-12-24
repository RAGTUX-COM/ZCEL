//! FORECAST.ETS in files: `excel-oracle/forecast-ets.xlsx`, saved by
//! Excel 365 for Windows (`tools/oracle/windows/make-forecast-ets.ps1`),
//! has calls zcel declines to work out, whose stored values must outlive
//! being opened and saved.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calamine::{Data, Reader, Xlsx, open_workbook};
use zcel_core::{
    Anchor, Book, CellError, CellRange, CellRef, CellValue, DrawingKind, Follows, ForecastSheet,
    Marker, NumberFormat,
};

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/excel-oracle/forecast-ets.xlsx")
}

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

/// The numbers a file stores, by sheet and cell.
fn stored(path: &Path) -> BTreeMap<(String, CellRef), f64> {
    let mut file: Xlsx<_> = open_workbook(path).unwrap();
    let mut out = BTreeMap::new();
    for name in file.sheet_names() {
        let range = file.worksheet_range(&name).unwrap();
        let (row, col) = range.start().unwrap();
        for (r, c, data) in range.used_cells() {
            let cell = CellRef::new(row + r as u32, col + c as u32);
            match data {
                Data::Float(n) => drop(out.insert((name.clone(), cell), *n)),
                Data::Int(n) => drop(out.insert((name.clone(), cell), *n as f64)),
                Data::DateTime(d) => drop(out.insert((name.clone(), cell), d.as_f64())),
                Data::String(_) | Data::Empty => {}
                other => panic!("{name}!{cell}: {other:?}"),
            }
        }
    }
    out
}

/// Holds the book to the numbers Excel stored, cell for cell.
fn shows(book: &Book, excel: &BTreeMap<(String, CellRef), f64>) {
    for ((name, cell), want) in excel {
        let sheet = book.sheet_by_name(name).unwrap();
        match book.get(sheet, *cell) {
            Some(CellValue::Number(n)) if (n - want).abs() <= 1e-9 * want.abs() => {}
            other => panic!("{name}!{cell}: {other:?}, Excel stored {want}"),
        }
    }
}

#[test]
fn forecasts_zcel_declines_keep_what_excel_stored() {
    let excel = stored(&fixture());
    let loaded = zcel_io::load(&fixture()).unwrap();
    let mut book = loaded.book;
    shows(&book, &excel);
    let uneven = book.sheet_by_name("Uneven").unwrap();
    let kept = book.kept_formula(uneven, at("D2")).unwrap();
    assert_eq!(kept.formula, "FORECAST.ETS(45014,B2:B13,A2:A13,0)");
    // One zcel works out is a formula like any other, and so is one that
    // reads a kept one.
    let sales = book.sheet_by_name("Sales").unwrap();
    assert!(book.is_formula(sales, at("D8")));
    assert!(book.is_formula(sales, at("D7")));

    // The same after a change elsewhere, and in the file saved.
    book.apply(&[(sales, at("K1"), "1".to_owned())]);
    book.calculate_now();
    shows(&book, &excel);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.xlsx");
    zcel_io::save(&book, sales, &path).unwrap();
    let again = stored(&path);
    for (cell, want) in &excel {
        let got = again.get(cell).copied().unwrap_or(f64::NAN);
        assert!((got - want).abs() <= 1e-9 * want.abs(), "{cell:?}: {got}");
    }
    let formulas = |path: &Path| {
        let mut file: Xlsx<_> = open_workbook(path).unwrap();
        file.sheet_names()
            .iter()
            .flat_map(|name| {
                let range = file.worksheet_formula(name).unwrap();
                let (row, col) = range.start().unwrap();
                range
                    .used_cells()
                    .map(|(r, c, f)| {
                        let cell = CellRef::new(row + r as u32, col + c as u32);
                        (name.clone(), cell, f.clone())
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(formulas(&path), formulas(&fixture()));
    shows(&zcel_io::load(&path).unwrap().book, &excel);
}

#[test]
fn a_formula_kept_for_its_value_is_worked_out_once_typed_again() {
    let mut book = zcel_io::load(&fixture()).unwrap().book;
    let uneven = book.sheet_by_name("Uneven").unwrap();
    let text = book.input(uneven, at("D2")).unwrap().into_owned();
    let undo = book.apply(&[(uneven, at("D2"), text)]);
    assert_eq!(
        book.get(uneven, at("D2")),
        Some(&CellValue::Error(CellError::NA))
    );
    book.apply_inputs(&undo);
    assert!(book.kept_formula(uneven, at("D2")).is_some());
}

/// Files spell the four functions with a prefix.
#[test]
fn the_four_functions_are_written_with_their_prefix_and_read_back() {
    let calls = [
        "FORECAST.ETS(9,B1:B8,A1:A8,0)",
        "FORECAST.ETS.CONFINT(9,B1:B8,A1:A8,0.9,0)",
        "FORECAST.ETS.SEASONALITY(B1:B8,A1:A8)",
        "FORECAST.ETS.STAT(B1:B8,A1:A8,1,0)",
    ];
    let mut book = Book::new();
    let s = book.first_sheet();
    for r in 0..8u32 {
        book.set_input(s, CellRef::new(r, 0), &(r + 1).to_string())
            .unwrap();
        book.set_input(s, CellRef::new(r, 1), &(r * r % 5 + r).to_string())
            .unwrap();
    }
    for (r, call) in calls.iter().enumerate() {
        book.set_input(s, CellRef::new(r as u32, 3), &format!("={call}"))
            .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("prefixed.xlsx");
    zcel_io::save(&book, s, &path).unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let s2 = again.first_sheet();
    for (r, call) in calls.iter().enumerate() {
        let cell = CellRef::new(r as u32, 3);
        assert!(xml.contains(&format!(">_xlfn.{call}</f>")), "{call}: {xml}");
        assert_eq!(again.input(s2, cell).as_deref(), Some(&*format!("={call}")));
        assert_eq!(again.get(s2, cell), book.get(s, cell), "{call}");
    }
}

/// The Forecast Sheet command's sheet, tables, formulas and chart are
/// those read back from the file it is saved in.
#[test]
fn a_forecast_sheet_survives_a_file() {
    let mut book = Book::new();
    let source = book.first_sheet();
    for i in 0..24u32 {
        let value = f64::from([5, 8, 12, 7, 4, 6][i as usize % 6] * 10 + i);
        book.set_number(source, CellRef::new(i, 0), f64::from(45_300 + i));
        book.set_number(source, CellRef::new(i, 1), value);
    }
    let days = CellRange::new(at("A1"), at("A24"));
    book.set_format(source, days, NumberFormat::new("m/d/yyyy"));
    let ask = ForecastSheet {
        timeline: (source, days),
        values: (source, CellRange::new(at("B1"), at("B24"))),
        start: None,
        end: 45_330.,
        confidence: Some(0.9),
        season: 6,
        zeros: false,
        aggregation: 1,
        columns: false,
        statistics: true,
    };
    let (sheet, chart, _) = book.add_forecast_sheet(&ask).unwrap();
    let anchor = Anchor::TwoCell {
        from: Marker::default(),
        to: Marker {
            col: 5,
            row: 9,
            ..Marker::default()
        },
        follows: Follows::MoveAndSize,
        size: None,
    };
    let chart = zcel_io::chart_in_its_style(&chart.unwrap(), &book, sheet);
    book.add_drawing(sheet, anchor, DrawingKind::Chart(Arc::new(chart)), None);

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("forecast.xlsx");
    zcel_io::save(&book, sheet, &path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let made = again.sheet_ids()[0];
    let used = book.used_range(sheet).unwrap();
    assert_eq!(again.used_range(made), Some(used));
    let cells = |book: &Book, sheet| -> Vec<(CellRef, String, Option<CellValue>, Option<String>)> {
        book.inputs_in(sheet, used)
            .into_iter()
            .map(|(at, input)| {
                let format = book.format_at(sheet, at).map(|f| f.code().to_owned());
                (at, input.into_owned(), book.get(sheet, at).cloned(), format)
            })
            .collect()
    };
    assert_eq!(cells(&again, made), cells(&book, sheet));
    let forecast = again.input(made, at("C26")).unwrap();
    assert_eq!(forecast, "=FORECAST.ETS(A26,$B$2:$B$25,$A$2:$A$25,6,1)");
    let tables =
        |book: &Book, sheet| -> Vec<CellRange> { book.tables_on(sheet).map(|t| t.range).collect() };
    assert_eq!(tables(&again, made), tables(&book, sheet));
    assert_eq!(again.drawings(made).count(), 1);
}
