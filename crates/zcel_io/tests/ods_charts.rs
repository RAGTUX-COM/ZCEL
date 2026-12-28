//! Charts in OpenDocument spreadsheets: those of Excel's files saved as
//! .ods and read again, what is lost of them on the way and what of that
//! is said, and those that Excel and LibreOffice write.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::chart::Chart;
use zcel_core::chart::look::{Look, Paint};
use zcel_core::{Book, DrawingKind};
use zcel_io::Warning;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The charts of a book, sheet by sheet, by the names of their frames.
fn charts(book: &Book) -> Vec<(String, Arc<Chart>)> {
    let sheets = book.sheet_ids();
    let all = sheets.iter().flat_map(|s| book.drawings(*s));
    all.filter_map(|d| match &d.kind {
        DrawingKind::Chart(chart) => Some((d.name.clone(), chart.clone())),
        _ => None,
    })
    .collect()
}

/// `path` saved as `to`, and what the question before it says is left out.
fn saved(path: &Path, to: &Path) -> Vec<&'static str> {
    let book = zcel_io::load(path).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), to, Some(path), options).unwrap();
    let left_out = made.left_out().to_vec();
    made.write(to).unwrap();
    left_out
}

/// `path` saved as .ods, and what the question before it says is left out.
fn as_ods(path: &Path) -> (tempfile::TempDir, PathBuf, Vec<&'static str>) {
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("a.ods");
    let left_out = saved(path, &to);
    (dir, to, left_out)
}

/// All that is said of a chart, each thing by the way to it.
fn told(of: &impl std::fmt::Debug) -> BTreeMap<String, String> {
    let text = format!("{of:#?}");
    let mut out = BTreeMap::new();
    let mut path: Vec<(String, usize)> = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_end_matches(',');
        if matches!(line, "}" | "]" | ")" | "},") {
            path.pop();
            continue;
        }
        let (name, value) = match line.split_once(": ") {
            Some((name, value)) if !name.contains(['"', '(', ' ']) => (name.to_owned(), value),
            _ => {
                let at = path.last_mut().map_or(0, |(_, n)| {
                    *n += 1;
                    *n - 1
                });
                (at.to_string(), line)
            }
        };
        let whole: Vec<&str> = path.iter().map(|(n, _)| n.as_str()).collect();
        let whole = format!("{}.{name}", whole.join("."));
        if let Some(open) = value.strip_suffix(['{', '[', '(']) {
            if !open.trim().is_empty() {
                out.insert(whole, open.trim().to_owned());
            }
            path.push((name, 0));
        } else {
            out.insert(whole, value.to_owned());
        }
    }
    // A sheet's name is quoted wherever it might be a cell's or not.
    for (key, value) in &mut out {
        if key.ends_with("formula.0") {
            *value = value.replace('\'', "");
        }
    }
    // Not turned, whether it says so or not.
    let straight: Vec<String> = out
        .iter()
        .filter(|(key, value)| key.ends_with(".turn.0") && *value == "0.0")
        .map(|(key, _)| key.trim_end_matches(".0").to_owned())
        .collect();
    for key in straight {
        out.remove(&format!("{key}.0"));
        out.insert(key, "None".to_owned());
    }
    out
}

/// Whether two values are the same but for how exactly they are written:
/// numbers nearly so, and colours that are as many steps apart as working
/// them out in another order makes them.
fn near(key: &str, a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let colored = ["rgb", "color"].iter().any(|end| key.ends_with(end))
        || key.contains("fill")
        || key.contains("line");
    if colored && let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
        let apart = |s: u32| ((a >> s) & 255).abs_diff((b >> s) & 255);
        return [0, 8, 16].into_iter().all(|s| apart(s) <= 3);
    }
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(a), Ok(b)) => (a - b).abs() <= 0.02 * a.abs().max(1.),
        _ => false,
    }
}

/// What differs between two things as they are told. What of the first is
/// as `usual` says is left out, as is what `passed` names.
fn compared(
    a: &impl std::fmt::Debug,
    b: &impl std::fmt::Debug,
    usual: &BTreeMap<String, String>,
    passed: &[&str],
) -> Vec<String> {
    let (a, b) = (told(a), told(b));
    let mut out: Vec<String> = Vec::new();
    // The way to what is there on one side alone.
    let mut under: Option<String> = None;
    let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    for key in keys {
        let (x, y) = (a.get(key), b.get(key));
        let (x, y) = (x.map_or("-", |v| v), y.map_or("-", |v| v));
        if near(key, x, y)
            || passed.iter().any(|p| key.contains(p))
            || under.as_ref().is_some_and(|u| key.starts_with(u))
        {
            continue;
        }
        if x != y {
            under = Some(format!("{key}."));
        }
        // What a file says nothing of is worked out when it is drawn.
        let left_open = [
            ".fill",
            ".line",
            ".line_width",
            "ticks",
            "or_time",
            ".color",
            ".width",
            ".shadow",
            ".spec.1",
            ".up",
            ".down",
        ];
        if x == "None" && left_open.iter().any(|l| key.ends_with(l))
            || key.ends_with(".line_width") && y == "None"
            || usual.get(key).is_some_and(|u| u == x)
        {
            continue;
        }
        out.push(format!("{}: {x} -> {y}", key.trim_start_matches("0.")));
    }
    out
}

/// What a chart is no longer after it was saved and read again. What a
/// file says nothing of, and is as Excel has it, is written out, and of
/// cells only their addresses are.
fn differences(was: &Chart, is: &Chart) -> Vec<String> {
    let bare = |chart: &Chart| {
        let mut chart = chart.clone();
        chart.painted = Default::default();
        // Which error bars come first says nothing.
        for series in chart.plots.iter_mut().flat_map(|p| &mut p.series) {
            series.detail.error_bars.sort_by_key(|b| b.along_x);
        }
        chart
    };
    // Slices that differ in turn say their colours.
    let varied = was.plots.iter().any(|p| p.vary_colors);
    let mut passed = vec![
        ".cached",
        ".slot",
        ".accents",
        ".index",
        "0.grounds",
        "0.origin",
        "0.palette",
        "0.style",
        ".values.0.format",
        ".categories.0.format",
        ".name.0.format",
        ".sizes.0.format",
        "plus.0.format",
        "minus.0.format",
        "0.other_formulas",
        "0.formats",
        "title.0.format",
        "0.painted",
        // Each series says whether its points are marked.
        "kind.markers",
        "auto_title_deleted",
        // As one of them is said to be marked.
        "vary_colors",
    ];
    if varied {
        passed.push("point_fills");
    }
    let mut out = compared(&bare(was), &bare(is), &BTreeMap::new(), &passed);
    let usual = Chart::default();
    let usual = usual.painted.look();
    let (a, b) = (was.painted.look(), is.painted.look());
    // Legends and tables are not turned.
    let mut passed = vec!["0.series.", "0.parts.", "legend.turn", "table.0.turn"];
    if was.legend.is_none() {
        passed.push("0.legend");
    }
    if was.title.is_none() {
        passed.push("0.title");
    }
    out.extend(compared(a, b, &told(usual), &passed));
    for look in &a.parts {
        let other = b.parts.iter().find(|l| l.part == look.part);
        let lines = match other {
            Some(other) => compared(look, other, &BTreeMap::new(), &[]),
            None => vec!["gone".to_owned()],
        };
        let name = format!("{:?}", look.part);
        out.extend(lines.iter().map(|l| format!("{name} {l}")));
    }
    let find = |look: &Look, index: u32, point: Option<u32>| {
        let of = |point| {
            let mut all = look.series.iter();
            all.find(|l| l.index == index && l.point == point).cloned()
        };
        // What a point says nothing of is as its series has it.
        let (own, series) = (of(point), of(None));
        match (own, series) {
            (Some(mut own), Some(series)) => {
                if own.body.fill == Paint::None {
                    own.body.fill = series.body.fill;
                }
                own.body.line = own.body.line.or(series.body.line);
                own.marker = own.marker.or(series.marker);
                own.labels = own.labels.or(series.labels);
                Some(own)
            }
            (own, series) => own.or(series),
        }
    };
    // Series are counted anew.
    let order: Vec<u32> = was.all_series().map(|s| s.index).collect();
    let place = |index: u32| order.iter().position(|i| *i == index).map(|i| i as u32);
    let before = a
        .series
        .iter()
        .filter_map(|l| Some((place(l.index)?, l.point)));
    let after = b.series.iter().map(|l| (l.index, l.point));
    let mut places: Vec<(u32, Option<u32>)> = before.chain(after).collect();
    places.sort_unstable();
    places.dedup();
    for (index, point) in places {
        let before = order.get(index as usize).copied();
        let (Some(x), Some(y)) = (
            before.and_then(|i| find(a, i, point)),
            find(b, index, point),
        ) else {
            continue;
        };
        if varied && point.is_some() && !a.series.iter().any(|l| l.point == point) {
            continue;
        }
        let mut label = told(&usual.label);
        label = label
            .into_iter()
            .map(|(k, v)| (format!("0.labels.0.0.{}", k.trim_start_matches("0.")), v))
            .collect();
        label.insert("0.body.line.0.width".into(), "1.0".into());
        label.insert("0.labels".into(), "None".into());
        let mut passed = vec!["0.point", "0.index", "0.color"];
        // What is no more than a line has nothing to fill, and a surface is
        // the colour of its heights.
        let place = index as usize;
        let mut kinds = was
            .plots
            .iter()
            .flat_map(|p| p.series.iter().map(|_| &p.kind));
        let kind = format!("{:?}", kinds.nth(place).unwrap());
        if ["Line", "Scatter", "Radar", "Stock", "Surface", "Other"]
            .iter()
            .any(|k| kind.starts_with(k))
            && x.body.fill != Paint::None
        {
            passed.push("body.fill.0.rgb");
        }
        let lines = compared(&x, &y, &label, &passed);
        out.extend(
            lines
                .iter()
                .map(|l| format!("series {index} {point:?} {l}")),
        );
    }
    out
}

/// What the question before a save says of charts, for each kind of
/// difference; `None` for one that no reader sees.
fn words(name: &str, line: &str) -> Result<Option<&'static str>, String> {
    const LOOKS: &str = "glows, soft edges, 3-D looks and other details of how charts look";
    const SETTINGS: &str = "some settings of axes, labels and legends of charts";
    const FROM_CELLS: &str = "that chart labels are read from cells, whose text they keep";
    const PATTERNS: &str = "patterns in charts, which become pictures";
    const MORE: &str = "some of what charts show";
    let (key, change) = line.split_once(": ").unwrap_or((line, ""));
    let is = |parts: &[&str]| parts.iter().any(|p| key.contains(p));
    Ok(Some(match () {
        // Dots over names, which only Excel has of such a file, and two plots
        // of a kind in turn.
        _ if name == "Gauge" && key.starts_with("axes.0") => return Ok(None),
        _ if name == "Gauge" && key.starts_with("category_axis") => return Ok(None),
        _ if name == "Radars" && key.starts_with("plots.") => return Ok(None),
        _ if is(&["glow", "marker.0", "no_end_cap", "LegendEntry"]) => LOOKS,
        _ if key.starts_with("view.0") || key.starts_with("walls") => LOOKS,
        _ if key.ends_with(".fill") && change.starts_with("Pattern") => PATTERNS,
        // The one colour of a pattern where it is not drawn.
        _ if name == "Pattern" && key.ends_with("body.fill.0.rgb") => return Ok(None),
        _ if key == "pivot" => "PivotTables, whose cells become plain values",
        _ if key.ends_with("wireframe") => MORE,
        // What names, closed books and parts of several places are of.
        _ if key.contains("formula") && change == "Some -> None" => MORE,
        _ if name == "Names" && key.contains("formula") => MORE,
        _ if key.ends_with("line.0.double") => LOOKS,
        _ if key.contains("gridlines.shade") || key.contains("fill.center") => LOOKS,
        _ if key.contains("fill.stops") => LOOKS,
        // A picture behind a label, which zcel does not draw.
        _ if key.ends_with("labels.0.1.fill") => PATTERNS,
        // Of lines that are not there.
        _ if key.starts_with("drop.shade") => return Ok(None),
        _ if key.ends_with("up_down.0.gap") || key == "legend_hidden" => SETTINGS,
        _ if ["category_axis.min", "category_axis.max"].contains(&key) => SETTINGS,
        _ if key.ends_with("first_angle") && change != "360.0 -> 0.0" => SETTINGS,
        // A turn is none, and between the parts of a label is a comma.
        _ if key.ends_with("first_angle") => return Ok(None),
        _ if key.ends_with("separator") && change == "Some -> None" => return Ok(None),
        // Those of the first series are those of all.
        _ if key.ends_with("categories") && change == "None -> Some" => return Ok(None),
        _ if key.ends_with("callout") => "callouts of chart labels",
        _ if is(&["labels.0.cells", "from_cells", "labels.0.own"]) => FROM_CELLS,
        // Those that said the cells alone say the text of theirs.
        _ if key.ends_with("labels.0.value") => FROM_CELLS,
        _ if key.ends_with("lines.drop") => "drop lines of charts",
        _ if is(&["data_table", "DataTable", "table.0", "table.1"]) => "data tables of charts",
        _ if is(&["axis.units", "minor_unit", "log.0"]) => SETTINGS,
        // The name of the only series, as words.
        _ if line == "title: None -> Some" => return Ok(None),
        // Each of them is compared.
        _ if key == "parts" => return Ok(None),
        // In docs/limitations.md: every chart of newer files has them.
        _ if key.starts_with("leader.") => return Ok(None),
        // The same: no one sees the categories of a second series.
        _ if name == "Areas of other categories" => return Ok(None),
        // Excel writes bars that have no ends, which are none.
        _ if name == "Custom bars" => return Ok(None),
        // An axis that is not there.
        _ if key.starts_with("axes.3.text") => return Ok(None),
        // Those that lie one after another are counted.
        _ if name == "Bubbles" && is(&["categories"]) => return Ok(None),
        // The space between a day and a month, said another way.
        _ if key.ends_with("format.0") && line.replace("\\ ", "\" \"").contains("mmm") => {
            return Ok(None);
        }
        _ => return Err(format!("{name}: nothing says {line}")),
    }))
}

/// Every look, label, axis and way of standing of Excel's charts is there
/// again after a chart was saved as .ods and read, or the question says
/// that it goes; and it says nothing of what stays.
#[test]
fn what_is_lost_of_charts_is_said() {
    const OURS: [&str; 12] = [
        "some of what charts show",
        "PivotTables, whose cells become plain values",
        "glows, soft edges, 3-D looks and other details of how charts look",
        "patterns in charts, which become pictures",
        "some pictures",
        "some settings of axes, labels and legends of charts",
        "callouts of chart labels",
        "that chart labels are read from cells, whose text they keep",
        "where some parts of charts were moved to",
        "data tables of charts",
        "drop lines of charts",
        "some charts",
    ];
    let files = [
        "corpus/charts.xlsx",
        "excel-oracle/chart-3d-views.xlsx",
        "excel-oracle/chart-dates.xlsx",
        "excel-oracle/chart-draw.xlsx",
        "excel-oracle/chart-edited.xlsx",
        "excel-oracle/chart-elements.xlsx",
        "excel-oracle/chart-extras.xlsx",
        "excel-oracle/chart-layouts.xlsx",
        "excel-oracle/chart-ods.xlsx",
        "excel-oracle/chart-part-formats-more.xlsx",
        "excel-oracle/chart-part-formats.xlsx",
        "excel-oracle/chart-part-layouts.xlsx",
        "excel-oracle/chart-part-looks.xlsx",
        "excel-oracle/chart-part-options.xlsx",
        "excel-oracle/chart-style-edited.xlsx",
        "excel-oracle/chart-style-src.xlsx",
        "excel-oracle/charts-src.xlsx",
        "excel-oracle/chart-ods-read.xlsx",
        "excel-oracle/chart-ods-more.xlsx",
        "excel-oracle/chart-ods-more-read.xlsx",
        "excel-oracle/chart-ranges-src.xlsx",
        "excel-oracle/chart-ranges-sheet-deleted.xlsx",
        "excel-oracle/chart-ranges-cut-away.xlsx",
        "excel-oracle/chart-sheets.xlsx",
        "excel-oracle/chart-styles-gallery.xlsx",
        "excel-oracle/pivot-charts.xlsx",
        "excel-oracle/pivot-charts-collapsed.xlsx",
        "excel-oracle/pivot-charts-changed.xlsx",
        "excel-oracle/formatted-pivot-values.xlsx",
        "excel-oracle/secondary-axes.xlsx",
        "excel-oracle/sheet-copy.xlsx",
        "excel-oracle/statistics-src.xlsx",
        "excel-oracle/chart-ex.xlsx",
        "xlsb/pivot-charts.xlsb",
        "xlsb/views.xlsx",
        "twins/objects.xlsx",
        "../../src/package/chart_parts/chart-3d.xlsx",
        "../../src/package/chart_parts/chart-ex.xlsx",
        "../../src/package/chart_parts/chart-kinds.xlsx",
        "../../src/package/chart_parts/chart-styles.xlsx",
    ];
    let mut silent = Vec::new();
    for file in files {
        let path = fixture(file);
        let (_dir, to, left_out) = as_ods(&path);
        let was = charts(&zcel_io::load(&path).unwrap().book);
        let loaded = zcel_io::load(&to).unwrap();
        let is = charts(&loaded.book);
        if was.len() != is.len() {
            // Chart sheets, and charts of the kinds of 2016.
            let gone = ["chart sheets", "some charts and diagrams"];
            if !left_out.iter().any(|w| gone.contains(w)) {
                silent.push(format!("{file}: {} left, {left_out:?}", is.len()));
            }
            continue;
        }
        let mut needed = BTreeSet::new();
        for ((name, a), (_, b)) in was.iter().zip(&is) {
            for line in differences(a, b) {
                match words(name, &line) {
                    Ok(what) => needed.extend(what),
                    Err(line) => silent.push(format!("{file}: {line}")),
                }
            }
        }
        if file == "excel-oracle/chart-ods.xlsx" {
            // Those of labels on their own, which zcel keeps in an .xlsx
            // file and does not draw.
            needed.insert("callouts of chart labels");
        }
        let said: BTreeSet<&str> = left_out.into_iter().filter(|w| OURS.contains(w)).collect();
        if said != needed {
            silent.push(format!("{file}: says {said:?} of {needed:?}"));
        }
        // What zcel writes it reads.
        let passed: Vec<_> = loaded
            .report
            .warnings()
            .iter()
            .filter(|w| matches!(w, Warning::Unreadable(_)))
            .collect();
        if !passed.is_empty() {
            silent.push(format!("{file}: {passed:?}"));
        }
    }
    assert!(silent.is_empty(), "{}", silent.join("\n"));
}

/// How the charts of `name`.ods, which Excel wrote, are not to zcel what
/// Excel made of them when it read that file again, and what is said of
/// what is not read.
fn unlike_excel(name: &str) -> (Vec<String>, Vec<String>) {
    let loaded = zcel_io::load(&fixture(&format!("excel-oracle/{name}.ods"))).unwrap();
    let excel = zcel_io::load(&fixture(&format!("excel-oracle/{name}-read.xlsx"))).unwrap();
    let (was, is) = (charts(&excel.book), charts(&loaded.book));
    assert_eq!(was.len(), is.len());
    let mut lines = Vec::new();
    for ((name, a), (_, b)) in was.iter().zip(&is) {
        let all = differences(a, b);
        lines.extend(all.into_iter().map(|l| format!("{name}: {l}")));
    }
    let alike = |line: &String| {
        let (key, change) = line
            .split_once(": ")
            .unwrap()
            .1
            .split_once(": ")
            .unwrap_or_default();
        let (a, b) = change.split_once(" -> ").unwrap_or_default();
        let number = |t: &str| t.parse::<f64>().unwrap_or(f64::NAN);
        // Excel says a cell as a range from itself to itself.
        let cell = |t: &str| match t.trim_matches('"').split_once(':') {
            Some((from, to)) if from.ends_with(to) => format!("\"{from}\""),
            _ => t.to_owned(),
        };
        // It turns a chart a degree less each time it opens it.
        key.starts_with("view.0.t") && number(b) - number(a) == 1.
            || key.ends_with("formula.0") && cell(a) == cell(b)
            // Marks without a colour have those of the theme, and a file
            // like this has none.
            || key.ends_with("marker.0.2.fill.0.rgb")
            || key.ends_with("body.fill.0.rgb")
            // Where they are and what is between them anyway.
            || key.ends_with("labels.0.position") && a == "None"
            || key.ends_with("labels.0.separator") && b == "None"
            // A whole turn is none.
            || key.ends_with("angle") && (number(a) - number(b)).rem_euclid(360.) == 0.
    };
    lines.retain(|line| !alike(line));
    let unread = loaded.report.warnings().iter();
    let unread = unread.filter_map(|w| match w {
        Warning::Unreadable(what) => Some(what.to_string()),
        _ => None,
    });
    (lines, unread.collect())
}

/// Charts that Excel saved as .ods are to zcel what they are to Excel, but
/// for the few things that Excel does not read again as it wrote them.
#[test]
fn excels_own_charts_are_read_as_excel_reads_them() {
    let (lines, passed) = unlike_excel("chart-ods");
    let known = [
        // Said when the file is opened, as below.
        "Custom bars: plots.0.series.1.detail.error_bars: - -> []",
        "Custom bars: plots.0.series.1.extras.error_bars: 1 -> 0",
        "Custom bars: parts: - -> []",
        "Custom bars: ErrorBars { series: 1, along_x: false } gone",
        // In the file, and Excel does not read it.
        "Ring: plots.0.series.1.categories: None -> Some",
        "Cones: view.0.shape: Box -> Cone",
        // What Excel finds out by itself of a file that does not say it.
        "From above: view: Some -> None",
        "Prices: category_axis.base_unit: Some -> None",
        "Dates: category_axis.base_unit: Some -> None",
        "Dates: category_axis.major_unit: Some -> None",
    ];
    assert_eq!(lines, known, "{}", lines.join("\n"));
    // Error bars from cells, of which Excel does not write the cells.
    assert_eq!(passed, ["some of what charts show"]);

    let (lines, passed) = unlike_excel("chart-ods-more");
    let known = [
        // Excel has an axis of names under the dots, with its own looks.
        "Gauge: category_axis.gridlines: true -> false",
        // Excel has an axis of names under the dots, with its own looks.
        "Gauge: category_axis.minor_ticks: Some -> None",
        // Excel has an axis of names under the dots, with its own looks.
        "Gauge: category_axis.ticks: Some -> None",
        "Gauge: axes.0.gridlines.shade.rgb: 9013641 -> 14277081",
        "Gauge: axes.0.gridlines.width: 1.3334383 -> 1.0",
        "Gauge: axes.0.line.0.shade.rgb: 9013641 -> 14277081",
        "Gauge: axes.0.line.0.width: 1.3334383 -> 1.0",
        "Gauge: axes.0.text.color: 0 -> 5855577",
        "Gauge: axes.0.text.face.family: Some -> None",
        "Gauge: axes.0.text.size: 13.333333 -> 12.0",
        "Pie on pie: plots.0.series.1.categories: None -> Some",
        // Slices round slices are one plot to Excel.
        "Ring and pie: plots.0.series.1: Series -> -",
        // Slices round slices are one plot to Excel.
        "Ring and pie: plots.1: - -> Plot",
        // What Excel finds out by itself of dates.
        "Months: category_axis.base_unit: Some -> None",
        "Months: category_axis.major_unit: Some -> None",
        "Dates with ends: category_axis.base_unit: Some -> None",
        // Excel does not read them as it wrote them.
        "Dates with ends: category_axis.max: Some -> None",
        "Dates with ends: category_axis.min: Some -> None",
        "Dates as words: category_axis.base_unit: Some -> None",
        "Volume and prices: category_axis.base_unit: Some -> None",
        "Volume and prices: secondary_category_axis.base_unit: Some -> None",
        "Volume and all prices: category_axis.base_unit: Some -> None",
        "Volume and all prices: secondary_category_axis.base_unit: Some -> None",
        // One is filled and two are lines, and Excel fills all.
        "Radars: plots.0.kind.filled: true -> false",
        "Radars: plots.0.series.0.fill: Some -> None",
        "Radars: plots.0.series.0.markers: None -> Some",
        "Radars: plots.0.series.0.no_line: false -> true",
        "Radars: plots.0.series.1.markers: None -> Some",
        "Radars: plots.0.series.2.markers: None -> Some",
        // Of no series.
        "Nothing: plots.0.kind.gap: 1.5 -> 0.0",
    ];
    assert_eq!(lines, known, "{}", lines.join("\n"));
    assert_eq!(passed, ["links to other files", "some of what charts show"]);
}

/// What went when a chart became one of an .ods file went once: saved again
/// it stays as it is and nothing is said of it, and so in an .xlsx file.
#[test]
fn charts_of_an_ods_file_stay_as_they_are() {
    let files = [
        "excel-oracle/chart-3d-views.xlsx",
        "excel-oracle/chart-dates.xlsx",
        "excel-oracle/chart-elements.xlsx",
        "excel-oracle/chart-layouts.xlsx",
        "excel-oracle/chart-ods.xlsx",
        "excel-oracle/chart-ods.ods",
        "excel-oracle/chart-ods-more.xlsx",
        "excel-oracle/chart-ods-more.ods",
        "excel-oracle/chart-part-looks.xlsx",
        "excel-oracle/chart-part-options.xlsx",
        "excel-oracle/pivot-charts-changed.xlsx",
        "excel-oracle/secondary-axes.xlsx",
        "xlsb/pivot-charts.xlsb",
        "../../src/package/chart_parts/chart-3d.xlsx",
        "../../src/package/chart_parts/chart-kinds.xlsx",
        "../../src/package/chart_parts/chart-styles.xlsx",
    ];
    let mut drifts = Vec::new();
    for file in files {
        let (dir, once, _) = as_ods(&fixture(file));
        let was = charts(&zcel_io::load(&once).unwrap().book);
        for name in ["b.ods", "b.xlsx"] {
            let to = dir.path().join(name);
            let said = saved(&once, &to);
            if said.iter().any(|w| w.contains("chart")) {
                drifts.push(format!("{file} as {name}: says {said:?}"));
            }
            let is = charts(&zcel_io::load(&to).unwrap().book);
            if was.len() != is.len() {
                drifts.push(format!("{file} as {name}: {} of {}", is.len(), was.len()));
            }
            for ((chart, a), (_, b)) in was.iter().zip(&is) {
                let lines = differences(a, b);
                drifts.extend(
                    lines
                        .iter()
                        .map(|l| format!("{file} as {name}: {chart}: {l}")),
                );
            }
        }
    }
    assert!(drifts.is_empty(), "{}", drifts.join("\n"));
}
