use super::*;

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    let (from, to) = s.split_once(':').unwrap();
    CellRange::new(at(from), at(to))
}

/// A case of `excel.txt`: the source, what was asked, and the sheet Excel
/// made.
#[derive(Default)]
struct Case<'a> {
    name: &'a str,
    source: Vec<(&'a str, &'a str, &'a str)>,
    asked: Vec<&'a str>,
    made: Vec<[&'a str; 4]>,
    tables: Vec<&'a str>,
    kinds: Vec<&'a str>,
}

fn cases() -> Vec<Case<'static>> {
    let mut cases: Vec<Case> = Vec::new();
    for line in include_str!("excel.txt").lines() {
        if let Some(name) = line.strip_prefix("=== ") {
            cases.push(Case {
                name,
                ..Case::default()
            });
            continue;
        }
        let Some(case) = cases.last_mut() else {
            continue;
        };
        let parts: Vec<&str> = line.split('\t').collect();
        match parts[..] {
            ["S", cell, input, format] => case.source.push((cell, input, format)),
            ["O", ref asked @ ..] => case.asked = asked.to_vec(),
            ["R", cell, formula, format, value] => {
                case.made.push([cell, formula, format, value]);
            }
            ["T", range, _] => case.tables.push(range),
            ["C", kind, _] => case.kinds.push(kind),
            _ => panic!("{line}"),
        }
    }
    cases
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.)
}

/// The book of a case's source, and what the case asks of it.
fn asked(case: &Case) -> (Book, ForecastSheet) {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (cell, input, format) in &case.source {
        book.set_input(sheet, at(cell), input).unwrap();
        if *format != "General" {
            let range = CellRange::single(at(cell));
            book.set_format(sheet, range, NumberFormat::new(*format));
        }
    }
    let number = |i: usize| case.asked[i].parse::<f64>().ok();
    let ask = ForecastSheet {
        timeline: (sheet, range(case.asked[0])),
        values: (sheet, range(case.asked[1])),
        start: number(2),
        end: number(3).unwrap_or(f64::NAN),
        confidence: Some(number(4).unwrap_or(0.95)),
        season: number(5).unwrap_or(1.) as usize,
        zeros: number(6) == Some(0.),
        aggregation: number(7).unwrap_or(1.) as usize,
        columns: number(8) == Some(1.),
        statistics: case.asked[9] == "True",
    };
    (book, ask)
}

#[test]
fn the_sheet_is_the_one_excel_makes() {
    let mut seen = 0;
    for case in cases() {
        let (mut book, ask) = asked(&case);
        if ask.end.is_nan() {
            // Excel makes a sheet without a forecast; zcel asks for an end.
            assert_eq!(book.add_forecast_sheet(&ask), Err(ForecastError::End));
            continue;
        }
        let (sheet, chart, _) = book.add_forecast_sheet(&ask).unwrap();
        assert_eq!(book.sheet_index(sheet), Some(0), "{}", case.name);
        for [cell, formula, format, value] in &case.made {
            let place = format!("{} {cell}", case.name);
            let got = book.input(sheet, at(cell)).unwrap_or_default();
            if formula.starts_with('=') {
                assert_eq!(&got, formula, "{place}");
            } else if let Ok(n) = formula.parse::<f64>() {
                let same = got.parse::<f64>().is_ok_and(|g| close(g, n));
                assert!(same, "{place}: {got}, Excel {formula}");
            } else {
                assert_eq!(&got, formula, "{place}");
            }
            let code = book
                .format_at(sheet, at(cell))
                .map_or("General", |f| f.code());
            assert_eq!(&code, format, "{place}");
            // The season Excel finds may be one zcel does not know.
            match (book.get(sheet, at(cell)), value.parse::<f64>()) {
                (Some(CellValue::Number(n)), Ok(v)) => {
                    assert!(close(*n, v), "{place}: {n}, Excel {v}");
                }
                (Some(CellValue::Error(CellError::NA)), _) if ask.season == 1 => {}
                (got, Ok(v)) => panic!("{place}: {got:?}, Excel {v}"),
                _ => {}
            }
            seen += 1;
        }
        let used = book.used_range(sheet).unwrap();
        let last = case.made.iter().map(|m| at(m[0]).row).max().unwrap();
        assert_eq!(used.end.row, last, "{}", case.name);
        assert_eq!(
            book.inputs_in(sheet, used).len(),
            case.made.len(),
            "{}",
            case.name
        );
        let tables: Vec<String> = book.tables_on(sheet).map(|t| t.range.to_string()).collect();
        assert_eq!(tables, case.tables, "{}", case.name);
        let chart = chart.unwrap();
        assert_eq!(
            chart.all_series().count(),
            case.kinds.len(),
            "{}",
            case.name
        );
    }
    assert!(seen > 1200, "{seen}");
}

#[test]
fn what_cannot_be_forecast_is_refused() {
    let book = || {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in 0..12 {
            book.set_number(sheet, CellRef::new(row, 0), f64::from(row));
            book.set_number(sheet, CellRef::new(row, 1), f64::from(row * row % 7));
        }
        (book, sheet)
    };
    let (mut first, sheet) = book();
    let ask = ForecastSheet {
        timeline: (sheet, range("A1:A12")),
        values: (sheet, range("B1:B12")),
        start: None,
        end: 15.,
        confidence: Some(0.95),
        season: 0,
        zeros: false,
        aggregation: 1,
        columns: false,
        statistics: false,
    };
    let with = |change: &dyn Fn(&mut ForecastSheet)| {
        let mut ask = ask.clone();
        change(&mut ask);
        let (mut book, _) = book();
        let refused = book.add_forecast_sheet(&ask).map(|_| ());
        assert_eq!(book.sheet_ids().len(), 1 + usize::from(refused.is_ok()));
        refused
    };
    assert_eq!(with(&|_| ()), Ok(()));
    assert_eq!(with(&|a| a.end = 11.), Err(ForecastError::End));
    assert_eq!(with(&|a| a.start = Some(12.)), Err(ForecastError::Start));
    assert_eq!(with(&|a| a.start = Some(-1.)), Err(ForecastError::Start));
    assert_eq!(
        with(&|a| a.confidence = Some(1.)),
        Err(ForecastError::Confidence)
    );
    assert_eq!(with(&|a| a.season = 9000), Err(ForecastError::Season));
    assert_eq!(
        with(&|a| a.values.1 = range("B1:B9")),
        Err(ForecastError::Ranges)
    );
    assert_eq!(
        with(&|a| a.values.1 = range("B1:C6")),
        Err(ForecastError::Ranges)
    );
    assert_eq!(with(&|a| a.end = 9e9), Err(ForecastError::TooLong));
    // Without bounds there is the forecast alone.
    let plain = ForecastSheet {
        confidence: None,
        ..ask.clone()
    };
    let (made, _, _) = first.add_forecast_sheet(&plain).unwrap();
    assert_eq!(first.used_range(made).unwrap().to_string(), "A1:C17");
    // A word among the numbers.
    let (mut book, sheet) = book();
    book.set_input(sheet, at("B5"), "none").unwrap();
    let refused = book.add_forecast_sheet(&ask).map(|_| ());
    assert_eq!(refused, Err(ForecastError::NotNumbers));
}

#[test]
fn the_dialog_starts_from_a_season_ahead() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for i in 0..28u32 {
        let value = f64::from([5, 7, 9, 20, 9, 7, 6][i as usize % 7]) + f64::from(i) / 10.;
        book.set_number(sheet, CellRef::new(i, 0), 45300. + f64::from(i));
        book.set_number(sheet, CellRef::new(i, 1), value);
    }
    let ranges = ["A1:A28", "B1:B28"].map(|r| (sheet, range(r)));
    let offered = book.forecast_defaults(ranges[0], ranges[1]).unwrap();
    assert_eq!(offered.season, Some(7));
    assert_eq!((offered.first, offered.last), (45300., 45327.));
    assert_eq!(offered.end, 45334.);
}

/// A long forecast is asked whether to go on between its parts, and ends
/// as soon as it is told not to: a sheet nobody waits for is not worked
/// out to its end.
#[test]
fn a_forecast_sheet_stops_when_told_to() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for i in 0..40u32 {
        book.set_number(sheet, CellRef::new(i, 0), f64::from(i + 1));
        book.set_number(sheet, CellRef::new(i, 1), f64::from(i % 7 + i));
    }
    let ask = ForecastSheet {
        timeline: (sheet, range("A1:A40")),
        values: (sheet, range("B1:B40")),
        start: None,
        // Thirty thousand forecasts, each with its two bounds.
        end: 30_040.,
        confidence: Some(0.95),
        season: 7,
        zeros: false,
        aggregation: 1,
        columns: false,
        statistics: false,
    };
    let mut asked = 0;
    let mut stopped = book.clone();
    let made = stopped.add_forecast_sheet_watched(&ask, &mut |share| {
        assert!((0. ..=1.).contains(&share));
        asked += 1;
        asked < 3
    });
    assert_eq!(made, Ok(None));
    assert_eq!(asked, 3);
    // Two parts were written, of the many there are.
    let written = stopped.sheet_ids()[0];
    assert_ne!(written, sheet);
    assert!(stopped.used_range(written).unwrap().rows() < 10_000);
    // Left alone it is asked often, and makes the sheet.
    let mut asked = 0;
    let made = book.add_forecast_sheet_watched(&ask, &mut |_| {
        asked += 1;
        true
    });
    let (made, _, _) = made.unwrap().unwrap();
    assert!(asked > 20, "{asked}");
    let last = book.input(made, at("C30041")).unwrap_or_default();
    assert!(last.starts_with("=FORECAST.ETS(A30041,"), "{last}");
    assert!(matches!(
        book.get(made, at("C30041")),
        Some(CellValue::Number(_))
    ));
}
