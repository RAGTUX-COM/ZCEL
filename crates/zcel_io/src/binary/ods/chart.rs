//! A chart of an .ods file, which is a document of its own inside it, as
//! the chart part of an .xlsx file: what it shows and of which cells, its
//! titles, its legend, its axes and how all of it looks.

use std::cell::Cell;
use std::f64::consts::PI;
use std::fmt::Write;

use super::super::formula::number;
use super::super::model::{DECLARATION, text_value};
use super::super::source::Lost;
use super::super::xml::Node;
use super::formula::reference;
use super::looks::inches;
use super::write::chart::{NORMAL, UP, perspective, plane};

mod look;
mod series;

pub(super) use look::relations;
use look::{Of, Styles, words};

/// More series than a chart shows. Each is written several times over.
const MAX_SERIES: usize = 4096;

const MORE: &str = "some of what charts show";
const LOOKS: &str = "some details of how charts look";

/// Which program wrote a file: not all mean the same by all that is said.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum By {
    Excel,
    Zcel,
    Other,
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
    Stock,
    Surface,
}

impl Kind {
    /// Whether its series are lines.
    fn is_lined(self) -> bool {
        matches!(self, Self::Line | Self::Scatter | Self::Radar | Self::Stock)
    }

    fn is_round(self) -> bool {
        matches!(self, Self::Pie | Self::Ring)
    }

    /// Whether it can be shown with depth.
    fn is_solid(self) -> bool {
        matches!(
            self,
            Self::Bar | Self::Line | Self::Area | Self::Pie | Self::Surface
        )
    }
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
        "stock" => Kind::Stock,
        "surface" => Kind::Surface,
        _ => return None,
    })
}

/// Where the values of a plot are said to be across its other axis when
/// nothing is said: `plot` is the name of its element.
pub(super) fn crosses_between(plot: &str) -> &'static str {
    match plot {
        "areaChart" | "area3DChart" | "surfaceChart" | "surface3DChart" | "scatterChart"
        | "bubbleChart" => "midCat",
        _ => "between",
    }
}

/// How the series of a plot are laid upon each other.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Heap {
    None,
    Stacked,
    Percent,
}

impl Heap {
    fn name(self) -> &'static str {
        match self {
            Self::None => "standard",
            Self::Stacked => "stacked",
            Self::Percent => "percentStacked",
        }
    }
}

/// Series that are drawn one way, against one pair of axes.
struct Plot {
    kind: Kind,
    second: bool,
    heap: Heap,
    series: String,
    /// How many series it has.
    count: usize,
    /// Whether points are marked, as the plot says it.
    marked: bool,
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
                    _ if text => cell.child("text:p").map(words).unwrap_or_default(),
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
        let formula = self.formula(address)?;
        let tag = if text { "strRef" } else { "numRef" };
        Some(format!(
            "<c:{tag}><c:f>{}</c:f></c:{tag}>",
            text_value(&formula)
        ))
    }

    /// The formula of the cells at `address`; `None` for the chart's own.
    fn formula(&self, address: &str) -> Option<String> {
        if address.trim_start_matches('$').starts_with("local-table.") {
            return None;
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
        match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ => Some(format!("({})", parts.join(","))),
        }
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

/// The chart part for the chart in `whole`, the document's `content.xml`;
/// `None` for a chart Excel has no kind for. `named` is the document's
/// `styles.xml`, `by` the program that wrote it, and `image` gives the
/// picture of a name in its folder an id.
pub(super) fn part(
    whole: &Node,
    named: Option<&Node>,
    by: By,
    image: &mut dyn FnMut(&str) -> Option<String>,
    lost: &mut Lost,
) -> Option<String> {
    let document = whole.child("office:document-content")?;
    let chart = document
        .child("office:body")?
        .child("office:chart")?
        .child("chart:chart")?;
    let styles = Styles::new(document, named, image, lost);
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
    let length = |name: &str| chart.get(name).and_then(inches).unwrap_or(0.);
    let size = (length("svg:width"), length("svg:height"));
    let axis = |name: &str| {
        area.all("chart:axis")
            // Excel has a capital in one of them.
            .find(|a| {
                let own = a.get("chart:name");
                own.is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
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
    for (tag, what) in [
        ("chart:subtitle", "subtitles and footers of charts"),
        ("chart:footer", "subtitles and footers of charts"),
        ("loext:data-table", "data tables of charts"),
        ("table:shapes", "shapes in charts"),
    ] {
        if chart.child(tag).is_some() {
            styles.lose(what);
        }
    }

    // The series that are drawn one way, against one pair of axes, are a
    // plot in Excel.
    let mut plots: Vec<Plot> = Vec::new();
    let mut x_values: Option<String> = None;
    let mut written = 0;
    let all: Vec<&Node> = area.all("chart:series").take(MAX_SERIES).collect();
    let own_kind = |series: &Node| match series.get("chart:class") {
        Some(own) => kind(own).or_else(|| {
            styles.lose(MORE);
            kind(class)
        }),
        None => kind(class),
    };
    let mut list = Vec::new();
    for series in all {
        list.push((series, own_kind(series)?));
    }
    // Of prices the highest comes first in Excel, but for the opening.
    let prices: Vec<usize> = (0..list.len())
        .filter(|i| list[*i].1 == Kind::Stock)
        .collect();
    // Excel has no class for one that is filled.
    let filled = |(series, kind): &(&Node, Kind)| {
        let (fill, line) = styles.painted(series);
        *kind != Kind::Radar || fill && !(line && by == By::Other)
    };
    if list.iter().all(filled) {
        for (_, kind) in &mut list {
            if *kind == Kind::Radar {
                *kind = Kind::FilledRadar;
            }
        }
    }
    let candles = set("chart:japanese-candle-stick");
    match prices[..] {
        [low, high, _] => list.swap(low, high),
        [_, low, high, _] => list.swap(low, high),
        // Excel has no others.
        _ => {
            for at in prices {
                list[at].1 = Kind::Line;
            }
        }
    }
    let solid =
        set("chart:three-dimensional") && list.iter().all(|(_, k)| *k == list[0].1 && k.is_solid());
    let across = set("chart:vertical");
    let heap = |series: &Node, kind: Kind| {
        let set = |name: &str| match styles.chart(series, name) {
            Some(own) => own == "true",
            None => set(name),
        };
        match kind {
            Kind::Bar | Kind::Line | Kind::Area if set("chart:percentage") => Heap::Percent,
            Kind::Bar | Kind::Line | Kind::Area if set("chart:stacked") => Heap::Stacked,
            _ => Heap::None,
        }
    };
    // Of areas that hide each other the first is in front here, and in
    // Excel the last.
    if !solid {
        for second in [false, true] {
            let areas: Vec<usize> = (0..list.len())
                .filter(|i| {
                    let (series, kind) = list[*i];
                    kind == Kind::Area
                        && is_second(series) == second
                        && heap(series, kind) == Heap::None
                })
                .collect();
            for i in 0..areas.len() / 2 {
                list.swap(areas[i], areas[areas.len() - 1 - i]);
            }
        }
    }
    for (i, (series, kind)) in list.iter().enumerate() {
        let kind = *kind;
        // The categories are said again in each series.
        if written > MOST_LITERALS {
            styles.lose("some charts");
            break;
        }
        let second = is_second(series);
        let heap = heap(series, kind);
        let context = series::Context {
            chart,
            area,
            styles: &styles,
            table: &table,
            kind,
            solid,
            heaped: heap != Heap::None,
            size,
        };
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
        let marked = context.write(series, &mut out, MOST_LITERALS.saturating_sub(written));
        let values = series
            .get("chart:values-cell-range-address")
            .and_then(|address| table.data(address, false));
        let domains: Vec<String> = series
            .all("chart:domain")
            .filter_map(|d| table.data(d.get("table:cell-range-address")?, false))
            // No kind of chart has more than two beside its values.
            .take(2)
            .collect();
        let smooth = || {
            let way = |node| styles.chart(node, "chart:interpolation");
            // Excel says it of the area where any series is, and means those
            // that say it themselves.
            let all = way(area).filter(|_| by == By::Other);
            u8::from(styles.smooth(way(series).or(all)))
        };
        match kind {
            Kind::Scatter | Kind::Bubble => {
                let mut domains = domains.into_iter();
                let mut values = values;
                if kind == Kind::Bubble {
                    // Its own cells are the sizes; the two others are how
                    // high and how far along, which Excel has the other way
                    // round, and so do the files zcel writes.
                    let size = values.take();
                    let mut both = [domains.next(), domains.next()];
                    if by != By::Other && both[1].is_some() {
                        both.reverse();
                    }
                    let [high, along] = both;
                    values = high;
                    x_values = along.or(x_values);
                    push(&mut out, "xVal", x_values.as_ref());
                    push(&mut out, "yVal", values.as_ref());
                    push(&mut out, "bubbleSize", size.as_ref());
                } else {
                    // The first series' are those of all that have none.
                    x_values = domains.next().or(x_values).or_else(|| categories.clone());
                    push(&mut out, "xVal", x_values.as_ref());
                    push(&mut out, "yVal", values.as_ref());
                    let _ = write!(out, r#"<c:smooth val="{}"/>"#, smooth());
                }
            }
            _ => {
                push(&mut out, "cat", categories.as_ref());
                push(&mut out, "val", values.as_ref());
                if matches!(kind, Kind::Line | Kind::Stock) && !solid {
                    let _ = write!(out, r#"<c:smooth val="{}"/>"#, smooth());
                }
            }
        }
        out += "</c:ser>";
        written += out.len();
        let same = |p: &&mut Plot| (p.kind, p.second, p.heap) == (kind, second, heap);
        match plots.iter_mut().find(same) {
            Some(plot) => {
                plot.series += &out;
                plot.count += 1;
                plot.marked |= marked;
            }
            None => plots.push(Plot {
                kind,
                second,
                heap,
                series: out,
                count: 1,
                marked,
            }),
        }
    }
    if plots.is_empty() {
        return None;
    }
    // Excel lays all series of a plot out alike, and has one plot of a
    // kind on each pair of axes.
    let mut body = String::new();
    let mut second_axes = false;
    // A plot against the second axes cannot be the first.
    if plots.iter().all(|p| p.second) {
        for plot in &mut plots {
            plot.second = false;
        }
    }
    plots.sort_by_key(|p| p.second);
    let main = plots[0].kind;
    let deep = solid && set("chart:deep");
    let in_depth = match main {
        Kind::Line | Kind::Surface => solid,
        Kind::Bar | Kind::Area => deep && plots[0].heap == Heap::None,
        _ => false,
    };
    let mut lines = between(area, &styles, candles);
    let turned = View::of(area, &styles, main, by);
    // The names of the plots against each pair of axes.
    let mut names: [Vec<&str>; 2] = Default::default();
    for plot in &plots {
        let Plot {
            kind,
            second,
            heap,
            series,
            ..
        } = plot;
        second_axes |= *second;
        let axes = match (*second, solid) {
            (true, _) => r#"<c:axId val="3"/><c:axId val="4"/>"#,
            (false, false) => r#"<c:axId val="1"/><c:axId val="2"/>"#,
            (false, true) if in_depth => r#"<c:axId val="1"/><c:axId val="2"/><c:axId val="5"/>"#,
            (false, true) => r#"<c:axId val="1"/><c:axId val="2"/><c:axId val="0"/>"#,
        };
        let grouping = heap.name();
        let gap_depth = r#"<c:gapDepth val="150"/>"#;
        let (name, inside) = match kind {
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
                let overlap = y.and_then(|y| value(y, "chart:overlap"));
                let overlap = match (heap, by) {
                    (Heap::None, _) => overlap.unwrap_or(0.),
                    // Others lay the bars upon each other whatever it says.
                    (_, By::Other) => 100.,
                    _ => overlap.unwrap_or(100.),
                };
                let overlap = overlap.clamp(-100., 100.);
                let grouping = match heap {
                    Heap::None if !in_depth => "clustered",
                    _ => grouping,
                };
                let head = format!(
                    r#"<c:barDir val="{}"/><c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}<c:gapWidth val="{}"/>"#,
                    if across { "bar" } else { "col" },
                    gap.round(),
                );
                if solid {
                    let form = match styles
                        .chart(area, "chart:solid-type")
                        .or_else(|| styles.chart(chart, "chart:solid-type"))
                    {
                        Some("cylinder") => "cylinder",
                        Some("cone") => "cone",
                        Some("pyramid") => "pyramid",
                        _ => "box",
                    };
                    (
                        "bar3DChart",
                        format!(r#"{head}{gap_depth}<c:shape val="{form}"/>{axes}"#),
                    )
                } else {
                    let joined = if styles.on(area, "chart:connect-bars") && *heap != Heap::None {
                        "<c:serLines/>"
                    } else {
                        ""
                    };
                    (
                        "barChart",
                        format!(
                            r#"{head}<c:overlap val="{}"/>{joined}{axes}"#,
                            overlap.round()
                        ),
                    )
                }
            }
            Kind::Line if solid => (
                "line3DChart",
                format!(
                    r#"<c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}{gap_depth}{axes}"#
                ),
            ),
            Kind::Line => (
                "lineChart",
                format!(
                    r#"<c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}{}<c:marker val="{}"/>{axes}"#,
                    std::mem::take(&mut lines),
                    u8::from(plot.marked)
                ),
            ),
            Kind::Stock => (
                "stockChart",
                format!("{series}{}{axes}", std::mem::take(&mut lines)),
            ),
            Kind::Area => (
                if solid { "area3DChart" } else { "areaChart" },
                format!(
                    r#"<c:grouping val="{grouping}"/><c:varyColors val="0"/>{series}{}{axes}"#,
                    if solid { gap_depth } else { "" }
                ),
            ),
            Kind::Pie if solid => ("pie3DChart", format!(r#"<c:varyColors val="1"/>{series}"#)),
            Kind::Pie => {
                let on = |name: &str| chart.get(name) == Some("true");
                let (bar, pie) = (on("loext:sub-bar"), on("loext:sub-pie"));
                if bar || pie {
                    (
                        "ofPieChart",
                        format!(
                            r#"<c:ofPieType val="{}"/><c:varyColors val="1"/>{series}<c:gapWidth val="100"/><c:secondPieSize val="75"/><c:serLines/>"#,
                            if bar { "bar" } else { "pie" }
                        ),
                    )
                } else {
                    (
                        "pieChart",
                        format!(
                            r#"<c:varyColors val="1"/>{series}<c:firstSliceAng val="{}"/>"#,
                            pie_start(area, &styles, by).unwrap_or(0.)
                        ),
                    )
                }
            }
            Kind::Ring => (
                "doughnutChart",
                format!(
                    r#"<c:varyColors val="1"/>{series}<c:firstSliceAng val="{}"/><c:holeSize val="{}"/>"#,
                    pie_start(area, &styles, by).unwrap_or(0.),
                    value(area, "chart:hole-size")
                        .unwrap_or(50.)
                        .clamp(10., 90.)
                        .round()
                ),
            ),
            Kind::Scatter => (
                "scatterChart",
                format!(
                    r#"<c:scatterStyle val="lineMarker"/><c:varyColors val="0"/>{series}{axes}"#
                ),
            ),
            Kind::Bubble => (
                "bubbleChart",
                format!(
                    r#"<c:varyColors val="0"/>{series}<c:bubbleScale val="100"/><c:showNegBubbles val="0"/>{axes}"#
                ),
            ),
            Kind::Radar | Kind::FilledRadar => (
                "radarChart",
                format!(
                    r#"<c:radarStyle val="{}"/><c:varyColors val="0"/>{series}{axes}"#,
                    match kind {
                        Kind::FilledRadar => "filled",
                        _ if plot.marked => "marker",
                        _ => "standard",
                    }
                ),
            ),
            Kind::Surface => {
                // Seen from right above, or a chart that is not turned.
                let flat = !solid || turned.tip >= 90.;
                (
                    if flat {
                        "surfaceChart"
                    } else {
                        "surface3DChart"
                    },
                    format!(
                        r#"<c:wireframe val="0"/>{series}<c:axId val="1"/><c:axId val="2"/><c:axId val="5"/>"#
                    ),
                )
            }
        };
        names[usize::from(*second)].push(name);
        let _ = write!(body, "<c:{name}>{inside}</c:{name}>");
    }
    let cells = |address: &str| table.formula(address);
    if !main.is_round() {
        let values = matches!(main, Kind::Scatter | Kind::Bubble);
        let (low, side) = if across && main == Kind::Bar {
            ("l", "b")
        } else {
            ("b", "l")
        };
        let crossed = |names: &[&str]| {
            let all = names.iter().all(|n| crosses_between(n) == "midCat");
            if all { "midCat" } else { "between" }
        };
        let axes = Axes {
            styles: &styles,
            size,
            cells: &cells,
            by,
        };
        let between = crossed(&names[0]);
        body += &axes.write(x, values.then_some("midCat"), (1, 2), low, false);
        body += &axes.write(y, Some(between), (2, 1), side, false);
        if second_axes {
            let (far, top) = if side == "l" { ("r", "t") } else { ("t", "r") };
            let between = crossed(&names[1]);
            // The second axis along the bottom is mostly there and not
            // shown.
            let along = axis("secondary-x");
            let shown = along.is_some_and(|a| styles.chart(a, "chart:visible") != Some("false"));
            let place = if shown { top } else { low };
            body += &axes.write(along, values.then_some("midCat"), (3, 4), place, true);
            body += &axes.write(axis("secondary-y"), Some(between), (4, 3), far, true);
        }
        if in_depth || main == Kind::Surface {
            body += &axes.depth(axis("primary-z").or_else(|| first("z")));
        }
    }
    let mut view = String::new();
    if solid || main == Kind::Surface {
        view = turned.xml(solid);
        for (tag, name) in [
            ("floor", "chart:floor"),
            ("sideWall", "chart:wall"),
            ("backWall", "chart:wall"),
        ] {
            let shape = area.child(name).map(|w| styles.shape(w, Of::Shape));
            let _ = write!(
                view,
                r#"<c:{tag}><c:thickness val="0"/>{}</c:{tag}>"#,
                shape.unwrap_or_default()
            );
        }
    } else if let Some(wall) = area.child("chart:wall") {
        body += &styles.shape(wall, Of::Shape);
    }
    let heading = chart
        .child("chart:title")
        .map(|t| styles.title(t, size, &cells))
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
            let over = u8::from(legend.get("loext:overlay") == Some("true"));
            format!(
                r#"<c:legend><c:legendPos val="{place}"/>{}<c:overlay val="{over}"/>{}{}</c:legend>"#,
                styles.place(legend, size, None, true),
                styles.shape(legend, Of::Shape),
                styles.text(legend)
            )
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
    let inner = area.child("chart:coordinate-region");
    let layout = styles.place(area, size, inner, true);
    let layout = if layout.contains("<c:w ") {
        layout
    } else {
        "<c:layout/>".into()
    };
    Some(format!(
        r#"{DECLARATION}<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:roundedCorners val="0"/><c:chart>{heading}<c:autoTitleDeleted val="{}"/>{view}<c:plotArea>{layout}{body}</c:plotArea>{legend}<c:plotVisOnly val="{}"/><c:dispBlanksAs val="{blanks}"/></c:chart>{}{}</c:chartSpace>"#,
        u8::from(heading.is_empty()),
        u8::from(!set("chart:include-hidden-cells")),
        styles.shape(chart, Of::Shape),
        styles.text(chart),
    ))
}

/// The lines and bars between the series of `area`, for the first plot of
/// lines.
fn between(area: &Node, styles: &Styles<'_>, candles: bool) -> String {
    let mut out = String::new();
    if let Some(line) = area.child("chart:stock-range-line") {
        let shape = styles.shape(line, Of::Line);
        let _ = write!(out, "<c:hiLowLines>{shape}</c:hiLowLines>");
    }
    let (up, down) = (
        area.child("chart:stock-gain-marker"),
        area.child("chart:stock-loss-marker"),
    );
    if up.is_some() || down.is_some() || candles {
        out += r#"<c:upDownBars><c:gapWidth val="150"/>"#;
        for (tag, bar) in [("upBars", up), ("downBars", down)] {
            let shape = bar.map(|b| styles.shape(b, Of::Shape)).unwrap_or_default();
            let _ = write!(out, "<c:{tag}>{shape}</c:{tag}>");
        }
        out += "</c:upDownBars>";
    }
    out
}

/// How a chart with depth is seen.
struct View {
    tip: f64,
    turn: f64,
    right: bool,
    perspective: f64,
}

impl View {
    fn of(area: &Node, styles: &Styles<'_>, kind: Kind, by: By) -> Self {
        let right = styles.on(area, "chart:right-angled-axes");
        let numbers = |name: &str| -> Option<Vec<f64>> {
            let text = area.get(name)?;
            let (_, inside) = text.split_once('(')?;
            let (inside, _) = inside.split_once(')')?;
            let list = inside.split_ascii_whitespace().take(9);
            let list: Option<Vec<f64>> = list.map(|n| n.parse().ok()).collect();
            list.filter(|l| l.iter().all(|n| n.is_finite()))
        };
        let three = |name: &str, usual| match numbers(name).as_deref() {
            Some(&[x, y, z]) => [x, y, z],
            _ => usual,
        };
        let turned = numbers("dr3d:transform").filter(|m| m.len() == 9).map(|m| {
            let seen = plane(three("dr3d:vpn", NORMAL), three("dr3d:vup", UP));
            let at = |row: usize, way: usize| -> f64 {
                (0..3).map(|i| m[row * 3 + i] * seen[way][i]).sum()
            };
            let tip = at(1, 2).atan2(at(1, 1)).to_degrees();
            // Of one seen from right above the turn is in its first row.
            let turn = (-at(2, 0)).atan2(at(0, 0)).to_degrees();
            let tip = if kind == Kind::Pie { tip + 90. } else { tip };
            (tip, turn)
        });
        let (tip, turn) = turned.unwrap_or((15., 20.));
        // A pie is turned by where its slices start.
        let start = (kind == Kind::Pie).then(|| pie_start(area, styles, by));
        let turn = start.flatten().unwrap_or(turn);
        let far = numbers("dr3d:vrp").and_then(|v| perspective(*v.first()?));
        let perspective = match by {
            _ if area.get("dr3d:projection") == Some("parallel") => 0.,
            // Others count from another place.
            By::Other => 30.,
            _ => far.filter(|_| !right).unwrap_or(30.),
        };
        Self {
            tip: tip.round().clamp(-90., 90.),
            turn: turn.round().rem_euclid(360.),
            right,
            perspective,
        }
    }

    /// `solid` is not said of what is seen from right above.
    fn xml(&self, solid: bool) -> String {
        let (tip, turn) = if solid {
            (self.tip, self.turn)
        } else {
            (90., 0.)
        };
        let far = self.perspective;
        format!(
            r#"<c:view3D><c:rotX val="{tip}"/><c:rotY val="{turn}"/><c:rAngAx val="{}"/><c:perspective val="{far}"/></c:view3D>"#,
            u8::from(self.right)
        )
    }
}

fn push(out: &mut String, tag: &str, data: Option<&String>) {
    if let Some(data) = data {
        let _ = write!(out, "<c:{tag}>{data}</c:{tag}>");
    }
}

/// Whether a series is against the second axes.
fn is_second(series: &Node) -> bool {
    series.get("chart:attached-axis") == Some("secondary-y")
}

/// Where the first slice starts, from the top the way a clock goes, if that
/// is said. OpenDocument counts from the right the other way, and starts at
/// the top where nothing is said. Excel counts from the top, the other way
/// too, and gives no unit; zcel writes as it does, but for an angle with its
/// unit, which is OpenDocument's.
fn pie_start(area: &Node, styles: &Styles<'_>, by: By) -> Option<f64> {
    let Some(said) = styles.chart(area, "chart:angle-offset") else {
        return (by == By::Other).then_some(0.);
    };
    let units = [("deg", 1.), ("grad", 0.9), ("rad", 180. / PI)];
    let unit = units
        .into_iter()
        .find_map(|(unit, each)| Some((said.strip_suffix(unit)?, each)));
    let (number, each) = unit.unwrap_or((said, 1.));
    let angle = number.trim().parse::<f64>().ok()? * each;
    let top = if unit.is_none() && by != By::Other {
        0.
    } else {
        90.
    };
    let start = (top - angle).rem_euclid(360.).round() % 360.;
    start.is_finite().then_some(start)
}

/// What the axes of a chart have in common.
struct Axes<'a> {
    styles: &'a Styles<'a>,
    size: (f64, f64),
    cells: &'a dyn Fn(&str) -> Option<String>,
    by: By,
}

impl Axes<'_> {
    /// An axis and the one it crosses, by their numbers. `values` is for
    /// one of values where the other crosses it.
    fn write(
        &self,
        node: Option<&Node>,
        values: Option<&str>,
        (own, other): (u8, u8),
        place: &str,
        second: bool,
    ) -> String {
        let none = Node::default();
        let styles = self.styles;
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
        let scale = axis.child("chartooo:date-scale");
        let kind = axis.get("chartooo:axis-type");
        let dates = values.is_none() && (kind == Some("date") || scale.is_some());
        if values.is_some() || dates {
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
        out += &self.beside(axis);
        let marks =
            |inner: &str, outer: &str, usual: bool| match (on(inner, false), on(outer, usual)) {
                (true, true) => "cross",
                (true, false) => "in",
                (false, true) => "out",
                (false, false) => "none",
            };
        let format = styles.format(axis, false).map_or_else(
            || r#"formatCode="General" sourceLinked="1""#.to_owned(),
            |code| format!(r#"formatCode="{}" sourceLinked="0""#, text_value(&code)),
        );
        let _ = write!(
            out,
            r#"<c:numFmt {format}/><c:majorTickMark val="{}"/><c:minorTickMark val="{}"/><c:tickLblPos val="{}"/>{}{}<c:crossAx val="{other}"/>"#,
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
            styles.shape(axis, Of::Line),
            styles.text(axis),
        );
        let position = styles.chart(axis, "chart:axis-position");
        let at = position.and_then(|p| p.parse::<f64>().ok());
        if let Some(at) = at.filter(|at| at.is_finite() && *at != 0.) {
            let _ = write!(out, r#"<c:crossesAt val="{}"/>"#, number(at));
        } else {
            let crosses = match position {
                // What Excel says of any axis that is where it usually is.
                Some("start") if self.by != By::Excel => "min",
                Some("end") => "max",
                None if second && values.is_some() => "max",
                _ => "autoZero",
            };
            let _ = write!(out, r#"<c:crosses val="{crosses}"/>"#);
        }
        let step = |name: &str| styles.value(axis, name).filter(|s| *s > 0.);
        let major = step("chart:interval-major");
        if let Some(between) = values {
            let _ = write!(out, r#"<c:crossBetween val="{between}"/>"#);
            if let Some(major) = major {
                let _ = write!(out, r#"<c:majorUnit val="{}"/>"#, number(major));
                let parts = step("chart:interval-minor-divisor").filter(|p| *p >= 1.);
                if let Some(parts) = parts {
                    let _ = write!(out, r#"<c:minorUnit val="{}"/>"#, number(major / parts));
                }
            }
            return format!("<c:valAx>{out}</c:valAx>");
        }
        let auto = u8::from(!matches!(kind, Some("date" | "text")));
        let _ = write!(out, r#"<c:auto val="{auto}"/>"#);
        if dates {
            out += r#"<c:lblOffset val="100"/>"#;
            let said = |name: &str| scale.and_then(|s| s.get(&format!("chart:{name}")));
            let unit =
                |name: &str| said(name).filter(|u| matches!(*u, "days" | "months" | "years"));
            if let Some(unit) = unit("base-time-unit") {
                let _ = write!(out, r#"<c:baseTimeUnit val="{unit}"/>"#);
            }
            for way in ["major", "minor"] {
                let by = said(&format!("{way}-interval-value"));
                let by = by.and_then(|b| b.parse::<f64>().ok());
                let Some(by) = by.filter(|b| b.is_finite() && *b > 0.) else {
                    continue;
                };
                let _ = write!(out, r#"<c:{way}Unit val="{}"/>"#, number(by));
                if let Some(unit) = unit(&format!("{way}-interval-unit")) {
                    let _ = write!(out, r#"<c:{way}TimeUnit val="{unit}"/>"#);
                }
            }
            return format!("<c:dateAx>{out}</c:dateAx>");
        }
        if let Some(skip) = major.filter(|s| *s >= 1. && *s <= 32_767.) {
            let _ = write!(out, r#"<c:tickLblSkip val="{}"/>"#, skip.round());
        }
        format!("<c:catAx>{out}</c:catAx>")
    }

    /// The gridlines and the title of an axis.
    fn beside(&self, axis: &Node) -> String {
        let mut out = String::new();
        for (class, tag) in [("major", "majorGridlines"), ("minor", "minorGridlines")] {
            let grid = axis
                .all("chart:grid")
                .find(|g| g.get("chart:class").unwrap_or("major") == class);
            if let Some(grid) = grid {
                let shape = self.styles.shape(grid, Of::Line);
                let _ = write!(out, "<c:{tag}>{shape}</c:{tag}>");
            }
        }
        if let Some(text) = axis.child("chart:title") {
            out += &self.styles.title(text, self.size, self.cells);
        }
        out
    }

    /// The axis that goes into the depth of a chart.
    fn depth(&self, node: Option<&Node>) -> String {
        let none = Node::default();
        let axis = node.unwrap_or(&none);
        let shown = node.is_some() && self.styles.chart(axis, "chart:visible") != Some("false");
        format!(
            r#"<c:serAx><c:axId val="5"/><c:scaling><c:orientation val="{}"/></c:scaling><c:delete val="{}"/><c:axPos val="b"/>{}<c:majorTickMark val="out"/><c:minorTickMark val="none"/><c:tickLblPos val="nextTo"/>{}{}<c:crossAx val="1"/><c:crosses val="autoZero"/></c:serAx>"#,
            if self.styles.on(axis, "chart:reverse-direction") {
                "maxMin"
            } else {
                "minMax"
            },
            u8::from(!shown),
            self.beside(axis),
            self.styles.shape(axis, Of::Line),
            self.styles.text(axis),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn read(chart: &str) -> Option<String> {
        let xml = format!(
            r##"<office:document-content><office:automatic-styles><style:style style:name="s" style:family="chart"><style:chart-properties chart:vertical="true" chart:stacked="true"/><style:graphic-properties draw:fill-color="#156082" draw:stroke="none"/></style:style></office:automatic-styles><office:body><office:chart>{chart}</office:chart></office:body></office:document-content>"##
        );
        let mut lost = Lost::default();
        part(
            &Pull::new(xml.as_bytes()).all(),
            None,
            By::Other,
            &mut |_| None,
            &mut lost,
        )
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

    /// A chart as LibreOffice writes it, with the styles `styles`, and what
    /// is passed over of it.
    fn others(styles: &str, chart: &str) -> (String, Vec<&'static str>) {
        let xml = format!(
            r#"<office:document-content><office:automatic-styles>{styles}</office:automatic-styles><office:body><office:chart>{chart}</office:chart></office:body></office:document-content>"#
        );
        let mut lost = Lost::default();
        let whole = Pull::new(xml.as_bytes()).all();
        let xml = part(&whole, None, By::Other, &mut |_| None, &mut lost);
        (xml.unwrap(), lost.0)
    }

    fn style(name: &str, says: &str) -> String {
        format!(
            r#"<style:style style:name="{name}" style:family="chart"><style:chart-properties {says}/></style:style>"#
        )
    }

    #[test]
    fn what_libreoffice_adds_is_read() {
        let styles = style("x", r#"chart:axis-position="start""#)
            + &style(
                "p",
                r#"loext:custom-label-pos-x="1" chart:data-label-number="value""#,
            )
            + &style("l", r#"chart:data-label-number="value""#)
            + &style(
                "e",
                r#"chart:error-category="constant" chart:error-upper-limit="2" chart:error-lower-limit="2" chart:error-upper-indicator="true" chart:error-lower-indicator="true""#,
            )
            + &style(
                "t",
                r#"chart:regression-type="linear" loext:regression-extrapolate-forward="1.5""#,
            );
        let (xml, lost) = others(
            &styles,
            r#"<chart:chart chart:class="chart:line"><chart:title loext:overlay="true"><text:p>T</text:p></chart:title><chart:plot-area><chart:axis chart:dimension="x" chart:name="primary-x" chart:style-name="x" chartooo:axis-type="date"><chartooo:date-scale chart:base-time-unit="months" chart:major-interval-value="2" chart:major-interval-unit="years"/></chart:axis><chart:axis chart:dimension="y" chart:name="primary-y"/><chart:series chart:style-name="l" chart:values-cell-range-address="A.B1:A.B3"><chart:data-point chart:repeated="2"/><chart:data-point chart:style-name="p" loext:custom-label-pos-x="0.1" loext:custom-label-pos-y="-0.05"/><chart:error-indicator chart:dimension="y" chart:style-name="e"/><chart:regression-curve chart:style-name="t"/></chart:series></chart:plot-area></chart:chart>"#,
        );
        for part in [
            r#"<c:overlay val="1"/>"#,
            r#"<c:baseTimeUnit val="months"/><c:majorUnit val="2"/><c:majorTimeUnit val="years"/>"#,
            r#"<c:crosses val="min"/>"#,
            r#"<c:dLbl><c:idx val="2"/><c:layout><c:manualLayout><c:x val="0.1"/><c:y val="-0.05"/>"#,
            r#"<c:errBarType val="both"/><c:errValType val="fixedVal"/><c:noEndCap val="0"/><c:val val="2"/>"#,
            r#"<c:trendlineType val="linear"/><c:forward val="1.5"/>"#,
        ] {
            assert!(xml.contains(part), "{part} in {xml}");
        }
        assert_eq!(lost, [""; 0]);
    }

    /// Excel does not count angles as the standard does.
    #[test]
    fn a_pie_starts_where_its_program_starts_it() {
        let excel = [By::Excel, By::Zcel];
        for (said, others, own) in [
            ("", 0, 0),
            ("0", 90, 0),
            ("90", 0, 270),
            ("300", 150, 60),
            // With a unit it is what the standard says.
            ("90deg", 0, 0),
            ("0deg", 90, 90),
            ("100grad", 0, 0),
            ("no angle", 0, 0),
        ] {
            let says = match said {
                "" => String::new(),
                _ => format!(r#"chart:angle-offset="{said}""#),
            };
            let xml = format!(
                r#"<office:document-content><office:automatic-styles>{}</office:automatic-styles><office:body><office:chart><chart:chart chart:class="chart:circle"><chart:plot-area chart:style-name="p"><chart:series chart:values-cell-range-address="Data.B1:Data.B3"/></chart:plot-area></chart:chart></office:chart></office:body></office:document-content>"#,
                style("p", &says)
            );
            let whole = Pull::new(xml.as_bytes()).all();
            for by in [By::Other, By::Excel, By::Zcel] {
                let xml = part(&whole, None, by, &mut |_| None, &mut Lost::default()).unwrap();
                let start = if excel.contains(&by) { own } else { others };
                let start = format!(r#"<c:firstSliceAng val="{start}"/>"#);
                assert!(xml.contains(&start), "{said:?} {by:?}: {xml}");
            }
        }
    }

    /// The standard has the heights of bubbles first, and Excel how far
    /// along they are.
    #[test]
    fn bubbles_lie_where_their_program_puts_them() {
        let chart = r#"<chart:chart chart:class="chart:bubble"><chart:plot-area><chart:series chart:values-cell-range-address="Data.D1:Data.D3"><chart:domain table:cell-range-address="Data.B1:Data.B3"/><chart:domain table:cell-range-address="Data.C1:Data.C3"/></chart:series></chart:plot-area></chart:chart>"#;
        let xml = format!(
            "<office:document-content><office:body><office:chart>{chart}</office:chart></office:body></office:document-content>"
        );
        let whole = Pull::new(xml.as_bytes()).all();
        for (by, along) in [(By::Other, "C"), (By::Excel, "B"), (By::Zcel, "B")] {
            let xml = part(&whole, None, by, &mut |_| None, &mut Lost::default()).unwrap();
            let x = format!("<c:xVal><c:numRef><c:f>Data!${along}$1:${along}$3</c:f>");
            assert!(xml.contains(&x), "{by:?}: {xml}");
        }
    }

    /// Of areas that hide each other the first is in front, and in Excel
    /// the last.
    #[test]
    fn areas_are_in_the_order_they_are_drawn_in() {
        let series = |c: &str| {
            format!(r#"<chart:series chart:values-cell-range-address="Data.{c}1:Data.{c}3"/>"#)
        };
        let list = series("B") + &series("C") + &series("D");
        for (says, order) in [("false", "DCB"), ("true", "BCD")] {
            let says = format!(r#"chart:stacked="{says}""#);
            let (xml, _) = others(
                &style("s", &says),
                &format!(
                    r#"<chart:chart chart:class="chart:area" chart:style-name="s"><chart:plot-area>{list}</chart:plot-area></chart:chart>"#
                ),
            );
            let at = |c: char| xml.find(&format!("Data!${c}$1")).unwrap();
            assert!(order.chars().is_sorted_by_key(at), "{order}: {xml}");
        }
    }

    #[test]
    fn what_excel_has_no_form_for_is_named() {
        let styles = style(
            "c",
            r#"chart:regression-type="moving-average" chart:regression-moving-type="central""#,
        ) + r#"<style:style style:name="h" style:family="chart"><style:chart-properties chart:symbol-type="image"/><style:graphic-properties draw:fill="hatch" draw:fill-hatch-name="none"/></style:style>"#;
        let (xml, lost) = others(
            &styles,
            r#"<chart:chart chart:class="chart:line"><chart:subtitle><text:p>less</text:p></chart:subtitle><chart:plot-area><chart:series chart:style-name="h" chart:values-cell-range-address="A.B1:A.B3"><chart:mean-value/><chart:regression-curve chart:style-name="c"/></chart:series></chart:plot-area><loext:data-table/></chart:chart>"#,
        );
        assert!(crate::charts::read(&xml, [0; 6]).is_some());
        for what in [
            "subtitles and footers of charts",
            "data tables of charts",
            "pictures that mark points of charts",
            MORE,
        ] {
            assert!(lost.contains(&what), "{what} in {lost:?}");
        }
    }

    /// A file that says a point is there a thousand million times.
    #[test]
    fn repeated_points_take_only_so_much_room() {
        let styles = style("p", r#"chart:data-label-number="value""#);
        let point = r#"<chart:data-point chart:style-name="p" chart:repeated="1000000000"/>"#;
        let series = format!(
            r#"<chart:series chart:values-cell-range-address="A.B1:A.B3">{point}{point}</chart:series>"#
        );
        let (xml, lost) = others(
            &styles,
            &format!(
                r#"<chart:chart chart:class="chart:line"><chart:plot-area>{}</chart:plot-area></chart:chart>"#,
                series.repeat(200)
            ),
        );
        assert!(xml.len() < 100_000_000, "{}", xml.len());
        assert!(lost.contains(&MORE), "{lost:?}");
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
