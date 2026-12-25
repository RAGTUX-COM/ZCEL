use super::*;
use crate::CellValue;

/// Columns zcel fills with what was plainly meant, where Excel's fill goes
/// wrong after the first rows: `cat; dog;bird` for a list, `2025/02/15`
/// with the example's day, `Gr` and `AlT` for two letters of two words.
const EXCEL_ODD: [&str; 9] = [
    "list with other marks",
    "compact date with dashes",
    "two letters of each",
    "iban groups",
    "unit last",
    "dots",
    "country short",
    "month short",
    "ip last",
];

/// Long cells in many columns have more ways to be cut than are tried: the
/// search gives up once it has done its share of work, wherever it is
/// then, and is as soon over on a fast computer as its work is.
#[test]
fn a_search_without_end_is_given_up() {
    let word = "ab cd-ef, gh.ij/kl:mn;op_qr ";
    let cell = word.repeat(9);
    let rows: Vec<Vec<String>> = (0..300)
        .map(|i| (0..12).map(|c| format!("{cell}{i}x{c}")).collect())
        .collect();
    let mut examples = vec![None; 300];
    examples[0] = Some(cell[..250].to_owned());
    examples[1] = Some(cell[..250].to_owned());
    let work = Work::new(PATIENCE / 50);
    assert_eq!(fill(&rows, &examples, &work), None);
    assert!(work.is_out());
}

/// Work left undone never changes what is filled: with less of it a column
/// is filled the same or not at all, and with as much, always the same.
#[test]
fn less_work_fills_the_same_or_nothing() {
    let rows = [
        cells(&["Ada Lovelace", "ada@example.com"]),
        cells(&["Grace Brewster Hopper", "grace@example.org"]),
        cells(&["Alan Turing", "alan@example.net"]),
        cells(&["Edsger W. Dijkstra", "ed@example.com"]),
    ];
    let examples = [Some("Lovelace"), Some("Hopper"), None, None];
    let examples = examples.map(|e| e.map(str::to_owned));
    let whole = Work::new(PATIENCE);
    let full = fill(&rows, &examples, &whole).unwrap();
    assert_eq!(full[2].as_deref(), Some("Turing"));
    let used = PATIENCE - whole.left.get();
    for hundredth in 0..=101 {
        let made = fill(&rows, &examples, &Work::new(used * hundredth / 100));
        match made {
            None => assert!(hundredth <= 100, "{hundredth}"),
            Some(made) => assert_eq!(made, full, "{hundredth}"),
        }
    }
}

fn cells(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|t| (*t).to_owned()).collect()
}

/// Whether typing `made` gives the cell Excel has, `'` before text.
fn same(made: &str, excel: &str) -> bool {
    match excel.strip_prefix('\'') {
        Some(text) => made == text,
        None => match CellValue::parse_input(made) {
            Some(CellValue::Number(n)) => excel.parse() == Ok(n),
            _ => false,
        },
    }
}

/// The columns of a file: how many are filled as Excel fills them, how
/// many are left alone, and what is filled differently.
fn against(file: &str) -> (usize, Vec<String>, Vec<String>) {
    let mut most = (0, "");
    let (mut right, mut left, mut wrong) = (0, Vec::new(), Vec::new());
    for case in file.split("=== ").skip(1) {
        let mut lines = case.lines();
        let mut name = lines.next().unwrap();
        let refused = name.ends_with("\t!");
        name = name.trim_end_matches("\t!");
        let mut rows = Vec::new();
        let mut examples = Vec::new();
        let mut excel = Vec::new();
        for line in lines {
            let mut parts: Vec<&str> = line.split('\t').collect();
            excel.push(parts.pop().unwrap());
            let example = parts.pop().unwrap().trim();
            examples.push((!example.is_empty()).then(|| example.to_owned()));
            rows.push(cells(&parts));
        }
        let work = Work::new(PATIENCE);
        let made = fill(&rows, &examples, &work);
        most = most.max((PATIENCE - work.left.get(), name));
        let Some(made) = made else {
            if refused {
                right += 1;
            } else {
                left.push(name.to_owned());
            }
            continue;
        };
        let differs = made.iter().zip(&excel).find(|(made, excel)| {
            made.as_ref()
                .is_some_and(|made| refused || !same(made, excel))
        });
        match differs {
            None => right += 1,
            Some(_) if EXCEL_ODD.contains(&name) => {}
            Some((made, excel)) => {
                wrong.push(format!("{name}: {made:?}, Excel {excel}"));
            }
        }
    }
    // The hardest of these columns is far from being given up.
    assert!(most.0 < PATIENCE / 1_000, "{most:?}");
    (right, left, wrong)
}

#[test]
fn columns_are_filled_as_excel_fills_them() {
    let (right, left, wrong) = against(include_str!("excel.txt"));
    assert!(
        wrong.is_empty(),
        "{right} right, left {left:#?}, wrong {wrong:#?}"
    );
    assert!(right >= 290, "{right} right, left {left:#?}");
}

#[test]
fn nothing_is_filled_without_an_example_or_a_cell_to_fill() {
    let rows = [cells(&["Ada Lovelace"]), cells(&["Grace Hopper"])];
    let given = |texts: [&str; 2]| texts.map(|t| (!t.is_empty()).then(|| t.to_owned()));
    assert_eq!(flash_fill(&rows, &given(["", ""])), None);
    assert_eq!(flash_fill(&rows, &given(["Ada", "Grace"])), None);
    assert_eq!(flash_fill(&[], &[]), None);
    let made = flash_fill(&rows, &given(["", "Hopper"])).unwrap();
    assert_eq!(made, [Some("Lovelace".to_owned()), None]);
}

#[test]
fn a_long_column_of_long_cells_takes_no_time_to_speak_of() {
    let rows: Vec<Vec<String>> = (0..20_000)
        .map(|i| {
            cells(&[&format!(
                "{i}, a word and a word; {}",
                "and more of it ".repeat(12)
            )])
        })
        .collect();
    let mut examples = vec![None; rows.len()];
    examples[0] = Some(format!("{} - and more", rows[0][0]));
    let start = std::time::Instant::now();
    flash_fill(&rows, &examples);
    assert!(start.elapsed().as_secs() < 120, "{:?}", start.elapsed());
}
