//! A chart part as the document an .ods file has for it: `ods/chart.rs`
//! the other way round, with the names and the order Excel gives things.

use std::collections::BTreeMap;
use std::fmt::Write;

use zcel_core::chart::palette::{Change, changed_by};

use super::super::super::model::attr;
use super::super::super::xml::Node;
use super::formula::expression;
use super::rules::{local, part};
use super::{DECLARATION, SPACES, inches, xml_text};

/// A length in a drawing in inches.
fn emu(text: &str) -> Option<f64> {
    Some(text.parse::<f64>().ok()? / 914_400.)
}

fn val<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    part(node, name)?.get("val")
}

/// Whether the switch `name` is on; one without a value is.
fn flag(node: &Node, name: &str) -> bool {
    part(node, name).is_some_and(|n| !matches!(n.get("val"), Some("0" | "false")))
}

fn all<'a>(node: &'a Node, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
    node.nodes().filter(move |n| local(n) == name)
}

/// The colours of the theme, in the order styles count them.
pub(super) type Theme = [u32; 10];

/// The colour of a `solidFill`.
fn color(fill: &Node, theme: &Theme) -> Option<String> {
    let node = fill.nodes().next()?;
    let value = node.get("val")?;
    let base = match local(node) {
        "srgbClr" => u32::from_str_radix(value, 16).ok()?,
        "sysClr" => u32::from_str_radix(node.get("lastClr")?, 16).ok()?,
        "prstClr" if value == "black" => 0,
        "prstClr" if value == "white" => 0xFF_FFFF,
        "schemeClr" => {
            let place = match value {
                "bg1" | "lt1" => 0,
                "tx1" | "dk1" => 1,
                "bg2" | "lt2" => 2,
                "tx2" | "dk2" => 3,
                accent => 3 + accent.strip_prefix("accent")?.parse::<usize>().ok()?,
            };
            *theme.get(place)?
        }
        _ => return None,
    };
    let changes: Vec<Change> = node
        .nodes()
        .filter_map(|c| {
            let by = c.get("val")?.parse::<f32>().ok()? / 100_000.;
            Some(match local(c) {
                "lumMod" => Change::LumMod(by),
                "lumOff" => Change::LumOff(by),
                "satMod" => Change::SatMod(by),
                "shade" => Change::Shade(by),
                "tint" => Change::Tint(by),
                _ => return None,
            })
        })
        .collect();
    Some(format!("#{:06X}", changed_by(base, &changes)))
}

/// The document while it is written: its styles and what may be said of
/// nothing in it.
struct Document<'a> {
    theme: &'a Theme,
    /// What a name in a formula of the chart stands for.
    named: &'a dyn Fn(&str) -> Option<String>,
    styles: String,
    count: usize,
    /// Texts and numbers the chart has itself, one in each row.
    own: Vec<Vec<(String, bool)>>,
    lost: bool,
}

impl Document<'_> {
    /// A style with `inside`, by its name.
    fn style(&mut self, inside: &str) -> String {
        self.count += 1;
        let name = format!("ch{}", self.count);
        let _ = write!(
            self.styles,
            r#"<style:style style:name="{name}" style:family="chart">{inside}</style:style>"#
        );
        name
    }

    /// The fill and the line `node` has in its `spPr`. What it does not say
    /// is `fill` and `line`; `None` there says nothing.
    fn shape(&mut self, node: &Node, fill: Option<String>, line: Option<String>) -> String {
        let shape = part(node, "spPr");
        let mut out = String::from("<style:graphic-properties");
        let own = shape.and_then(|s| {
            s.nodes().find_map(|n| match local(n) {
                "noFill" => Some(None),
                "solidFill" => color(n, self.theme).map(Some),
                "gradFill" | "pattFill" | "blipFill" => {
                    self.lost = true;
                    // One of its colours, for all of it.
                    let first = n
                        .nodes()
                        .flat_map(Node::nodes)
                        .find_map(|c| color(c, self.theme));
                    first.map(Some)
                }
                _ => None,
            })
        });
        match own.unwrap_or(fill) {
            Some(color) => {
                out += r#" draw:fill="solid""#;
                out += &attr("draw:fill-color", color);
            }
            None => out += r#" draw:fill="none""#,
        }
        let ln = shape.and_then(|s| part(s, "ln"));
        let none = ln.is_some_and(|l| part(l, "noFill").is_some());
        let own = ln
            .and_then(|l| part(l, "solidFill"))
            .and_then(|f| color(f, self.theme));
        match own.or(line).filter(|_| !none) {
            Some(color) => {
                let width = ln.and_then(|l| emu(l.get("w")?)).unwrap_or(0.01);
                let dashed = ln
                    .and_then(|l| val(l, "prstDash"))
                    .is_some_and(|d| d != "solid");
                self.lost |= dashed;
                out += r#" draw:stroke="solid""#;
                out += &attr("svg:stroke-width", inches(width));
                out += &attr("svg:stroke-color", color);
            }
            None => out += r#" draw:stroke="none""#,
        }
        out + "/>"
    }

    /// The letters of `node`, by its `txPr` or its own text.
    fn letters(&self, node: &Node, size: f64, bold: bool) -> String {
        let look = part(node, "txPr")
            .or_else(|| part(node, "tx").and_then(|t| part(t, "rich")))
            .and_then(|t| part(t, "p"))
            .and_then(|p| {
                let run = part(p, "r").and_then(|r| part(r, "rPr"));
                // A run says what it has another way than the paragraph.
                run.filter(|r| r.get("sz").is_some() || r.get("b").is_some())
                    .or_else(|| part(p, "pPr").and_then(|p| part(p, "defRPr")))
            });
        let get = |name: &str| look.and_then(|l| l.get(name));
        let on = |name: &str, usual: bool| get(name).map_or(usual, |v| v == "1" || v == "true");
        let size = get("sz")
            .and_then(|s| s.parse::<f64>().ok())
            .map_or(size, |s| s / 100.);
        let color = look
            .and_then(|l| part(l, "solidFill"))
            .and_then(|f| color(f, self.theme))
            .unwrap_or_else(|| "#000000".into());
        let mut out = String::from("<style:text-properties");
        out += &attr("fo:color", color);
        out += &attr("fo:font-size", format!("{size}pt"));
        let weight = if on("b", bold) { "bold" } else { "normal" };
        out += &attr("fo:font-weight", weight);
        let slant = if on("i", false) { "italic" } else { "normal" };
        out += &attr("fo:font-style", slant);
        out + "/>"
    }

    fn title(&mut self, node: &Node, size: f64, usual: &str) -> String {
        let text = part(node, "tx").map(|tx| match part(tx, "rich") {
            Some(rich) => all(rich, "p").map(Node::text).collect::<Vec<_>>(),
            // Out of a cell, whose text the chart remembers.
            None => vec![
                cached(tx)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .next()
                    .unwrap_or_default(),
            ],
        });
        let lines = text.unwrap_or_else(|| vec![usual.to_owned()]);
        if lines.iter().all(|l| l.trim().is_empty()) {
            return String::new();
        }
        let turned = part(node, "tx")
            .and_then(|t| part(t, "rich"))
            .or_else(|| part(node, "txPr"))
            .and_then(|r| part(r, "bodyPr"))
            .and_then(|b| b.get("rot")?.parse::<f64>().ok())
            .filter(|r| *r != 0.)
            .map(|r| (-r / 60_000.).rem_euclid(360.));
        let mut inside = String::from(r#"<style:chart-properties chart:auto-position="true""#);
        if let Some(turned) = turned {
            inside += &attr("style:rotation-angle", turned);
        }
        inside += "/>";
        inside += &self.shape(node, None, None);
        inside += &self.letters(node, size, true);
        let style = self.style(&inside);
        let lines: String = lines
            .iter()
            .map(|l| format!("<text:p>{}</text:p>", xml_text(l)))
            .collect();
        format!(
            "<chart:title{}>{lines}</chart:title>",
            attr("chart:style-name", style)
        )
    }

    /// The cells `node`, a `cat`, `val` or the like, is of; what it holds
    /// itself goes to the chart's own table.
    fn cells(&mut self, node: &Node) -> Option<String> {
        if let Some(of) = node.nodes().find(|n| local(n).ends_with("Ref")) {
            let formula = part(of, "f").map(Node::text).unwrap_or_default();
            // A name has no place here, but the cells it stands for do.
            let cells = addresses(&formula).or_else(|| addresses(&(self.named)(&formula)?));
            if cells.is_some() {
                return cells;
            }
            // Of another file, say: the values last read stay, as they do
            // in the files Excel writes.
            self.lost = true;
        }
        let numbers = ["numLit", "numRef"].iter().any(|n| part(node, n).is_some());
        let list = cached(node)?;
        if list.is_empty() {
            return None;
        }
        let row = self.own.len() + 1;
        let last = column(list.len() as u32 - 1);
        self.own.push(
            list.into_iter()
                .map(|v| (v.unwrap_or_default(), numbers))
                .collect(),
        );
        Some(if last == "A" {
            format!("local-table.$A${row}")
        } else {
            format!("local-table.$A${row}:.${last}${row}")
        })
    }

    /// What the chart has itself, as a table in it.
    fn table(&self) -> String {
        if self.own.is_empty() {
            return String::new();
        }
        let wide = self.own.iter().map(Vec::len).max().unwrap_or(1);
        let mut out = format!(
            r#"<table:table table:name="local-table"><table:table-columns><table:table-column table:number-columns-repeated="{wide}"/></table:table-columns><table:table-rows>"#
        );
        for row in &self.own {
            out += "<table:table-row>";
            for (value, number) in row {
                let kind = if *number && !value.is_empty() {
                    attr("office:value-type", "float") + &attr("office:value", value)
                } else {
                    attr("office:value-type", "string")
                };
                let _ = write!(
                    out,
                    "<table:table-cell{kind}><text:p>{}</text:p></table:table-cell>",
                    xml_text(value)
                );
            }
            out += "</table:table-row>";
        }
        out + "</table:table-rows></table:table>"
    }
}

/// The cells a chart's formula names, as a document says them; `None` for
/// one that is more than cells.
fn addresses(formula: &str) -> Option<String> {
    let text = expression(formula.trim_start_matches(['(', '=']).trim_end_matches(')')).ok()?;
    let parts: Option<Vec<&str>> = text
        .split('~')
        .map(|p| p.strip_prefix('[')?.strip_suffix(']'))
        .collect();
    let parts = parts?;
    let bad = parts.iter().any(|p| p.contains(['#', '[']));
    (!bad).then(|| parts.join(" "))
}

/// The letters of a column.
fn column(mut at: u32) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, char::from(b'A' + (at % 26) as u8));
        match (at / 26).checked_sub(1) {
            Some(next) => at = next,
            None => return out,
        }
    }
}

/// The points a chart holds under `node`: of its own or remembered.
fn cached(node: &Node) -> Option<Vec<Option<String>>> {
    // `<c:tx><c:v>`: a name and no more.
    if let Some(v) = part(node, "v") {
        return Some(vec![Some(v.text())]);
    }
    let mut holder = node.nodes().find(|n| {
        matches!(
            local(n),
            "strRef" | "numRef" | "strLit" | "numLit" | "multiLvlStrRef"
        )
    })?;
    if let Some(cache) = holder.nodes().find(|n| local(n).ends_with("Cache")) {
        holder = cache;
    }
    let points: BTreeMap<usize, String> = all(holder, "pt")
        .filter_map(|p| Some((p.get("idx")?.parse().ok()?, part(p, "v")?.text())))
        .collect();
    let count = points.keys().last().map_or(0, |l| l + 1);
    // As many as a sheet has columns.
    (count <= 16_384).then(|| (0..count).map(|i| points.get(&i).cloned()).collect())
}

/// The class of the plot `node`; `None` for one that has no form here.
fn class(node: &Node) -> Option<&'static str> {
    Some(match local(node) {
        "barChart" | "bar3DChart" => "chart:bar",
        "lineChart" | "line3DChart" => "chart:line",
        "areaChart" | "area3DChart" => "chart:area",
        "pieChart" | "pie3DChart" => "chart:circle",
        "doughnutChart" => "chart:ring",
        "scatterChart" => "chart:scatter",
        "bubbleChart" => "chart:bubble",
        "radarChart" if val(node, "radarStyle") == Some("filled") => "chart:filled-radar",
        "radarChart" => "chart:radar",
        _ => return None,
    })
}

/// The chart in `space`, `width` by `height` inches large, as the
/// document's `content.xml`, and whether something of it is left out;
/// `None` for a kind of chart with no form here.
pub(super) fn document(
    space: &Node,
    theme: &Theme,
    (width, height): (f64, f64),
    named: &dyn Fn(&str) -> Option<String>,
) -> Option<(String, bool)> {
    let chart = part(space, "chart")?;
    let area = part(chart, "plotArea")?;
    let plots: Vec<(&Node, &str)> = area
        .nodes()
        .filter(|n| local(n).ends_with("Chart"))
        .map(|n| Some((n, class(n)?)))
        .collect::<Option<_>>()?;
    let (first, main) = *plots.first()?;
    let mut out = Document {
        theme,
        named,
        styles: String::new(),
        count: 0,
        own: Vec::new(),
        lost: false,
    };
    let bar = plots.iter().find(|(_, c)| *c == "chart:bar").map(|p| p.0);
    let across = bar.and_then(|b| val(b, "barDir")) == Some("bar");
    let grouping = val(first, "grouping").unwrap_or("standard");
    let deep = local(first).contains("3D");
    let blanks = match val(chart, "dispBlanksAs") {
        Some("zero") => "use-zero",
        Some("span") => "ignore",
        _ => "leave-gap",
    };
    let usual = format!(
        r#" chart:three-dimensional="{deep}" chart:vertical="{across}" chart:stacked="{}" chart:percentage="{}""#,
        grouping == "stacked",
        grouping == "percentStacked"
    );
    let grey = || Some("#898989".to_owned());
    let white = || Some("#FFFFFF".to_owned());

    // The whole.
    let mut inside = format!(
        r#"<style:chart-properties{usual} chart:symbol-type="none" chart:include-hidden-cells="{}" chart:treat-empty-cells="{blanks}"/>"#,
        part(chart, "plotVisOnly").is_some() && !flag(chart, "plotVisOnly")
    );
    inside += &out.shape(space, white(), grey());
    inside += &out.letters(space, 10., false);
    let whole = out.style(&inside);

    let all_series: Vec<(&Node, &str, &Node)> = plots
        .iter()
        .flat_map(|(plot, class)| all(plot, "ser").map(move |s| (*plot, *class, s)))
        .collect();
    let mut heading = String::new();
    if let Some(title) = part(chart, "title") {
        // Without words it is the name of the only series.
        let name = match all_series.as_slice() {
            [(_, _, only)] => part(only, "tx")
                .and_then(cached)
                .and_then(|c| c.into_iter().flatten().next()),
            _ => None,
        };
        heading = out.title(title, 18., name.as_deref().unwrap_or("Chart Title"));
    }
    let mut key = String::new();
    if let Some(legend) = part(chart, "legend") {
        let place = match val(legend, "legendPos") {
            Some("l") => "start",
            Some("t") => "top",
            Some("b") => "bottom",
            Some("tr") => "top-end",
            _ => "end",
        };
        let inside = out.shape(legend, None, None) + &out.letters(legend, 10., false);
        let style = out.style(&inside);
        let _ = write!(
            key,
            r#"<chart:legend chart:legend-position="{place}" chart:legend-align="center"{}/>"#,
            attr("chart:style-name", style)
        );
    }

    // The axes: those of the first plot, and what others are against.
    let axes = |plot: &Node| -> Vec<String> {
        all(plot, "axId")
            .filter_map(|a| a.get("val").map(str::to_owned))
            .collect()
    };
    let own_axes = axes(first);
    let is_second = |plot: &Node| axes(plot) != own_axes;
    let axis = |id: Option<&String>| {
        let id = id?;
        area.nodes()
            .filter(|n| matches!(local(n), "catAx" | "valAx" | "dateAx" | "serAx"))
            .find(|n| val(n, "axId") == Some(id))
    };
    let other = plots.iter().map(|p| p.0).find(|p| is_second(p));
    let scatter = matches!(main, "chart:scatter" | "chart:bubble");
    let mut categories = String::new();
    if !scatter
        && let Some(cells) = all_series
            .iter()
            .find_map(|(_, _, s)| part(s, "cat"))
            .and_then(|c| out.cells(c))
    {
        categories = format!(
            "<chart:categories{}/>",
            attr("table:cell-range-address", cells)
        );
    }
    let round = matches!(main, "chart:circle" | "chart:ring");
    let mut body = String::new();
    for (dimension, name, node, plot, inner) in [
        (
            "x",
            "primary-x",
            axis(own_axes.first()),
            first,
            categories.as_str(),
        ),
        ("y", "primary-y", axis(own_axes.get(1)), first, ""),
        (
            "y",
            "secondary-y",
            other.and_then(|p| axis(axes(p).get(1))),
            other.unwrap_or(first),
            "",
        ),
    ] {
        if node.is_none() && name == "secondary-y" {
            continue;
        }
        if node.is_none() && round && inner.is_empty() {
            // Of a pie without both axes Excel shows nothing.
            let _ = write!(
                body,
                r#"<chart:axis chart:dimension="{dimension}" chart:name="{name}"/>"#
            );
            continue;
        }
        let empty = Node::default();
        body += &out.axis(node.unwrap_or(&empty), plot, (dimension, name), inner);
    }

    // Scatter series share the cells along the bottom.
    for (i, (plot, class, series)) in all_series.iter().enumerate() {
        body += &out.series(i, plot, class, series, is_second(plot), &usual);
    }

    let mut inside = format!(
        r#"<style:chart-properties{usual} chart:auto-position="true" chart:treat-empty-cells="{blanks}""#
    );
    if round && let Some(angle) = val(first, "firstSliceAng").and_then(|a| a.parse::<f64>().ok()) {
        inside += &attr("chart:angle-offset", (90. - angle).rem_euclid(360.));
    }
    if main == "chart:scatter" && all(first, "ser").any(|s| flag(s, "smooth")) {
        inside += r#" chart:interpolation="cubic-spline""#;
    }
    inside += "/>";
    let plot_area = out.style(&inside);
    let wall = out.shape(area, None, None);
    let wall = out.style(&wall);
    let table = out.table();
    let size = attr("svg:width", inches(width)) + &attr("svg:height", inches(height));
    let xml = format!(
        r#"{DECLARATION}<office:document-content{SPACES}><office:automatic-styles>{}</office:automatic-styles><office:body><office:chart><chart:chart chart:class="{main}"{size}{}>{heading}{key}<chart:plot-area{}>{body}<chart:wall{}/></chart:plot-area>{table}</chart:chart></office:chart></office:body></office:document-content>"#,
        out.styles,
        attr("chart:style-name", whole),
        attr("chart:style-name", plot_area),
        attr("chart:style-name", wall),
    );
    let more = |n: &Node| {
        [
            "trendline",
            "errBars",
            "dropLines",
            "hiLowLines",
            "upDownBars",
        ]
        .iter()
        .any(|name| part(n, name).is_some())
    };
    let lost = out.lost
        || part(area, "dTable").is_some()
        || plots.iter().any(|(p, _)| more(p))
        || all_series.iter().any(|(_, _, s)| more(s));
    Some((xml, lost))
}

impl Document<'_> {
    fn axis(
        &mut self,
        axis: &Node,
        plot: &Node,
        (dimension, name): (&str, &str),
        inner: &str,
    ) -> String {
        let scaling = part(axis, "scaling").cloned().unwrap_or_default();
        let tick = |name: &str, usual: &str| {
            let mark = val(axis, name).unwrap_or(usual).to_owned();
            (
                mark == "in" || mark == "cross",
                mark == "out" || mark == "cross",
            )
        };
        let (major_in, major_out) = tick("majorTickMark", "out");
        let (minor_in, minor_out) = tick("minorTickMark", "none");
        let place = val(axis, "tickLblPos").unwrap_or("nextTo");
        let mut inside = format!(
            r#"<style:chart-properties chart:visible="{}" chart:logarithmic="{}" chart:reverse-direction="{}" chart:tick-marks-major-inner="{major_in}" chart:tick-marks-major-outer="{major_out}" chart:tick-marks-minor-inner="{minor_in}" chart:tick-marks-minor-outer="{minor_out}" chart:display-label="{}" chart:axis-label-position="{}""#,
            !flag(axis, "delete"),
            part(&scaling, "logBase").is_some(),
            val(&scaling, "orientation") == Some("maxMin"),
            place != "none",
            match place {
                "low" => "outside-start",
                "high" => "outside-end",
                _ => "near-axis",
            }
        );
        for (name, value) in [
            ("chart:minimum", val(&scaling, "min")),
            ("chart:maximum", val(&scaling, "max")),
            ("chart:interval-major", val(axis, "majorUnit")),
        ] {
            if let Some(value) = value {
                inside += &attr(name, value);
            }
        }
        if dimension == "y" && local(plot).starts_with("bar") {
            inside += &attr("chart:gap-width", val(plot, "gapWidth").unwrap_or("150"));
            inside += &attr("chart:overlap", val(plot, "overlap").unwrap_or("0"));
        }
        inside += "/>";
        inside += &self.shape(axis, None, Some("#898989".into()));
        inside += &self.letters(axis, 10., false);
        let style = self.style(&inside);
        let mut out = format!(
            r#"<chart:axis chart:dimension="{dimension}" chart:name="{name}"{}>"#,
            attr("chart:style-name", style)
        );
        if let Some(title) = part(axis, "title") {
            out += &self.title(title, 10., "Axis Title");
        }
        out += inner;
        for (tag, class) in [("majorGridlines", "major"), ("minorGridlines", "minor")] {
            if let Some(grid) = part(axis, tag) {
                let inside = self.shape(grid, None, Some("#898989".into()));
                let style = self.style(&inside);
                let _ = write!(
                    out,
                    r#"<chart:grid chart:class="{class}"{}/>"#,
                    attr("chart:style-name", style)
                );
            }
        }
        out + "</chart:axis>"
    }

    fn series(
        &mut self,
        place: usize,
        plot: &Node,
        class: &str,
        series: &Node,
        second: bool,
        usual: &str,
    ) -> String {
        // A series that says no colour has one of the theme's in turn.
        let turn = |i: usize| Some(format!("#{:06X}", self.theme[4 + i % 6]));
        let number = val(series, "idx").and_then(|i| i.parse::<usize>().ok());
        let own = turn(number.unwrap_or(place));
        let colors: Vec<_> = (0..6).map(turn).collect();
        let lines = matches!(class, "chart:line" | "chart:scatter" | "chart:radar");
        let symbol = part(series, "marker").and_then(|m| val(m, "symbol"));
        let mut inside = format!("<style:chart-properties{usual}");
        if lines {
            let usual_marks = match class {
                "chart:line" => flag(plot, "marker"),
                "chart:radar" => val(plot, "radarStyle") == Some("marker"),
                _ => true,
            };
            let symbol = match symbol {
                Some("none") => "none",
                Some(_) => "automatic",
                None if usual_marks => "automatic",
                None => "none",
            };
            inside += &attr("chart:symbol-type", symbol);
        }
        let labels = part(series, "dLbls").or_else(|| part(plot, "dLbls"));
        if let Some(labels) = labels.filter(|l| !flag(l, "delete")) {
            let shown = match (flag(labels, "showVal"), flag(labels, "showPercent")) {
                (true, true) => "value-and-percentage",
                (true, false) => "value",
                (false, true) => "percentage",
                (false, false) => "none",
            };
            inside += &attr("chart:data-label-number", shown);
            inside += &attr("chart:data-label-text", flag(labels, "showCatName"));
            inside += &attr("chart:data-label-series", flag(labels, "showSerName"));
        }
        inside += "/>";
        inside += &if lines {
            self.shape(series, None, own)
        } else {
            self.shape(series, own, None)
        };
        let style = self.style(&inside);

        let value_name = if part(series, "yVal").is_some() {
            "yVal"
        } else {
            "val"
        };
        let mut values = part(series, value_name).and_then(|v| self.cells(v));
        let mut domains = Vec::new();
        if class == "chart:bubble" {
            // Its cells are the sizes, after how high and how far along.
            domains.extend(values.take());
            values = part(series, "bubbleSize").and_then(|v| self.cells(v));
        }
        if matches!(class, "chart:bubble" | "chart:scatter") {
            domains.extend(part(series, "xVal").and_then(|v| self.cells(v)));
        }
        let mut out = String::from("<chart:series");
        if let Some(values) = values {
            out += &attr("chart:values-cell-range-address", values);
        }
        if let Some(name) = part(series, "tx") {
            // A name that is no cell's is in the chart's own table.
            let cell = self.cells(name);
            if let Some(cell) = cell {
                out += &attr("chart:label-cell-address", cell);
            }
        }
        out += &attr("chart:class", class);
        out += &attr(
            "chart:attached-axis",
            if second { "secondary-y" } else { "primary-y" },
        );
        out += &attr("chart:style-name", style);
        out.push('>');
        for domain in domains {
            let _ = write!(
                out,
                "<chart:domain{}/>",
                attr("table:cell-range-address", domain)
            );
        }
        // Points with a look of their own, and slices, which all have one.
        let points: BTreeMap<usize, &Node> = all(series, "dPt")
            .filter_map(|p| Some((val(p, "idx")?.parse().ok()?, p)))
            .collect();
        let count = part(series, value_name)
            .and_then(cached)
            .map_or(0, |c| c.len());
        let varied = flag(plot, "varyColors") && !lines;
        let slices = if varied { count.min(256) } else { 0 };
        let last = points.keys().last().map_or(0, |l| l + 1).min(4096);
        for at in 0..slices.max(last) {
            let empty = Node::default();
            let point = points.get(&at).copied();
            if point.is_none() && !varied {
                out += "<chart:data-point/>";
                continue;
            }
            let color = if varied { colors[at % 6].clone() } else { None };
            let inside = self.shape(point.unwrap_or(&empty), color, None);
            let style = self.style(&inside);
            let _ = write!(
                out,
                "<chart:data-point{}/>",
                attr("chart:style-name", style)
            );
        }
        out + "</chart:series>"
    }
}
