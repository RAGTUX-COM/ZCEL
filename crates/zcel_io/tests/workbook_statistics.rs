//! Workbook Statistics counts what Excel's dialog counts, on every
//! visible sheet of the corpus and of the fixtures listed in
//! `tools/oracle/windows/workbook-statistics-cases.txt`, which
//! `workbook-statistics.ps1` read from Excel.

use std::collections::HashMap;
use std::path::Path;

use zcel_core::{Book, StatisticLine};

fn shown(lines: &[StatisticLine]) -> String {
    let lines: Vec<String> = lines.iter().map(|(l, n)| format!("{l}={n}")).collect();
    lines.join(" | ")
}

#[test]
fn the_counts_are_excels() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cases = std::fs::read_to_string(
        root.join("../../tools/oracle/windows/workbook-statistics-cases.txt"),
    )
    .unwrap();
    let mut books: HashMap<&str, Book> = HashMap::new();
    let mut wrong = Vec::new();
    let mut seen = 0;
    for line in cases.lines() {
        let mut parts = line.trim_end_matches('\r').split('\t');
        let mut next = || parts.next().unwrap();
        let (file, sheet, of_sheet, of_book) = (next(), next(), next(), next());
        let book = books.entry(file).or_insert_with(|| {
            let path = ["corpus", "excel-oracle"]
                .iter()
                .map(|dir| root.join("tests/fixtures").join(dir).join(file))
                .find(|p| p.exists())
                .unwrap();
            zcel_io::load(&path).unwrap().book
        });
        let id = book.sheet_by_name(sheet).unwrap();
        let ours = shown(&book.sheet_statistics(id).lines());
        if ours != of_sheet {
            wrong.push(format!(
                "{file} {sheet}\n  Excel {of_sheet}\n  zcel  {ours}"
            ));
        }
        let ours = shown(&book.statistics().lines(file.ends_with(".xlsm")));
        if ours != of_book {
            wrong.push(format!("{file}\n  Excel {of_book}\n  zcel  {ours}"));
        }
        seen += 1;
    }
    assert!(seen > 100, "{seen}");
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
