//! Fill > Series against Excel: `tests/oracle/series.txt` holds what
//! `Range.DataSeries` wrote for each case (see
//! `tools/oracle/windows/series.ps1`), and zcel's series must be the
//! same numbers in the same cells.

use zcel_core::series::{DateUnit, SeriesChoices, SeriesKind, series_values};
use zcel_core::{Book, CellRange, CellRef, CellValue, MAX_COLS, MAX_ROWS, NumberFormat};

fn at(s: &str) -> CellRef {
    s.parse().unwrap()
}

fn range(s: &str) -> CellRange {
    match s.split_once(':') {
        Some((a, b)) => CellRange::new(at(a), at(b)),
        None => CellRange::single(at(s)),
    }
}

#[test]
fn series_are_excels() {
    let text = include_str!("oracle/series.txt");
    let mut cases = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        let (case, expected) = line.split_once(" => ").unwrap();
        let parts: Vec<&str> = case.split(" | ").collect();
        let (name, cells, selection, choices) = (parts[0], parts[1], parts[2], parts[3]);
        let words: Vec<&str> = choices.split(' ').collect();
        if words[1] == "autofill" {
            // The fill handle's series: `zcel_core::fill` and the grid's tests.
            continue;
        }
        cases += 1;
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let mut edits = Vec::new();
        for cell in split_cells(cells) {
            let (cell_at, value) = cell.split_once('=').unwrap();
            let value = match value.split_once('@') {
                Some((number, format)) => {
                    let format = format.replace('\\', "");
                    book.set_format(sheet, range(cell_at), NumberFormat::new(format));
                    number
                }
                None => value,
            };
            edits.push((sheet, at(cell_at), value.to_owned()));
        }
        book.apply(&edits);
        let unit = match words[2] {
            "day" => DateUnit::Day,
            "weekday" => DateUnit::Weekday,
            "month" => DateUnit::Month,
            _ => DateUnit::Year,
        };
        let choices = SeriesChoices {
            kind: match words[1] {
                "linear" => SeriesKind::Linear,
                "growth" => SeriesKind::Growth,
                _ => SeriesKind::Date(unit),
            },
            step: words[3].parse().unwrap_or(1.),
            stop: words[4].parse().ok(),
            trend: words[5] == "yes",
        };
        let rows = words[0] == "rows";
        let selection = range(selection);
        let lanes = if rows {
            selection.start.row..=selection.end.row
        } else {
            selection.start.col..=selection.end.col
        };
        for lane in lanes {
            let cell = |i: u32| {
                if rows {
                    CellRef::new(lane, selection.start.col + i)
                } else {
                    CellRef::new(selection.start.row + i, lane)
                }
            };
            let len = if rows {
                selection.cols()
            } else {
                selection.rows()
            };
            let now: Vec<Option<f64>> = (0..len)
                .map(|i| match book.get(sheet, cell(i)) {
                    Some(CellValue::Number(n)) => Some(*n),
                    _ => None,
                })
                .collect();
            let room = if rows {
                MAX_COLS - selection.start.col
            } else {
                MAX_ROWS - selection.start.row
            };
            let Some(values) = series_values(&now, &choices, room as usize, book.date_system())
            else {
                continue;
            };
            let edits: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| (sheet, cell(i as u32), format!("{v}")))
                .collect();
            book.apply(&edits);
        }
        let expected = expected.split(" | format ").next().unwrap();
        for cell in split_cells(expected) {
            let (cell_at, value) = cell.split_once('=').unwrap();
            let got = book.get(sheet, at(cell_at));
            match (value.parse::<f64>(), got) {
                (Ok(want), Some(CellValue::Number(got))) => assert!(
                    (want - got).abs() <= 1e-12 * want.abs().max(1.),
                    "{name}: {cell_at} is {got}, Excel has {want}"
                ),
                (Err(_), Some(CellValue::Text(got))) => {
                    assert_eq!(got.as_ref() as &str, value, "{name}: {cell_at}")
                }
                (_, got) => panic!("{name}: {cell_at} is {got:?}, Excel has {value}"),
            }
        }
        // And nothing where Excel has nothing.
        let filled = split_cells(expected).count();
        let ours = book.inputs_in(sheet, range("A1:H12")).len();
        assert_eq!(ours, filled, "{name}: cells filled");
    }
    assert!(cases > 50, "{cases} cases");
}

/// `A1=1 A2=Item 1 B1=x` split at the cells.
fn split_cells(cells: &str) -> impl Iterator<Item = &str> {
    let bytes = cells.as_bytes();
    let mut starts = vec![0];
    for i in 1..bytes.len() {
        let rest = &cells[i..];
        let mut chars = rest.chars();
        if bytes[i - 1] == b' '
            && chars.next().is_some_and(|c| ('A'..='H').contains(&c))
            && rest[1..]
                .split_once('=')
                .is_some_and(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            starts.push(i);
        }
    }
    let mut ends: Vec<usize> = starts.iter().skip(1).map(|s| s - 1).collect();
    ends.push(cells.len());
    starts
        .into_iter()
        .zip(ends)
        .map(move |(a, b)| &cells[a..b])
        .filter(|c| !c.is_empty())
}
