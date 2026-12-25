//! A chart of an .ods file, which is a document of its own inside it, as
//! the chart part of an .xlsx file: what it shows and of which cells, its
//! titles, its legend, its axes and its colours.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Write;

use super::super::formula::number;
use super::super::model::{DECLARATION, text_value};
use super::super::xml::Node;
use super::formula::reference;
use super::looks::rgb;

/// More series than a chart shows. Each is written several times over.
const MAX_SERIES: usize = 4096;

struct Styles<'a>(HashMap<&'a str, &'a Node>);

impl<'a> Styles<'a> {
    fn get(&self, node: &Node, group: &str, name: &str) -> Option<&'a str> {
        let style = self.0.get(node.get("chart:style-name")?)?;
        style.child(group)?.get(name)
    }

    /// A setting of the chart itself.
    fn chart(&self, node: &Node, name: &str) -> Option<&'a str> {
        self.get(node, "style:chart-properties", name)
    }

    fn on(&self, node: &Node, name: &str) -> bool {
        self.chart(node, name) == Some("true")
    }

    fn value(&self, node: &Node, name: &str) -> Option<f64> {
        let value = self.chart(node, name)?.parse::<f64>().ok()?;
        value.is_finite().then_some(value)
    }

    fn color(&self, node: &Node, name: &str) -> Option<String> {
        let [r, g, b] = rgb(self.get(node, "style:graphic-properties", name)?)?;
        Some(format!(
            r#"<a:solidFill><a:srgbClr val="{r:02X}{g:02X}{b:02X}"/></a:solidFill>"#
        ))
    }

    /// The fill and the line, as `<c:spPr>`. With `line` the colour is
    /// the line's, as series of lines have it.
    fn shape(&self, node: &Node, line: bool) -> String {
        let get = |name| self.get(node, "style:graphic-properties", name);
        let mut out = String::new();
        if !line {
            match get("draw:fill") {
                Some("none") => out.push_str("<a:noFill/>"),
                _ => out += &self.color(node, "draw:fill-color").unwrap_or_default(),
            }
        }
        match get("draw:stroke") {
            Some("none") => out.push_str("<a:ln><a:noFill/></a:ln>"),
            _ => {
                if let Some(color) = self.color(node, "svg:stroke-color") {
                    let width = get("svg:stroke-width")
                        .and_then(super::looks::inches)
                        .filter(|w| *w > 0.)
                        .map(|w| format!(r#" w="{}""#, (w * 914_400.).round().min(20e6)))
                        .unwrap_or_default();
                    let _ = write!(out, "<a:ln{width}>{color}</a:ln>");
                }
            }
        }
        if out.is_empty() {
            return out;
        }
        format!("<c:spPr>{out}</c:spPr>")
    }
}

/// What kind of plot a series is in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Bar,
    Line,
    Area,
    Pie,
    Ring,
    Scatter,
    Bubble,
    Radar,
    FilledRadar,
}

fn kind(class: &str) -> Option<Kind> {
    Some(match class.trim_start_matches("chart:") {
        "bar" => Kind::Bar,
        "line" => Kind::Line,
        "area" => Kind::Area,
        "circle" => Kind::Pie,
        "ring" => Kind::Ring,
        "scatter" => Kind::Scatter,
        "bubble" => Kind::Bubble,
        "radar" => Kind::Radar,
        "filled-radar" => Kind::FilledRadar,
        _ => return None,
    })
}

/// Data the chart keeps itself, for one that is of no cells.
struct Table<'a>(Vec<Vec<&'a Node>>, Cell<usize>);

/// The most a chart's own data is written out as: each series may name all
/// of it again, and a file has room for thousands of series.
const MOST_LITERALS: usize = 32 << 20;

impl<'a> Table<'a> {
    fn read(chart: &'a Node) -> Self {
        fn rows<'a>(node: &'a Node, out: &mut Vec<Vec<&'a Node>>) {
            for child in node.nodes() {
                match child.tag.name.as_str() {
                    "table:table-row" => {
                        out.push(child.nodes().filter(|n| n.is("table:table-cell")).collect())
                    }
                    "table:table-rows" | "table:table-header-rows" => rows(child, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        if let Some(table) = chart.child("table:table") {
            rows(table, &mut out);
        }
        Self(out, Cell::new(0))
    }

    fn literal(&self, address: &str, text: bool) -> Option<String> {
        let [r1, r2, c1, c2] = super::rules::cells(address)?;
        if self.1.get() > MOST_LITERALS {
            return None;
        }
        let mut points = String::new();
        let mut count = 0;
        for row in r1..=r2.min(self.0.len() as u32) {
            for col in c1..=c2 {
                let Some(cell) = self
                    .0
                    .get(row as usize)
                    .and_then(|cells| cells.get(col as usize))
                else {
                    break;
                };
                let value = match cell.get("office:value") {
                    Some(value) if !text => value.to_owned(),
                    _ if text => cell.child("text:p").map(|p| p.text()).unwrap_or_default(),
                    _ => String::new(),
                };
                if !value.is_empty() {
                    let _ = write!(
                        points,
                        r#"<c:pt idx="{count}"><c:v>{}</c:v></c:pt>"#,
                        text_value(&value)
                    );
                }
                count += 1;
            }
        }
        self.1.set(self.1.get() + points.len());
        let tag = if text { "strLit" } else { "numLit" };
        Some(format!(
            r#"<c:{tag}><c:ptCount val="{count}"/>{points}</c:{tag}>"#
        ))
    }

    fn data(&self, address: &str, text: bool) -> Option<String> {
        if address.trim_start_matches('$').starts_with("local-table.") {
            return self.literal(address, text);
        }
        let mut parts = Vec::new();
        let mut quoted = false;
        for part in address.split(|c: char| {
            quoted ^= c == '\'';
            c == ' ' && !quoted
        }) {
            if !part.is_empty() {
                parts.push(absolute(&reference(part).ok()?));
            }
        }
        let formula = match parts.len() {
            0 => return None,
            1 => parts.pop()?,
            _ => format!("({})", parts.join(",")),
        };
        let tag = if text { "strRef" } else { "numRef" };
        Some(format!(
            "<c:{tag}><c:f>{}</c:f></c:{tag}>",
            text_value(&formula)
        ))
    }
}

/// The reference with `$` everywhere, as charts have theirs.
fn absolute(text: &str) -> String {
    let (sheet, cells) = match text.rsplit_once('!') {
        Some((sheet, cells)) => (format!("{sheet}!"), cells),
        None => (String::new(), text),
    };
    let cells: Vec<String> = cells
        .replace('$', "")
        .split(':')
        .map(|cell| {
            let digits = cell
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(cell.len());
            let (col, row) = cell.split_at(digits);
            let mut out = String::new();
            for part in [col, row] {
                if !part.is_empty() {
                    out.push('$');
                    out.push_str(part);
                }
            }
            out
        })
        .collect();
    sheet + &cells.join(":")
}

fn title(node: &Node, styles: &Styles<'_>) -> String {
    let lines: Vec<String> = node.all("text:p").map(Node::text).collect();
    let text = lines.join("\n");
    if text.trim().is_empty() {
        return String::new();
    }
    let get = |name| styles.get(node, "style:text-properties", name);
    let mut look = String::new();
    if let Some(size) = get("fo:font-size").and_then(super::looks::inches) {
        let _ = write!(look, r#" sz="{}""#, (size * 7200.).round().clamp(100., 4e5));
    }
    if let Some(weight) = get("fo:font-weight") {
        let _ = write!(look, r#" b="{}""#, u8::from(weight == "bold"));
    }
    if let Some(slant) = get("fo:font-style") {
        let _ = write!(look, r#" i="{}""#, u8::from(slant == "italic"));
    }
    let mut inner = String::new();
    if let Some([r, g, b]) = get("fo:color").and_then(rgb) {
        let _ = write!(
            inner,
            r#"<a:solidFill><a:srgbClr val="{r:02X}{g:02X}{b:02X}"/></a:solidFill>"#
        );
    }
    let body = if styles.value(node, "style:rotation-angle") == Some(90.) {
        r#"<a:bodyPr rot="-5400000" vert="horz"/>"#
    } else {
        "<a:bodyPr/>"
    };
    let paragraphs: String = text
        .split('\n')
        .map(|line| {
            format!(
                "<a:p><a:pPr><a:defRPr{look}>{inner}</a:defRPr></a:pPr><a:r><a:rPr{look}>{inner}</a:rPr><a:t>{}</a:t></a:r></a:p>",
                text_value(line)
            )
        })
        .collect();
    format!(
        r#"<c:title><c:tx><c:rich>{body}<a:lstStyle/>{paragraphs}</c:rich></c:tx><c:overlay val="0"/></c:title>"#
    )
}

/// The chart part for the chart in `whole`, the document's `content.xml`;
/// `None` for a chart Excel has no kind for.
pub(super) fn part(whole: &Node) -> Option<String> {
    let document = whole.child("office:document-content")?;
    let chart = document
        .child("office:body")?
        .child("office:chart")?
        .child("chart:chart")?;
    let styles = Styles(
        document
            .child("office:automatic-styles")
            .map(|s| {
                s.all("style:style")
                    .filter_map(|n| Some((n.get("style:name")?, n)))
                    .collect()
            })
            .unwrap_or_default(),
    );
    let table = Table::read(chart);
    let class = chart.get("chart:class").unwrap_or_default();
    let area = chart.child("chart:plot-area")?;
    let set = |name: &str| styles.on(area, name) || styles.on(chart, name);
    let value = |node: &Node, name: &str| {
        styles
            .value(node, name)
            .or_else(|| styles.value(area, name))
            .or_else(|| styles.value(chart, name))
    };
    let axis = |name: &str| {
        area.all("chart:axis")
            .find(|a| a.get("chart:name") == Some(name))
    };
    let first = |dimension: &str| {
        area.all("chart:axis")
            .find(|a| a.get("chart:dimension") == Some(dimension))
    };
    let (x, y) = (
        axis("primary-x").or_else(|| first("x")),
        axis("primary-y").or_else(|| first("y")),
    );
    let categories = area
        .all("chart:axis")
        .find_map(|a| a.child("chart:categories"))
        .and_then(|c| c.get("table:cell-range-address"))
        .and_then(|address| table.data(address, true));

    // The series that are drawn one way, against one pair of axes, are a
    // plot in Excel.
    let mut plots: Vec<((Kind, bool), String)> = Vec::new();
    let mut x_values: Option<String> = None;
    let mut written = 0;
    for (i, series) in area.all("chart:series").take(MAX_SERIES).enumerate() {
        // The categories are said again in each series.
        if written > MOST_LITERALS {
            break;
        }
        let kind = kind(series.get("chart:class").unwrap_or(class)).or_else(|| kind(class))?;
        let second = series.get("chart:attached-axis") == Some("secondary-y");
        let mut out = format!(r#"<c:ser><c:idx val="{i}"/><c:order val="{i}"/>"#);
        if let Some(name) = series
            .get("chart:label-cell-address")
            .and_then(|address| table.data(address, true))
        {
            // What a chart keeps itself is no series' name in Excel.
            if name.starts_with("<c:strRef>") {
                let _ = write!(out, "<c:tx>{name}</c:tx>");
            } else if let Some((_, rest)) = name.split_once("<c:v>")
                && let Some((text, _)) = rest.split_once("</c:v>")
            {
                let _ = write!(out, "<c:tx><c:v>{text}</c:v></c:tx>");
            }
        }
        let lines = matches!(kind, Kind::Line | Kind::Scatter | Kind::Radar);
        out += &styles.shape(series, lines);
        if matches!(kind, Kind::Bar | Kind::Bubble) {
            out += r#"<c:invertIfNegative val="0"/>"#;
        }
        if lines {
            let symbol = styles
                .chart(series, "chart:symbol-type")
                .or_else(|| styles.chart(area, "chart:symbol-type"))
                .or_else(|| styles.chart(chart, "chart:symbol-type"));
            if symbol.is_none_or(|s| s == "none") {
                out += r#"<c:marker><c:symbol val="none"/></c:marker>"#;
            }
        } else {
            let mut at = 0u32;
            for point in series.all("chart:data-point") {
                let shape = styles.shape(point, false);
                let count = point.tag.count("chart:repeated");
                // One colour for many points is the series'.
                if !shape.is_empty() && count <= 64 {
                    for idx in at..at.saturating_add(count) {
                        let _ = write!(
                            out,
                            r#"<c:dPt><c:idx val="{idx}"/><c:bubble3D val="0"/>{shape}</c:dPt>"#
                        );
                    }
                }
                at = at.saturating_add(count);
                if out.len() > 1 << 20 {
                    break;
                }
            }
        }
        out += &labels(series, area, &styles);
        let values = series
            .get("chart:values-cell-range-address")
            .and_then(|address| table.data(address, false));
        let domains: Vec<String> = series
            .all("chart:domain")
            .filter_map(|d| table.data(d.get("table:cell-range-address")?, false))
            // No kind of chart has more than two beside its values.
            .take(2)
            .collect();
        match kind {
            Kind::Scatter | Kind::Bubble => {
                let mut domains = domains.into_iter();
                let mut values = values;
                if kind == Kind::Bubble {
                    // Its own cells are the sizes; the two others are how
                    // high and how far along.
                    let size = values.take();
                    values = domains.next();
                    x_values = domains.next().or(x_values);
                    push(&mut out, "xVal", x_values.as_ref());
                    push(&mut out, "yVal", values.as_ref());
                    push(&mut out, "bubbleSize", size.as_ref());
                } else {
                    // The first series' are those of all that have none.
                    x_values = domains.next().or(x_values).or_else(|| categories.clone());
                    push(&mut out, "xVal", x_values.as_ref());
                    push(&mut out, "yVal", values.as_ref());
                    let smooth = styles
                        .chart(area, "chart:interpolation")
                        .is_some_and(|i| i != "none");
                    let _ = write!(out, r#"<c:smooth val="{}"/>"#, u8::from(smooth));
                }
            }
            _ => {
                push(&mut out, "cat", categories.as_ref());
                push(&mut out, "val", values.as_ref());
                if kind == Kind::Line {
                    out += r#"<c:smooth val="0"/>"#;
                }
            }
        }
        out += "</c:ser>";
        written += out.len();
        match plots.iter_mut().find(|(k, _)| *k == (kind, second)) {
            Some((_, list)) => list.push_str(&out),
            None => plots.push(((kind, second), out)),
        }
    }
    if plots.is_empty() {
        return None;
    }

    let percent = set("chart:percentage");
    let stacked = percent || set("chart:stacked");
    let grouping = if percent {
        "percentStacked"
    } else if stacked {
        "stacked"
    } else {
        "standard"
    };
    // `vertical` is how the first axis goes.
    let across = set("chart:vertical");
    let mut body = String::new();
    let mut second_axes = false;
    // A plot against the second axes cannot be the first.
    if plots.iter().all(|((_, second), _)| *second) {
        for ((_, second), _) in &mut plots {
            *second = false;
        }
    }
    let main = plots[0].0.0;
    for ((kind, second), series) in &plots {
        second_axes |= *second;
        let axes = if *second {
            r#"<c:axId val="3"/><c:axId val="4"/>"#
        } else {
            r#"<c:axId val="1"/><c:axId val="2"/>"#
        };
        let markers = u8::from(!series.contains(r#"<c:symbol val="none"/>"#));
        body += &match kind {
            Kind::Bar => {
                let y = if *second {
                    axis("secondary-y").or(y)
                } else {
                    y
                };
                let gap = y
                    .and_then(|y| value(y, "chart:gap-width"))
                    .unwrap_or(100.)
                    .clamp(0., 500.);
                let overlap = y
                    .and_then(|y| value(y, "chart:overlap"))
                    .unwrap_or(0.)
                    .clamp(-100., 100.);
                let overlap = if stacked { 100. } else { overlap };
                format!(
                    r#"<c:barChart><c:barDir val="{}"/><c:grouping val="{}"/><c:varyColors val="0"/>{series}<c:gapWidth val="{}"/><c:overlap val="{}"/>{axes}</c:barChart>"#,
                    if across { "bar" } else { "col" },
                    if stacked { grouping } else { "clustered" },
                    gap.round(),
                    overlap.round()
                )
            }
            Kind::Line => format!(
                r#"<c:lineChart><c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}<c:marker val="{markers}"/>{axes}</c:lineChart>"#
            ),
            Kind::Area => format!(
                r#"<c:areaChart><c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}{axes}</c:areaChart>"#
            ),
            Kind::Pie => format!(
                r#"<c:pieChart><c:varyColors val="1"/>{series}<c:firstSliceAng val="{}"/></c:pieChart>"#,
                pie_start(area, &styles)
            ),
            Kind::Ring => format!(
                r#"<c:doughnutChart><c:varyColors val="1"/>{series}<c:firstSliceAng val="{}"/><c:holeSize val="50"/></c:doughnutChart>"#,
                pie_start(area, &styles)
            ),
            Kind::Scatter => format!(
                r#"<c:scatterChart><c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{series}{axes}</c:scatterChart>"#
            ),
            Kind::Bubble => format!(
                r#"<c:bubbleChart><c:varyColors val="0"/>{series}<c:bubbleScale val="100"/><c:showNegBubbles val="0"/>{axes}</c:bubbleChart>"#
            ),
            Kind::Radar | Kind::FilledRadar => format!(
                r#"<c:radarChart><c:radarStyle val="{}"/><c:varyColors val="0"/>{series}{axes}</c:radarChart>"#,
                if *kind == Kind::FilledRadar {
                    "filled"
                } else {
                    "marker"
                }
            ),
        };
    }
    if !matches!(main, Kind::Pie | Kind::Ring) {
        let values = matches!(main, Kind::Scatter | Kind::Bubble);
        let (low, side) = if across && main == Kind::Bar {
            ("l", "b")
        } else {
            ("b", "l")
        };
        body += &axis_xml(x, &styles, values, (1, 2), low, false);
        body += &axis_xml(y, &styles, true, (2, 1), side, false);
        if second_axes {
            let side = if side == "l" { "r" } else { "t" };
            // The second axis along the bottom is there and not shown.
            body += &axis_xml(None, &styles, values, (3, 4), low, true);
            body += &axis_xml(axis("secondary-y"), &styles, true, (4, 3), side, true);
        }
    }
    if let Some(wall) = area.child("chart:wall") {
        body += &styles.shape(wall, false);
    }
    let heading = chart
        .child("chart:title")
        .map(|t| title(t, &styles))
        .unwrap_or_default();
    let legend = chart
        .child("chart:legend")
        .map(|legend| {
            let place = match legend.get("chart:legend-position") {
                Some("start") => "l",
                Some("top") => "t",
                Some("bottom") => "b",
                Some("top-end") => "tr",
                _ => "r",
            };
            format!(r#"<c:legend><c:legendPos val="{place}"/><c:overlay val="0"/></c:legend>"#)
        })
        .unwrap_or_default();
    let blanks = match styles
        .chart(area, "chart:treat-empty-cells")
        .or_else(|| styles.chart(chart, "chart:treat-empty-cells"))
    {
        Some("use-zero") => "zero",
        Some("ignore") => "span",
        _ => "gap",
    };
    Some(format!(
        r#"{DECLARATION}<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:roundedCorners val="0"/><c:chart>{heading}<c:autoTitleDeleted val="{}"/><c:plotArea><c:layout/>{body}</c:plotArea>{legend}<c:plotVisOnly val="{}"/><c:dispBlanksAs val="{blanks}"/></c:chart>{}</c:chartSpace>"#,
        u8::from(heading.is_empty()),
        u8::from(!set("chart:include-hidden-cells")),
        styles.shape(chart, false),
    ))
}

fn push(out: &mut String, tag: &str, data: Option<&String>) {
    if let Some(data) = data {
        let _ = write!(out, "<c:{tag}>{data}</c:{tag}>");
    }
}

/// Where the first slice starts: Excel counts from the top the way a clock
/// goes, OpenDocument from the right the other way.
fn pie_start(area: &Node, styles: &Styles<'_>) -> f64 {
    let angle = styles.value(area, "chart:angle-offset").unwrap_or(90.);
    (90. - angle).rem_euclid(360.).round() % 360.
}

fn labels(series: &Node, area: &Node, styles: &Styles<'_>) -> String {
    let get = |name| {
        styles
            .chart(series, name)
            .or_else(|| styles.chart(area, name))
    };
    let shown = get("chart:data-label-number").unwrap_or("none");
    let value = matches!(shown, "value" | "value-and-percentage");
    let percent = matches!(shown, "percentage" | "value-and-percentage");
    let text = get("chart:data-label-text") == Some("true");
    let name = get("chart:data-label-series") == Some("true");
    if !(value || percent || text || name) {
        return String::new();
    }
    let mut out = String::from("<c:dLbls>");
    for (tag, on) in [
        ("showLegendKey", false),
        ("showVal", value),
        ("showCatName", text),
        ("showSerName", name),
        ("showPercent", percent),
        ("showBubbleSize", false),
    ] {
        let _ = write!(out, r#"<c:{tag} val="{}"/>"#, u8::from(on));
    }
    out + "</c:dLbls>"
}

/// An axis and the one it crosses, by their numbers.
fn axis_xml(
    node: Option<&Node>,
    styles: &Styles<'_>,
    values: bool,
    (own, other): (u8, u8),
    place: &str,
    second: bool,
) -> String {
    let none = Node::default();
    let axis = node.unwrap_or(&none);
    let on = |name: &str, usual: bool| styles.chart(axis, name).map_or(usual, |v| v == "true");
    let mut out = format!(r#"<c:axId val="{own}"/><c:scaling>"#);
    if on("chart:logarithmic", false) {
        out += r#"<c:logBase val="10"/>"#;
    }
    let _ = write!(
        out,
        r#"<c:orientation val="{}"/>"#,
        if on("chart:reverse-direction", false) {
            "maxMin"
        } else {
            "minMax"
        }
    );
    if values {
        for (tag, name) in [("max", "chart:maximum"), ("min", "chart:minimum")] {
            if let Some(value) = styles.value(axis, name) {
                let _ = write!(out, r#"<c:{tag} val="{}"/>"#, number(value));
            }
        }
    }
    let shown = node.is_some() && on("chart:visible", true);
    let _ = write!(
        out,
        r#"</c:scaling><c:delete val="{}"/><c:axPos val="{place}"/>"#,
        u8::from(!shown)
    );
    for (class, tag) in [("major", "majorGridlines"), ("minor", "minorGridlines")] {
        let grid = axis
            .all("chart:grid")
            .find(|g| g.get("chart:class").unwrap_or("major") == class);
        if let Some(grid) = grid {
            let _ = write!(out, "<c:{tag}>{}</c:{tag}>", styles.shape(grid, true));
        }
    }
    if let Some(text) = axis.child("chart:title") {
        out += &title(text, styles);
    }
    let marks = |inner: &str, outer: &str, usual: bool| match (on(inner, false), on(outer, usual)) {
        (true, true) => "cross",
        (true, false) => "in",
        (false, true) => "out",
        (false, false) => "none",
    };
    let _ = write!(
        out,
        r#"<c:numFmt formatCode="General" sourceLinked="1"/><c:majorTickMark val="{}"/><c:minorTickMark val="{}"/><c:tickLblPos val="{}"/>{}<c:crossAx val="{other}"/><c:crosses val="{}"/>"#,
        marks(
            "chart:tick-marks-major-inner",
            "chart:tick-marks-major-outer",
            true
        ),
        marks(
            "chart:tick-marks-minor-inner",
            "chart:tick-marks-minor-outer",
            false
        ),
        if !on("chart:display-label", true) {
            "none"
        } else {
            match styles.chart(axis, "chart:axis-label-position") {
                Some("outside-start") => "low",
                Some("outside-end") => "high",
                _ => "nextTo",
            }
        },
        styles.shape(axis, true),
        if second && values { "max" } else { "autoZero" },
    );
    if values {
        if let Some(step) = styles
            .value(axis, "chart:interval-major")
            .filter(|s| *s > 0.)
        {
            let _ = write!(out, r#"<c:majorUnit val="{}"/>"#, number(step));
        }
        return format!("<c:valAx>{out}</c:valAx>");
    }
    format!("<c:catAx>{out}<c:auto val=\"1\"/></c:catAx>")
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn read(chart: &str) -> Option<String> {
        let xml = format!(
            r##"<office:document-content><office:automatic-styles><style:style style:name="s" style:family="chart"><style:chart-properties chart:vertical="true" chart:stacked="true"/><style:graphic-properties draw:fill-color="#156082" draw:stroke="none"/></style:style></office:automatic-styles><office:body><office:chart>{chart}</office:chart></office:body></office:document-content>"##
        );
        part(&Pull::new(xml.as_bytes()).all())
    }

    #[test]
    fn a_chart_of_cells_is_a_chart_part() {
        let xml = read(
            r#"<chart:chart chart:class="chart:bar" chart:style-name="s"><chart:title><text:p>Bars &amp; more</text:p></chart:title><chart:legend chart:legend-position="bottom"/><chart:plot-area><chart:axis chart:dimension="x" chart:name="primary-x"><chart:categories table:cell-range-address="'a b'.A1:'a b'.A5"/></chart:axis><chart:axis chart:dimension="y" chart:name="primary-y"><chart:grid chart:class="major"/></chart:axis><chart:series chart:values-cell-range-address="Data.$B$1:.$B$5" chart:label-cell-address="Data.B1" chart:style-name="s"/></chart:plot-area></chart:chart>"#,
        )
        .unwrap();
        for part in [
            r#"<c:barDir val="bar"/><c:grouping val="stacked"/>"#,
            "<c:tx><c:strRef><c:f>Data!$B$1</c:f></c:strRef></c:tx>",
            "<c:cat><c:strRef><c:f>&apos;a b&apos;!$A$1:$A$5</c:f></c:strRef></c:cat>",
            "<c:val><c:numRef><c:f>Data!$B$1:$B$5</c:f></c:numRef></c:val>",
            r#"<a:srgbClr val="156082"/>"#,
            "Bars &amp; more",
            r#"<c:legendPos val="b"/>"#,
            r#"<c:majorGridlines></c:majorGridlines>"#,
        ] {
            assert!(xml.contains(part), "{part} in {xml}");
        }
        assert!(crate::charts::read(&xml, [0; 6]).is_some());
    }

    #[test]
    fn a_chart_with_its_own_data_keeps_it() {
        let xml = read(
            r#"<chart:chart chart:class="chart:circle"><chart:plot-area><chart:axis chart:dimension="x"><chart:categories table:cell-range-address="local-table.$A$2:.$A$3"/></chart:axis><chart:series chart:values-cell-range-address="local-table.$B$2:.$B$3" chart:label-cell-address="local-table.$B$1"/></chart:plot-area><table:table table:name="local-table"><table:table-header-rows><table:table-row><table:table-cell/><table:table-cell><text:p>Name</text:p></table:table-cell></table:table-row></table:table-header-rows><table:table-rows><table:table-row><table:table-cell><text:p>a</text:p></table:table-cell><table:table-cell office:value="3"/></table:table-row><table:table-row><table:table-cell><text:p>b</text:p></table:table-cell><table:table-cell office:value="4"/></table:table-row></table:table-rows></table:table></chart:chart>"#,
        )
        .unwrap();
        assert!(xml.contains("<c:tx><c:v>Name</c:v></c:tx>"), "{xml}");
        assert!(
            xml.contains(
                r#"<c:val><c:numLit><c:ptCount val="2"/><c:pt idx="0"><c:v>3</c:v></c:pt>"#
            ),
            "{xml}"
        );
    }

    #[test]
    fn charts_excel_has_no_kind_for_are_none() {
        assert_eq!(
            read(
                r#"<chart:chart chart:class="chart:gantt"><chart:plot-area><chart:series/></chart:plot-area></chart:chart>"#
            ),
            None
        );
        assert_eq!(read("<chart:chart/>"), None);
        assert_eq!(read(""), None);
    }
}
