use super::*;
use crate::Color;

/// Excel's results, by `tools/oracle/windows/toolpak.ps1`.
const CASES: &str = include_str!("toolpak-cases.txt");

/// The cases whose results differ from Excel's on purpose, and why. What
/// zcel gives for them has tests of its own below, or is an error Excel
/// words otherwise.
const DIFFERENT: &[(&str, &str)] = &[
    (
        "descr label and nothing",
        "Excel does nothing and does not say so",
    ),
    ("regression blank", "Excel does nothing and does not say so"),
    ("fourier blank", "Excel does nothing and does not say so"),
    ("sampling blank", "Excel does nothing and does not say so"),
    ("histogram blanks", "Excel counts wrongly past a blank bin"),
    (
        "histogram blank bin",
        "Excel counts wrongly past a blank bin",
    ),
    (
        "regression simple",
        "the macro without a level leaves its bounds out",
    ),
    (
        "regression exact",
        "Excel shows the rounding of a perfect fit",
    ),
    (
        "regression two points",
        "Excel's bounds of the constant are #VALUE!",
    ),
    (
        "regression two variables three observations",
        "as for two points",
    ),
    ("regression rows", "Excel takes each cell for a variable"),
    (
        "regression three variables two observations",
        "Excel fits the unfittable",
    ),
    (
        "regression constant variable",
        "Excel's errors are not of its fit",
    ),
    (
        "f one",
        "Excel gives 0 and #NULL! for a variance of one value",
    ),
    ("moving average rows", "Excel's errors read the wrong cells"),
    ("smoothing rows", "Excel's errors read the wrong cells"),
    (
        "moving average interval one of five",
        "Excel says it does not fit",
    ),
    ("moving average five of five", "Excel says it does not fit"),
    (
        "anova replication",
        "Excel rules the total by the samples' number",
    ),
    (
        "anova replication one sample",
        "Excel rules the total by the samples' number",
    ),
    ("random seed nought", "without a seed no two runs are alike"),
    (
        "rv anova without nearly additive",
        "Excel's error is its rounding, below nought",
    ),
    (
        "rv z negative difference",
        "Excel writes nothing; what it said was not seen",
    ),
];

/// The cases Excel works out less closely than the others, and how close
/// it comes: its tail of the normal curve is what 1 leaves, and the tool's
/// inverse of the curve stops short.
const LOOSE: &[(&str, f64)] = &[
    ("z", 1e-10),
    ("rv z alpha high", 1e-3),
    ("random normal", 1e-3),
    ("random normal negative", 1e-3),
    ("random normal many", 1e-3),
];

struct Case {
    name: &'static str,
    /// The lines before `run`: sheets, cells and formats.
    setup: Vec<&'static str>,
    run: Vec<&'static str>,
    results: Vec<&'static str>,
}

fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for line in CASES.lines() {
        if let Some(name) = line.strip_prefix("case ") {
            cases.push(Case {
                name,
                setup: Vec::new(),
                run: Vec::new(),
                results: Vec::new(),
            });
            continue;
        }
        let case = cases.last_mut().unwrap();
        if let Some(run) = line.strip_prefix("run ") {
            case.run = run.split(' ').collect();
        } else if case.run.is_empty() {
            case.setup.push(line);
        } else {
            case.results.push(line);
        }
    }
    cases
}

fn at(text: &str) -> CellRef {
    text.parse().unwrap()
}

fn range(text: &str) -> CellRange {
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    CellRange::new(at(from), at(to))
}

fn each(range: CellRange) -> impl Iterator<Item = CellRef> {
    (range.start.row..=range.end.row).flat_map(move |row| {
        (range.start.col..=range.end.col).map(move |col| CellRef::new(row, col))
    })
}

/// What `paint` gives cells beside a number format, but for the border.
fn painted() -> StylePatch {
    StylePatch {
        bold: Some(true),
        fill: Some(Some(Color::rgb(0xFFFF00))),
        ..StylePatch::default()
    }
}

fn book_of(case: &Case) -> Book {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for line in &case.setup {
        if let Some(format) = line.strip_prefix("format ") {
            let (cells, code) = format.split_once(' ').unwrap();
            book.set_format(sheet, range(cells), NumberFormat::new(code));
        }
        if let Some(cells) = line.strip_prefix("paint ") {
            book.set_format(sheet, range(cells), NumberFormat::new("0.00"));
            book.set_style(sheet, range(cells), painted());
        }
        if let Some(cell) = line.strip_prefix("set ") {
            let (cell, input) = cell.split_once('\t').unwrap();
            book.apply(&[(sheet, at(cell), input.to_owned())]);
        }
    }
    book
}

/// The arguments of a case's macro.
struct Args<'a> {
    sheet: SheetId,
    args: &'a [&'static str],
}

impl Args<'_> {
    fn input(&self, i: usize) -> Input {
        Input {
            sheet: self.sheet,
            range: range(self.args[i]),
        }
    }

    fn by(&self, i: usize) -> GroupedBy {
        match self.args[i] {
            "\"R\"" => GroupedBy::Rows,
            _ => GroupedBy::Columns,
        }
    }

    fn on(&self, i: usize) -> bool {
        self.args.get(i) == Some(&"TRUE")
    }

    fn maybe(&self, i: usize) -> Option<f64> {
        self.args[i].parse().ok()
    }

    fn number(&self, i: usize) -> f64 {
        self.maybe(i).unwrap_or(f64::NAN)
    }

    fn samples(&self) -> Samples {
        Samples {
            first: self.input(0),
            second: self.input(1),
            labels: self.on(3),
            alpha: self.number(4),
        }
    }

    fn t(&self, kind: TTest) -> (Tool, usize) {
        let tool = Tool::TTest {
            kind,
            samples: self.samples(),
            difference: self.number(5),
        };
        (tool, 2)
    }
}

/// What a case asks, and which of its arguments says where to write.
fn asked(case: &Case, sheet: SheetId) -> (Tool, usize) {
    let a = Args {
        sheet,
        args: &case.run[1..],
    };
    match case.run[0] {
        "Descr" => (
            Tool::Describe(Describe {
                input: a.input(0),
                by: a.by(2),
                labels: a.on(3),
                summary: a.on(4),
                largest: a.maybe(5),
                smallest: a.maybe(6),
                confidence: a.maybe(7),
            }),
            1,
        ),
        "Histogram" => (
            Tool::Histogram(Histogram {
                input: a.input(0),
                bins: (a.args[2] != "-").then(|| a.input(2)),
                pareto: a.on(3),
                cumulative: a.on(4),
                chart: a.on(5),
                labels: a.on(6),
            }),
            1,
        ),
        "Regress" => (
            Tool::Regression(Regression {
                y: a.input(0),
                x: a.input(1),
                zero_constant: a.on(2),
                labels: a.on(3),
                confidence: a.maybe(4).unwrap_or(95.),
                residuals: a.on(6),
                standardized: a.on(7),
                residual_plots: a.on(8),
                line_plots: a.on(9),
                probability_plot: a.on(11),
            }),
            5,
        ),
        "Mcorrel" => (
            Tool::Correlation {
                input: a.input(0),
                by: a.by(2),
                labels: a.on(3),
            },
            1,
        ),
        "Mcovar" => (
            Tool::Covariance {
                input: a.input(0),
                by: a.by(2),
                labels: a.on(3),
            },
            1,
        ),
        "Pttestm" => a.t(TTest::Paired),
        "Ttestm" => a.t(TTest::EqualVariances),
        "Pttestv" => a.t(TTest::UnequalVariances),
        "Ztestm" => (
            Tool::ZTest {
                samples: a.samples(),
                difference: a.number(5),
                variances: (a.number(6), a.number(7)),
            },
            2,
        ),
        "Ftestv" => (Tool::FTest(a.samples()), 2),
        "Anova1" => (
            Tool::AnovaSingle {
                input: a.input(0),
                by: a.by(2),
                labels: a.on(3),
                alpha: a.number(4),
            },
            1,
        ),
        "Anova2" => (
            Tool::AnovaReplicated {
                input: a.input(0),
                rows_per_sample: a.number(2) as u32,
                alpha: a.number(3),
            },
            1,
        ),
        "Anova3" => (
            Tool::AnovaPlain {
                input: a.input(0),
                labels: a.on(2),
                alpha: a.number(3),
            },
            1,
        ),
        "Moveavg" => (
            Tool::MovingAverage {
                input: a.input(0),
                interval: a.maybe(2).unwrap_or(3.),
                errors: a.on(3),
                chart: a.on(4),
                labels: a.on(5),
            },
            1,
        ),
        "Expon" => (
            Tool::Smoothing {
                input: a.input(0),
                damping: a.maybe(2).unwrap_or(0.3),
                errors: a.on(3),
                chart: a.on(4),
                labels: a.on(5),
            },
            1,
        ),
        "RankPerc" => (
            Tool::Rank {
                input: a.input(0),
                by: a.by(2),
                labels: a.on(3),
            },
            1,
        ),
        "Sample" => (
            Tool::Sampling {
                input: a.input(0),
                labels: a.on(4),
                method: match a.args[2] {
                    "\"P\"" => SamplingMethod::Periodic {
                        period: a.number(3),
                    },
                    _ => SamplingMethod::Random {
                        count: a.number(3),
                        seed: 1,
                    },
                },
            },
            1,
        ),
        "Fourier" => (
            Tool::Fourier {
                input: a.input(0),
                inverse: a.on(2),
                labels: a.on(3),
            },
            1,
        ),
        "Random" => {
            let place = range(a.args[0]);
            let size = |i: usize, given: u32| a.maybe(i).map_or(given, |n| n as u32);
            let kind = match a.args[3] {
                "1" => Distribution::Uniform {
                    from: a.number(5),
                    to: a.number(6),
                },
                "2" => Distribution::Normal {
                    mean: a.number(5),
                    deviation: a.number(6),
                },
                "3" => Distribution::Bernoulli { p: a.number(5) },
                "4" => Distribution::Binomial {
                    p: a.number(5),
                    trials: a.number(6),
                },
                "5" => Distribution::Poisson {
                    lambda: a.number(5),
                },
                "6" => Distribution::Patterned {
                    from: a.number(5),
                    to: a.number(6),
                    step: a.number(7),
                    each: a.number(8) as u32,
                    sequence: a.number(9) as u32,
                },
                _ => Distribution::Discrete { input: a.input(5) },
            };
            let tool = Tool::Random(Random {
                variables: size(1, place.cols()),
                count: size(2, place.rows()),
                kind,
                seed: a.maybe(4),
                chance: 1,
            });
            (tool, 0)
        }
        other => panic!("{other}"),
    }
}

/// What a case's tool gives here.
fn ran(case: &Case) -> Result<Report, ToolError> {
    let book = book_of(case);
    let (tool, out) = asked(case, book.first_sheet());
    let out = case.run[1 + out];
    let named = case.results.iter().find_map(|line| {
        let (name, _) = line.strip_prefix("sheet ")?.split_once(" at ")?;
        Some(name)
    });
    let cell = out.rsplit('!').next().unwrap();
    let place = match cell.starts_with(['"', '-']) {
        true => CellRef::new(0, 0),
        false => range(cell).start,
    };
    tool.run(&book, Place::Sheet(named.unwrap_or("Sheet1"), place))
}

/// The report's sheet as the script writes it, its values and formulas by
/// cell.
fn written(case: &Case, report: &Report) -> Vec<(CellRef, String)> {
    // The formulas are worked out over the case's own cells, on a sheet
    // of their own where the case has one.
    let mut book = book_of(case);
    let mut sheet = book.first_sheet();
    if case.results.iter().any(|line| line.starts_with("sheet ")) {
        sheet = book.add_sheet(None, None).unwrap();
    }
    let mut out: Vec<(CellRef, String)> = Vec::new();
    for (at, what) in &report.cells {
        if let Written::Formula(formula) = what {
            book.apply(&[(sheet, *at, formula.clone())]);
        }
        if let Written::Error(e) = what {
            book.apply(&[(sheet, *at, e.to_string())]);
        }
    }
    let value = |at: CellRef| match book.get(sheet, at) {
        Some(CellValue::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
        None => String::new(),
    };
    for (at, what) in &report.cells {
        let text = match what {
            Written::Text(text) => format!("\"{text}\""),
            Written::Number(n) => n.to_string(),
            Written::Error(e) => e.to_string(),
            Written::Formula(formula) => format!("{formula}\t{}", value(*at)),
        };
        out.push((*at, text));
    }
    out.sort_by_key(|(at, _)| (at.row, at.col));
    out
}

/// The looks of the report's cells as the script writes them.
fn looks(report: &Report) -> std::collections::BTreeMap<CellRef, String> {
    let mut styles = std::collections::BTreeMap::new();
    for (range, patch) in &report.looks {
        for row in range.start.row..=range.end.row {
            for col in range.start.col..=range.end.col {
                let style: &mut StylePatch = styles.entry(CellRef::new(row, col)).or_default();
                *style = std::mem::take(style).changed_by(patch);
            }
        }
    }
    for range in &report.percents {
        styles.entry(range.start).or_default();
    }
    for (at, _) in &report.formats {
        styles.entry(*at).or_default();
    }
    styles
        .into_iter()
        .map(|(at, patch)| {
            let mut words = Vec::new();
            if report.percents.contains(&CellRange::single(at)) {
                words.push("format=Percent".to_owned());
            }
            if let Some((_, format)) = report.formats.iter().find(|(cell, _)| *cell == at) {
                // The names the script reads for these two.
                words.push(match format.code() {
                    "0.00" => "format=Fixed".to_owned(),
                    "0.00E+00" => "format=Scientific".to_owned(),
                    code => format!("format={code}"),
                });
            }
            if patch.italic == Some(true) {
                words.push("italic".into());
            }
            match patch.h_align {
                Some(HAlign::Center) => words.push("align=Center".into()),
                Some(HAlign::CenterAcross) => words.push("align=CenterAcrossSelection".into()),
                Some(HAlign::Right) => words.push("align=Right".into()),
                _ => {}
            }
            for (edge, line) in [("top", patch.top), ("bottom", patch.bottom)] {
                if let Some(Some(line)) = line {
                    let weight = match line.style {
                        BorderStyle::Medium => 2,
                        _ => 1,
                    };
                    words.push(format!("{edge}=Continuous/{weight}"));
                }
            }
            (at, words.join(" "))
        })
        .collect()
}

/// A chart as the script writes it, but for its measures.
fn drawn(placed: &PlacedChart) -> Vec<String> {
    let text = |source: &Option<Source>| source.as_ref().map_or(String::new(), |s| s.input());
    let chart = &placed.chart;
    let kind = |plot: &Plot| match plot.kind {
        crate::chart::PlotKind::Bar { .. } => 51,
        crate::chart::PlotKind::Line { .. } => 65,
        _ => -4169,
    };
    let whole = match &chart.plots[..] {
        [one] => kind(one),
        _ => -4111,
    };
    // Its top is a hair above the row it is put on.
    let corner = CellRef::new(placed.at.row - 1, placed.at.col);
    let legend = if chart.legend.is_some() { "-4152" } else { "" };
    let mut out = vec![
        format!("chart type={whole} at={corner} legend={legend}"),
        format!("  title {}", text(&chart.title)),
        format!("  axis 1/1 grid=False {}", text(&chart.category_axis.title)),
        format!("  axis 2/1 grid=False {}", text(&chart.value_axis.title)),
    ];
    if chart.plots.len() > 1 {
        out.push("  axis 2/2 grid=False ".to_owned());
    }
    for plot in &chart.plots {
        for series in &plot.series {
            let formula = |s: &Option<Source>| {
                s.as_ref()
                    .and_then(|s| s.formula.clone())
                    .unwrap_or_default()
            };
            let name = match text(&series.name) {
                name if name.is_empty() => name,
                name => format!("\"{name}\""),
            };
            out.push(format!(
                "  series type={} group={} =SERIES({name},{},{},{})",
                kind(plot),
                1 + u8::from(plot.secondary),
                formula(&series.categories),
                formula(&series.values),
                series.index + 1,
            ));
        }
    }
    out
}

/// The charts of a case as `drawn` gives ours.
fn charts(case: &Case) -> Vec<String> {
    let mut out = Vec::new();
    for line in &case.results {
        let words: Vec<&str> = line.split(' ').collect();
        if line.starts_with("chart ") {
            out.push(format!("chart {} {} {}", words[1], words[2], words[7]));
        } else if line.starts_with("  series ") {
            let formula = &line[line.find("=SERIES").unwrap()..];
            out.push(format!(
                "  {} {} {} {formula}",
                words[2], words[3], words[4]
            ));
        } else if line.starts_with("  title ") || line.starts_with("  axis ") {
            out.push((*line).to_owned());
        }
    }
    out
}

fn close(a: f64, b: f64, within: f64) -> bool {
    a == b || (a - b).abs() <= within * a.abs().max(b.abs())
}

/// The parts of a complex number in quotes.
fn complex(text: &str) -> Option<[f64; 2]> {
    let text = text.strip_prefix('"')?.strip_suffix('"')?;
    let part = |name: &str| stat(name, &[Given::Text(text)]).ok();
    Some([part("IMREAL")?, part("IMAGINARY")?])
}

/// Whether two cells say the same, numbers but for their last digits.
fn same(ours: &str, excel: &str, within: f64) -> bool {
    if ours == excel {
        return true;
    }
    match (ours.rsplit_once('\t'), excel.rsplit_once('\t')) {
        (Some((f, v)), Some((g, w))) => f == g && same(v, w, within),
        (None, None) => match (ours.parse::<f64>(), excel.parse::<f64>()) {
            (Ok(a), Ok(b)) => close(a, b, within),
            // A transform's last digits are its rounding; how its numbers
            // are written is not.
            _ => complex(ours).zip(complex(excel)).is_some_and(|(a, b)| {
                // Which parts have an exponent, and the unit.
                let shape = |text: &str| {
                    let exponents = text.matches("E-0").count() + text.matches("E+0").count();
                    (
                        exponents,
                        text.matches('E').count(),
                        text.chars().nth_back(1),
                    )
                };
                let near = |a: f64, b: f64| (a - b).abs() <= 1e-12 * 50. || close(a, b, 1e-12);
                shape(ours) == shape(excel) && near(a[0], b[0]) && near(a[1], b[1])
            }),
        },
        _ => false,
    }
}

/// How a case's results here differ from Excel's.
fn differences(case: &Case) -> Vec<String> {
    let said = case.results.iter().find_map(|line| {
        let line = line.strip_prefix("! ")?;
        // The question before data is lost is the dialog's to ask.
        line.strip_suffix(" [OK]")
    });
    let report = match ran(case) {
        Ok(report) => report,
        Err(e) => {
            let book = book_of(case);
            let ours = format!("{} - {e}", asked(case, book.first_sheet()).0.name());
            return match said == Some(&ours) {
                true => Vec::new(),
                false => vec![format!("refused: {ours}, for {said:?}")],
            };
        }
    };
    if let Some(said) = said {
        return vec![format!("not refused: {said}")];
    }
    let mut out = Vec::new();
    let within = (LOOSE.iter().find(|(name, _)| *name == case.name)).map_or(1e-12, |l| l.1);
    let ours = written(case, &report);
    let excel: Vec<(CellRef, &str)> = (case.results.iter())
        .filter_map(|line| line.strip_prefix("= ")?.split_once('\t'))
        .filter(|(_, text)| !text.is_empty())
        .map(|(cell, text)| (at(cell), text))
        .collect();
    for (at, text) in &excel {
        match ours.iter().find(|(ours, _)| ours == at) {
            Some((_, ours)) if same(ours, text, within) => {}
            Some((_, ours)) => out.push(format!("{at}: {ours} for {text}")),
            None => out.push(format!("{at}: nothing for {text}")),
        }
    }
    for (at, text) in &ours {
        if !excel.iter().any(|(excel, _)| excel == at) {
            out.push(format!("{at}: {text} for nothing"));
        }
        if !report.block.contains(*at) {
            out.push(format!("{at} is outside {:?}", report.block));
        }
    }
    let ours = looks(&report);
    let theirs: std::collections::BTreeMap<CellRef, &str> = (case.results.iter())
        .filter_map(|line| line.strip_prefix("~ ")?.split_once(' '))
        .map(|(cell, look)| (at(cell), look))
        // The cells painted beforehand, which have a test of their own.
        .filter(|(_, look)| !look.contains("fill="))
        // What the input's own cells look like, and the number formats some
        // tools copy from there to a result.
        .filter(|(cell, look)| {
            let format = look.starts_with("format=") && !look.contains(' ');
            let kept = matches!(
                *look,
                "format=Fixed" | "format=Short Date" | "format=Scientific"
            );
            !(format && !report.block.contains(*cell) || kept && !ours.contains_key(cell))
        })
        .collect();
    for (at, look) in &theirs {
        if ours.get(at).map(String::as_str) != Some(look) {
            out.push(format!("{at} looks {:?} for {look}", ours.get(at)));
        }
    }
    for (at, look) in &ours {
        if !theirs.contains_key(at) {
            out.push(format!("{at} looks {look} for nothing"));
        }
    }
    // zcel quotes a sheet named like a column, `'Fit'`, as Excel does in a
    // cell and not in a chart.
    let ours: Vec<String> = (report.charts.iter().flat_map(drawn))
        .map(|line| line.replace('\'', ""))
        .collect();
    let theirs = charts(case);
    if ours != theirs {
        out.push(format!("charts {ours:#?} for {theirs:#?}"));
    }
    out
}

/// Every case Excel was given has the same cells, looks and charts here,
/// or the same message, but for those known to differ.
#[test]
fn tools_write_what_excels_write() {
    let mut wrong = String::new();
    for case in cases() {
        let known = DIFFERENT.iter().any(|(name, _)| *name == case.name);
        let found = differences(&case);
        if known && found.is_empty() {
            wrong += &format!("{}: no longer differs\n", case.name);
        }
        if !known && !found.is_empty() {
            let shown: Vec<&String> = found.iter().take(6).collect();
            wrong += &format!("{} ({}): {shown:#?}\n", case.name, found.len());
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// The report of the case called `name`.
fn report(name: &str) -> Result<Report, ToolError> {
    ran(cases().iter().find(|case| case.name == name).unwrap())
}

/// What a report puts in a cell.
fn cell(report: &Report, cell: &str) -> Option<Written> {
    let at = at(cell);
    let found = report.cells.iter().find(|(place, _)| *place == at);
    found.map(|(_, what)| what.clone())
}

fn number(report: &Report, name: &str) -> f64 {
    match cell(report, name) {
        Some(Written::Number(n)) => n,
        other => panic!("{name}: {other:?}"),
    }
}

/// Where Excel does nothing without a word, zcel says why it cannot run.
#[test]
fn a_tool_that_cannot_run_says_so() {
    for (name, why) in [
        (
            "descr label and nothing",
            "Input range must contain at least one data point.",
        ),
        ("regression blank", NOT_NUMBERS),
        ("sampling blank", "Input range cannot contain blank cells."),
        (
            "regression three variables two observations",
            "The number of rows and columns in X range cannot be the same.",
        ),
    ] {
        assert_eq!(report(name), refuse(why), "{name}");
    }
    assert!(report("fourier blank").is_err());
}

/// A blank cell among the bins is no bin: the others count as they would
/// without it.
#[test]
fn a_blank_bin_is_left_out() {
    let report = report("histogram blank bin").unwrap();
    let counts: Vec<f64> = ["E2", "E3", "E4"].map(|c| number(&report, c)).to_vec();
    assert_eq!(counts, [2., 1., 1.]);
    assert_eq!(number(&report, "D3"), 4.);
    assert_eq!(number(&report, "F4"), 1.);
}

/// Variables in rows are fitted as they are in columns.
#[test]
fn regression_takes_rows_as_it_takes_columns() {
    let across = report("regression rows").unwrap();
    // The five observations of that case: y in the row under x.
    assert_eq!(number(&across, "B12"), 5.);
    assert_eq!(number(&across, "B16"), 1.);
    assert_eq!(number(&across, "B17"), 3.);
}

/// A variable that never changes says nothing the constant does not: the
/// fit and its errors are those without it.
#[test]
fn regression_leaves_out_a_constant_variable() {
    let report = report("regression constant variable").unwrap();
    assert_eq!(number(&report, "G18"), 0.);
    let residuals: f64 = (26..=31)
        .map(|row| number(&report, &format!("H{row}")).powi(2))
        .sum();
    assert!(close(number(&report, "H13"), residuals, 1e-12));
    assert_eq!(number(&report, "G13"), 4.);
}

/// A variance of one value is no number, and nor is what is worked out
/// from it.
#[test]
fn an_f_test_of_one_value_has_no_ratio() {
    let report = report("f one").unwrap();
    for name in ["E8", "E9", "E10"] {
        let error = Some(Written::Error(CellError::Div0));
        assert_eq!(cell(&report, name), error, "{name}");
    }
}

/// The standard errors of a row read the row's own values and forecasts.
#[test]
fn errors_across_read_across() {
    let average = report("moving average rows").unwrap();
    let formula = |text: &str| Some(Written::Formula(text.to_owned()));
    assert_eq!(
        cell(&average, "C5"),
        formula("=SQRT(SUMXMY2(B1:C1,B4:C4)/2)")
    );
    let smoothed = report("smoothing rows").unwrap();
    assert_eq!(
        cell(&smoothed, "E5"),
        formula("=SQRT(SUMXMY2(B1:D1,B4:D4)/3)")
    );
}

/// An interval of one or of the whole range has forecasts to write, and
/// errors where there are enough of them.
#[test]
fn any_interval_that_fits_the_input_runs() {
    let one = report("moving average interval one of five").unwrap();
    assert_eq!(
        cell(&one, "E1"),
        Some(Written::Formula("=SQRT(SUMXMY2(A1,D1)/1)".to_owned()))
    );
    let all = report("moving average five of five").unwrap();
    assert_eq!(cell(&all, "E5"), Some(Written::Error(CellError::NA)));
}

/// Without a seed the numbers follow what the caller gives for chance.
#[test]
fn random_numbers_without_a_seed_differ_from_run_to_run() {
    let book = Book::new();
    let ask = |seed, chance| {
        Tool::Random(Random {
            variables: 1,
            count: 5,
            kind: Distribution::Uniform { from: 0., to: 1. },
            seed,
            chance,
        })
        .run(&book, Place::Sheet("Sheet1", CellRef::new(0, 0)))
        .unwrap()
        .cells
    };
    assert_ne!(ask(None, 1), ask(None, 2));
    assert_ne!(ask(Some(0.), 1), ask(Some(0.), 2));
    assert_eq!(ask(Some(7.), 1), ask(Some(7.), 2));
}

/// Whole columns are read as far as they are filled, and results that
/// would run off the sheet are refused.
#[test]
fn whole_columns_and_the_sheets_edge() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, value) in ["3", "5", "8", "2"].into_iter().enumerate() {
        book.apply(&[(sheet, CellRef::new(row as u32, 0), value.to_owned())]);
    }
    let tool = Tool::Rank {
        input: Input {
            sheet,
            range: CellRange::columns(0, 0),
        },
        by: GroupedBy::Columns,
        labels: false,
    };
    let report = tool
        .run(&book, Place::Sheet("Sheet1", CellRef::new(0, 3)))
        .unwrap();
    assert_eq!(report.block, range("D1:G5"));
    let edge = CellRef::new(crate::MAX_ROWS - 2, 3);
    assert_eq!(
        tool.run(&book, Place::Sheet("Sheet1", edge)),
        refuse(OFF_THE_SHEET)
    );
}

/// The transform of a transform, turned back, is what went in.
#[test]
fn fourier_undoes_itself() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let values = ["1", "2.5", "-3+4i", "0", "i", "7", "-2j", "9"];
    for (row, value) in values.into_iter().enumerate() {
        book.apply(&[(sheet, CellRef::new(row as u32, 0), value.to_owned())]);
    }
    let mut run = |from: &str, to: &str, inverse| {
        let tool = Tool::Fourier {
            input: Input {
                sheet,
                range: range(from),
            },
            labels: false,
            inverse,
        };
        let report = tool.run(&book, Place::Sheet("Sheet1", at(to))).unwrap();
        for (at, what) in &report.cells {
            let Written::Text(text) = what else {
                panic!("{what:?}")
            };
            book.apply(&[(sheet, *at, format!("'{text}"))]);
        }
        report
    };
    run("A1:A8", "B1", false);
    let back = run("B1:B8", "C1", true);
    for (i, value) in values.into_iter().enumerate() {
        let Some(Written::Text(text)) = cell(&back, &format!("C{}", i + 1)) else {
            panic!("C{}", i + 1)
        };
        let quoted = |text: &str| complex(&format!("\"{text}\"")).unwrap();
        let (a, b) = (quoted(&text), quoted(value));
        assert!(
            (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12,
            "{text} for {value}"
        );
    }
}

/// What Excel left in the block of a report goes, looks and all, and what
/// is written comes out as it was given.
#[test]
fn a_report_takes_the_place_of_what_was_there() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let input = |cell: &str, text: &str| (sheet, at(cell), text.to_owned());
    book.apply(&[
        input("A1", "'007"),
        input("A2", "3"),
        input("A3", "5"),
        input("E2", "old"),
        input("G1", "beside"),
    ]);
    let format = |code: &str| NumberFormat::new(code);
    book.apply_batch(
        sheet,
        vec![SheetEdit::Format(range("D1:E9"), format("0.000"))],
    )
    .unwrap();
    let tool = Tool::Describe(Describe {
        input: Input {
            sheet,
            range: range("A1:A3"),
        },
        by: GroupedBy::Columns,
        labels: true,
        summary: false,
        largest: Some(1.),
        smallest: None,
        confidence: None,
    });
    let report = tool.run(&book, Place::Sheet("Sheet1", at("D1"))).unwrap();
    assert!(report.overwrites(&book, sheet));
    let undo = book.apply_batch(sheet, report.edits(&book, sheet)).unwrap();
    // A label that reads as a number stays text.
    assert_eq!(
        book.get(sheet, at("D1")),
        Some(&CellValue::Text("007".into()))
    );
    assert_eq!(book.get(sheet, at("E2")), None);
    assert_eq!(book.get(sheet, at("E3")), Some(&CellValue::Number(5.)));
    let code =
        |book: &Book, cell: &str| book.format_at(sheet, at(cell)).map(|f| f.code().to_owned());
    assert!(code(&book, "E3").is_none_or(|c| c == "General"));
    assert_eq!(code(&book, "E4").as_deref(), Some("0.000"));
    book.undo_batch(undo);
    assert_eq!(
        book.get(sheet, at("E2")),
        Some(&CellValue::Text("old".into()))
    );
    assert_eq!(code(&book, "E3").as_deref(), Some("0.000"));
    let beside = tool.run(&book, Place::Sheet("Sheet1", at("D5"))).unwrap();
    assert!(!beside.overwrites(&book, sheet));
}

/// Results for another workbook refer to nothing in this one.
#[test]
fn results_for_a_new_workbook_stand_alone() {
    for name in ["covariance", "regression everything"] {
        let cases = cases();
        let case = cases.iter().find(|case| case.name == name).unwrap();
        let book = book_of(case);
        let tool = asked(case, book.first_sheet()).0;
        let report = tool.run(&book, Place::Book("Results")).unwrap();
        let formula = |what: &Written| matches!(what, Written::Formula(_));
        assert!(
            !report.cells.iter().any(|(_, what)| formula(what)),
            "{name}"
        );
        for series in report.charts.iter().flat_map(|c| &c.chart.plots[0].series) {
            for source in [&series.categories, &series.values].into_iter().flatten() {
                match &source.formula {
                    Some(formula) => assert!(formula.starts_with("Results!"), "{formula}"),
                    None => assert_eq!(source.cached.len(), 8),
                }
            }
        }
    }
}

/// A long column is ranked, and counted into as many bins, in the time it
/// takes to sort it: the window waits for a tool.
#[test]
fn a_long_column_does_not_take_the_square_of_its_length() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let n = 30_000u32;
    let cells: Vec<_> = (0..n)
        .map(|row| {
            let value = (row * 7919) % 10_007;
            (sheet, CellRef::new(row, 0), value.to_string())
        })
        .collect();
    book.apply(&cells);
    let input = Input {
        sheet,
        range: CellRange::new(CellRef::new(0, 0), CellRef::new(n - 1, 0)),
    };
    let place = Place::Sheet("Sheet1", CellRef::new(0, 3));
    let started = std::time::Instant::now();
    let rank = Tool::Rank {
        input,
        by: GroupedBy::Columns,
        labels: false,
    };
    let report = rank.run(&book, place).unwrap();
    // The greatest value there is, 10006, is there twice among 30000.
    assert_eq!(cell(&report, "E2"), Some(Written::Number(10_006.)));
    assert_eq!(cell(&report, "F3"), Some(Written::Number(1.)));
    assert_eq!(cell(&report, "G3"), Some(Written::Number(0.999)));
    let histogram = Tool::Histogram(Histogram {
        input,
        bins: Some(input),
        labels: false,
        pareto: true,
        cumulative: true,
        chart: false,
    });
    histogram.run(&book, place).unwrap();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
}

/// The cells results are written over lose the formats they had, all of
/// the block and no cell beside it, as in Excel.
#[test]
fn a_report_clears_the_formats_under_it_as_excels_does() {
    let mut tried = 0;
    for case in cases() {
        let Some(cells) = case.setup.iter().find_map(|l| l.strip_prefix("paint ")) else {
            continue;
        };
        let mut book = book_of(&case);
        let sheet = book.first_sheet();
        let report = ran(&case).unwrap();
        book.apply_batch(sheet, report.edits(&book, sheet)).unwrap();
        for cell in each(range(cells)) {
            let kept = format!("~ {cell} format=Fixed fill=");
            let excel = case.results.iter().any(|line| line.starts_with(&kept));
            let fixed = (book.format_at(sheet, cell)).is_some_and(|f| f.code() == "0.00");
            let style = book.style_at(sheet, cell);
            assert_eq!(fixed, excel, "{}: {cell}", case.name);
            assert_eq!(style.fill.is_some(), excel, "{}: {cell}", case.name);
            assert_eq!(style.bold, excel, "{}: {cell}", case.name);
        }
        tried += 1;
    }
    assert_eq!(tried, 7);
}

fn random(variables: u32, count: u32, kind: Distribution) -> Tool {
    Tool::Random(Random {
        variables,
        count,
        kind,
        seed: Some(1.),
        chance: 1,
    })
}

/// Results that have no room on the sheet, or are more than a tool writes,
/// are refused before a number is made.
#[test]
fn more_than_can_be_written_is_refused_at_once() {
    let book = Book::new();
    let all = random(
        crate::MAX_COLS,
        crate::MAX_ROWS,
        Distribution::Uniform { from: 0., to: 1. },
    );
    let mut looked = 0;
    let mut watch = |_: f64| {
        looked += 1;
        true
    };
    for (cell, why) in [
        ("A1", TOO_LARGE),
        ("B1", OFF_THE_SHEET),
        ("A2", OFF_THE_SHEET),
    ] {
        let place = Place::Sheet("Sheet1", at(cell));
        let refused = all.run_watched(&book, place, &mut watch);
        assert_eq!(refused, Err(ToolError(why.to_owned())), "{cell}");
    }
    assert!(looked < 10, "{looked}");
}

/// A run ends soon after it is told to, also in the middle of one draw,
/// and tells how far it is, never going back.
#[test]
fn a_tool_stops_when_told_to() {
    let book = Book::new();
    let place = Place::Sheet("Sheet1", CellRef::new(0, 0));
    for kind in [
        Distribution::Binomial {
            p: 0.5,
            trials: 1e6,
        },
        Distribution::Uniform { from: 0., to: 1. },
    ] {
        let mut looked = 0;
        let ran = random(10, 100_000, kind).run_watched(&book, place, &mut |_| {
            looked += 1;
            looked < 3
        });
        assert_eq!(ran, Ok(None));
        assert_eq!(looked, 3);
    }
    let mut shares = Vec::new();
    random(2, 20_000, Distribution::Uniform { from: 0., to: 1. })
        .run_watched(&book, place, &mut |share| {
            shares.push(share);
            true
        })
        .unwrap()
        .unwrap();
    assert!(shares.len() > 3);
    assert!(shares.is_sorted(), "{shares:?}");
    assert!(shares.iter().all(|s| (0. ..=1.).contains(s)));
}

/// An input that is most of the sheet is read by the cells filled in it.
#[test]
fn a_vast_input_is_read_by_what_is_in_it() {
    let mut book = Book::new();
    let sheet = book.first_sheet();
    for (row, value) in ["3", "5", "8", "2"].into_iter().enumerate() {
        book.apply(&[(sheet, CellRef::new(row as u32, 0), value.to_owned())]);
    }
    book.apply(&[(sheet, at("XFD1"), "4".to_owned())]);
    let counted = |cells: &str| {
        let histogram = Tool::Histogram(Histogram {
            input: Input {
                sheet,
                range: range(cells),
            },
            bins: Some(Input {
                sheet,
                range: range("XFD1"),
            }),
            labels: false,
            pareto: false,
            cumulative: false,
            chart: false,
        });
        histogram.run(&book, Place::Sheet("Sheet1", CellRef::new(0, 1)))
    };
    let vast = counted("A1:XFC1048575").unwrap();
    assert_eq!(number(&vast, "C2"), 2.);
    assert_eq!(vast, counted("A1:A4").unwrap());
}
