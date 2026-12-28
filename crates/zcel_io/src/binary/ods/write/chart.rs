//! A chart part as the document an .ods file has for it: `ods/chart.rs`
//! the other way round, with the names and the order Excel gives things.
//!
//! What Excel has no form for in its own .ods files is in the words the
//! standard or LibreOffice has for it, and what has none there either is
//! named.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;

use zcel_core::chart as model;
use zcel_core::chart::palette::{Change, changed_by};

use super::super::super::model::attr;
use super::super::super::source::{Link, Lost, links, part as whole_part};
use super::super::super::xml::Node;
use super::formula::expression;
use super::rules::{local, part};
use super::{DECLARATION, SPACES, Writer, inches, numbers, xml_text};

mod labels;
mod paint;

use labels::{MOST_POINTS, points as in_points};
use paint::Letters;

/// What is left out of charts, in the words of the question.
const MORE: &str = "some of what charts show";
const LOOKS: &str = "glows, soft edges, 3-D looks and other details of how charts look";
const PATTERNS: &str = "patterns in charts, which become pictures";
const PICTURES: &str = "some pictures";
const SETTINGS: &str = "some settings of axes, labels and legends of charts";
const CALLOUTS: &str = "callouts of chart labels";
const FROM_CELLS: &str = "that chart labels are read from cells, whose text they keep";
const MOVED: &str = "where some parts of charts were moved to";
const TABLES: &str = "data tables of charts";
const DROPS: &str = "drop lines of charts";

/// The way a chart in three dimensions is seen before it is turned: where
/// up and where its reader is, as every program writes them.
pub(in super::super) const UP: [f64; 3] =
    [-0.0733876362771618, 0.984807599917971, -0.157379306090273];
pub(in super::super) const NORMAL: [f64; 3] =
    [0.416199821709347, 0.173649045905254, 0.892537795986984];

/// Which way the eye is. How far it is says how strong the perspective is:
/// the inverse of the distance grows with the tangent of a quarter of what
/// `c:perspective` says, as twelve charts saved by Excel have it.
const FAR: [f64; 3] = [1., 0.582_461_2, 1.394_692];
const NEAREST: f64 = 0.906_17e-5;
const NEARER: f64 = 23.257e-5;
/// Where the eye is of a chart whose axes stay at right angles.
const NO_FAR: f64 = 17_634.6;

fn distance(perspective: f64) -> f64 {
    1. / (NEAREST + NEARER * (perspective.clamp(0., 240.) / 4.).to_radians().tan())
}

/// The perspective of a chart whose eye is at `far` along the first axis.
pub(in super::super) fn perspective(far: f64) -> Option<f64> {
    if !far.is_finite() || far <= 0. {
        return None;
    }
    let strong = ((1. / far - NEAREST) / NEARER).atan().to_degrees() * 4.;
    Some(strong.round().clamp(0., 240.))
}

fn val<'a>(node: &'a Node, name: &str) -> Option<&'a str> {
    part(node, name)?.get("val")
}

/// The number the child `name` says, if it is one to reckon with.
fn number(node: &Node, name: &str) -> Option<f64> {
    let value = val(node, name)?.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

/// Whether the switch `name` is on; one without a value is.
fn flag(node: &Node, name: &str) -> bool {
    part(node, name).is_some_and(|n| !matches!(n.get("val"), Some("0" | "false")))
}

fn all<'a>(node: &'a Node, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
    node.nodes().filter(move |n| local(n) == name)
}

/// The element `name` that a later edition of the format has put among the
/// extensions of `node`.
fn extension<'a>(node: &'a Node, name: &str) -> Option<&'a Node> {
    let list = part(node, "extLst")?;
    list.nodes().find_map(|ext| part(ext, name))
}

/// The document while it is written: its styles and what may be said of
/// nothing in it.
struct Document<'w, 'a> {
    writer: &'w mut Writer<'a>,
    /// The colours of the theme, in the order styles count them.
    theme: [u32; 10],
    /// Where the chart's pictures are.
    links: HashMap<String, Link>,
    /// Its width and height in inches.
    size: (f64, f64),
    styles: String,
    /// The names of styles by what is in them.
    known: HashMap<String, String>,
    /// How parts look by their `spPr`.
    looks: HashMap<String, String>,
    formats: HashMap<String, String>,
    /// Texts and numbers the chart has itself, one in each row.
    own: Vec<Vec<(String, bool)>>,
    /// Whether a series of dots says how far along they are: one that does
    /// not would have that of the first.
    along: bool,
    lost: Lost,
}

impl Document<'_, '_> {
    /// A style with `inside`, by its name.
    fn style(&mut self, inside: &str) -> String {
        self.style_as(inside, None)
    }

    /// A style with `inside` whose numbers are written as `format`, a data
    /// style, says.
    fn style_as(&mut self, inside: &str, format: Option<&str>) -> String {
        let format = format.map_or_else(String::new, |f| attr("style:data-style-name", f));
        let key = format!(r#" style:family="chart"{format}>{inside}"#);
        if let Some(name) = self.known.get(&key) {
            return name.clone();
        }
        let name = format!("ch{}", self.known.len() + 1);
        let _ = write!(
            self.styles,
            r#"<style:style style:name="{name}"{key}</style:style>"#
        );
        self.known.insert(key, name.clone());
        name
    }

    /// The data style for the number format of `node`, unless that is the
    /// one of its cells.
    fn format(&mut self, node: &Node) -> Option<String> {
        let format = part(node, "numFmt")?;
        if matches!(format.get("sourceLinked"), Some("1" | "true")) {
            return None;
        }
        let code = format.get("formatCode")?;
        if let Some(name) = self.formats.get(code) {
            return Some(name.clone());
        }
        let name = format!("N{}", self.formats.len() + 1);
        self.styles += &numbers::styles(code, &name);
        self.formats.insert(code.to_owned(), name.clone());
        Some(name)
    }

    /// The colour of a `solidFill`, and how much it hides.
    fn color(&self, fill: &Node) -> Option<(String, f64)> {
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
                *self.theme.get(place)?
            }
            _ => return None,
        };
        let mut alpha = 1.;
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
                    "alpha" => {
                        alpha = f64::from(by).clamp(0., 1.);
                        return None;
                    }
                    _ => return None,
                })
            })
            .collect();
        Some((format!("#{:06X}", changed_by(base, &changes)), alpha))
    }

    /// The cells `node`, a `cat`, `val` or the like, is of; what it holds
    /// itself goes to the chart's own table.
    fn cells(&mut self, node: &Node) -> Option<String> {
        if let Some(of) = node.nodes().find(|n| local(n).ends_with("Ref")) {
            let formula = part(of, "f").map(Node::text).unwrap_or_default();
            // A name has no place here, but the cells it stands for do.
            let cells = addresses(&formula).or_else(|| addresses(&self.writer.named(&formula)?));
            // Of cells in parts Excel reads the first and no more.
            if cells.as_ref().is_some_and(|c| parts(c) == 1) {
                return cells;
            }
            // Of another file, say: the values last read stay, as they do
            // in the files Excel writes.
            self.lost.add(MORE);
        }
        self.held(node)
    }

    /// The cell that a title is read from.
    fn linked(&self, tx: &Node) -> Option<String> {
        let formula = part(part(tx, "strRef")?, "f")?.text();
        addresses(&formula).or_else(|| addresses(&self.writer.named(&formula)?))
    }

    /// What `node` holds itself, in the chart's own table.
    fn held(&mut self, node: &Node) -> Option<String> {
        let numbers = ["numLit", "numRef"].iter().any(|n| part(node, n).is_some());
        let list = cached(node)?.into_iter().map(Option::unwrap_or_default);
        self.keep(list.map(|v| (v, numbers)).collect())
    }

    /// Puts a row into the chart's own table: where it is there.
    fn keep(&mut self, list: Vec<(String, bool)>) -> Option<String> {
        if list.is_empty() {
            return None;
        }
        // As many as a sheet has columns.
        if list.len() > 16_384 {
            self.lost.add(MORE);
            return None;
        }
        let row = self.own.len() + 1;
        let last = column(list.len() as u32 - 1);
        self.own.push(list);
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

/// How many ranges `address` is of.
fn parts(address: &str) -> usize {
    let mut quoted = false;
    let between = address.chars().filter(|c| {
        quoted ^= *c == '\'';
        *c == ' ' && !quoted
    });
    between.count() + 1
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
    // As many as a sheet has rows.
    (count <= 1 << 20).then(|| (0..count).map(|i| points.get(&i).cloned()).collect())
}

/// The first text a chart holds under `tx`.
fn first_text(tx: &Node) -> Option<String> {
    cached(tx)?.into_iter().flatten().next()
}

/// The class of the plot `node`; `None` for one that has no form here.
fn class(node: &Node) -> Option<&'static str> {
    Some(match local(node) {
        "barChart" | "bar3DChart" => "chart:bar",
        "lineChart" | "line3DChart" => "chart:line",
        "areaChart" | "area3DChart" => "chart:area",
        "pieChart" | "pie3DChart" | "ofPieChart" => "chart:circle",
        "doughnutChart" => "chart:ring",
        "scatterChart" => "chart:scatter",
        "bubbleChart" => "chart:bubble",
        "radarChart" if val(node, "radarStyle") == Some("filled") => "chart:filled-radar",
        "radarChart" => "chart:radar",
        "stockChart" => "chart:stock",
        "surfaceChart" | "surface3DChart" => "chart:surface",
        _ => return None,
    })
}

/// Whether the series of a plot of `class` are lines.
fn is_lined(class: &str) -> bool {
    matches!(
        class,
        "chart:line" | "chart:scatter" | "chart:radar" | "chart:stock"
    )
}

/// Whether the points of a plot of `class` have numbers along both axes.
fn dots(class: &str) -> bool {
    matches!(class, "chart:scatter" | "chart:bubble")
}

/// What every style of a plot and its series says of the kind it is.
fn usual(plot: &Node, across: bool) -> String {
    let grouping = val(plot, "grouping").unwrap_or("standard");
    let solid = is_solid(plot);
    let pie = local(plot).starts_with("pie");
    let deep = solid && grouping == "standard" && !pie;
    let mut out = format!(
        r#" chart:three-dimensional="{solid}" chart:deep="{deep}" chart:vertical="{across}" chart:stacked="{}" chart:percentage="{}""#,
        grouping == "stacked",
        grouping == "percentStacked"
    );
    if solid && local(plot) == "bar3DChart" {
        out += &attr("chart:solid-type", form(plot));
    }
    out
}

fn is_solid(plot: &Node) -> bool {
    local(plot).contains("3D") || local(plot) == "surfaceChart"
}

/// The form of the bars of `node`, a plot or a series.
fn form(node: &Node) -> &'static str {
    match val(node, "shape") {
        Some("cylinder") => "cylinder",
        Some("cone" | "coneToMax") => "cone",
        Some("pyramid" | "pyramidToMax") => "pyramid",
        _ => "cuboid",
    }
}

/// A plot, its class and one of its series, and what zcel makes of that.
type Drawn<'n> = (&'n Node, &'static str, &'n Node, Option<&'n model::Series>);

/// The series of all plots in the order they have here. Of four prices the
/// lowest comes before the highest, and the opening before both; of three
/// Excel has the highest first, where the standard has the lowest. Of areas
/// the one that is drawn last, in front of the others, comes first.
fn series_of<'n>(
    plots: &[(&'n Node, &'static str)],
    read: Option<&'n model::Chart>,
) -> Vec<Drawn<'n>> {
    let mut out = Vec::new();
    for (n, (plot, class)) in plots.iter().enumerate() {
        let model = read.and_then(|r| r.plots.get(n));
        let mut list: Vec<Drawn<'n>> = all(plot, "ser")
            .enumerate()
            .map(|(i, ser)| (*plot, *class, ser, model.and_then(|m| m.series.get(i))))
            .collect();
        if *class == "chart:stock" {
            if list.len() == 4 {
                list.swap(1, 2);
            }
        } else if local(plot) == "areaChart" && !stacked(plot) {
            list.reverse();
        }
        out.extend(list);
    }
    out
}

/// The class as it is written. One that is filled has a class of its own in
/// the standard, but Excel cannot save a workbook again that has it: it
/// writes and knows them by the fill of their series.
fn as_written(class: &str) -> &str {
    match class {
        "chart:filled-radar" => "chart:radar",
        _ => class,
    }
}

/// Whether the series of a plot are laid upon each other.
fn stacked(plot: &Node) -> bool {
    matches!(val(plot, "grouping"), Some("stacked" | "percentStacked"))
}

impl Writer<'_> {
    /// Writes the chart in the part `name`, `size` inches large, among the
    /// objects of the file; its number, or `None` for a kind of chart with
    /// no form here.
    pub(super) fn chart(&mut self, name: &str, size: (f64, f64)) -> Option<usize> {
        let space = whole_part(self.archive, name)?;
        let theme = self.styles.theme();
        let text = self.archive.read_entry(name);
        let read = text.and_then(|xml| {
            let accents = std::array::from_fn(|i| theme[4 + i]);
            let grounds = std::array::from_fn(|i| theme[i]);
            crate::charts::read_in(&xml, accents, grounds)
        });
        let links = links(self.archive, name);
        // Its gradients and pictures are its own, in its own folder.
        let drawn = self.styles.take_drawn();
        let objects = std::mem::take(&mut self.objects);
        let lost = std::mem::take(&mut self.lost);
        let mut document = Document {
            writer: self,
            theme,
            links,
            size,
            styles: String::new(),
            known: HashMap::new(),
            looks: HashMap::new(),
            formats: HashMap::new(),
            own: Vec::new(),
            along: false,
            lost: Lost::default(),
        };
        let content = document.write(&space, read.as_ref());
        let less = document.lost;
        let named = self.styles.take_drawn().xml();
        self.styles.put_drawn(drawn);
        let own = std::mem::replace(&mut self.objects, objects);
        self.lost = lost;
        let content = content?;
        paint::join(&mut self.lost, less);
        let styles = format!(
            "{DECLARATION}<office:document-styles{SPACES}><office:styles>{named}</office:styles></office:document-styles>"
        );
        Some(self.objects.add_chart(content, styles, own))
    }
}

impl Document<'_, '_> {
    /// The chart in `space` as the document's `content.xml`; `read` is
    /// what zcel makes of it.
    fn write(&mut self, space: &Node, read: Option<&model::Chart>) -> Option<String> {
        let chart = part(space, "chart")?;
        let area = part(chart, "plotArea")?;
        let plots: Vec<(&Node, &'static str)> = area
            .nodes()
            .filter(|n| local(n).ends_with("Chart"))
            .map(|n| Some((n, class(n)?)))
            .collect::<Option<_>>()?;
        let (first, main) = *plots.first()?;
        let bar = plots.iter().find(|(_, c)| *c == "chart:bar").map(|p| p.0);
        let across = bar.and_then(|b| val(b, "barDir")) == Some("bar");
        let blanks = match val(chart, "dispBlanksAs") {
            Some("zero") => "use-zero",
            Some("span") => "ignore",
            _ => "leave-gap",
        };
        let usual_of = |plot: &Node| usual(plot, across);
        self.unsaid(space, chart, area, &plots);

        // The whole.
        let mut inside = format!(
            r#"<style:chart-properties{} chart:symbol-type="none" chart:include-hidden-cells="{}" chart:treat-empty-cells="{blanks}"/>"#,
            usual_of(first),
            part(chart, "plotVisOnly").is_some() && !flag(chart, "plotVisOnly")
        );
        let base = self.letters_of(space, &Letters::new());
        inside += &self.shape(space, Some("#FFFFFF"), Some(("#898989", 9525)));
        inside += &base.properties();
        let whole = self.style(&inside);

        let all_series = series_of(&plots, read);
        let mut heading = String::new();
        // Without words it is the name of the only series, and so it is
        // without an element, unless one says there is none.
        let name = match all_series.as_slice() {
            [(_, _, only, _)] => part(only, "tx").and_then(first_text),
            _ => None,
        };
        let title = part(chart, "title");
        let automatic = title.is_none()
            && read.is_some_and(|r| r.title.is_none() && r.has_automatic_title())
            && name.is_some();
        let none = Node::default();
        if let Some(title) = title.or(automatic.then_some(&none)) {
            let letters = base.bold(18.);
            heading = self.title(title, &letters, name.as_deref().unwrap_or("Chart Title"));
        }
        let key = part(chart, "legend").map_or_else(String::new, |l| self.legend(l, &base));

        // The axes: those of the first plot, and what others are against.
        let axes = |plot: &Node| -> Vec<String> {
            all(plot, "axId")
                .filter_map(|a| a.get("val").map(str::to_owned))
                .collect()
        };
        let own_axes = plots
            .iter()
            .map(|(p, _)| axes(p))
            .find(|a| !a.is_empty())
            .unwrap_or_default();
        let is_second = |plot: &Node| {
            let theirs = axes(plot);
            if theirs.is_empty() {
                // Slices beside others are against the second axes, or Excel
                // leaves the chart out; and so are those over others of
                // their kind.
                if !own_axes.is_empty() {
                    return plots
                        .iter()
                        .all(|p| [&own_axes, &theirs].contains(&&axes(p.0)));
                }
                let first = plots.iter().find(|(p, _)| local(p) == local(plot));
                return first.is_some_and(|(p, _)| !std::ptr::eq(*p, plot));
            }
            theirs != own_axes
        };
        let axis = |id: Option<&String>| {
            let id = id?;
            area.nodes()
                .filter(|n| matches!(local(n), "catAx" | "valAx" | "dateAx" | "serAx"))
                .find(|n| val(n, "axId") == Some(id))
        };
        let other = plots.iter().map(|p| p.0).find(|p| is_second(p));
        let beside = !own_axes.is_empty() && other.is_some_and(|p| axes(p).is_empty());
        // Dots have numbers along both of their axes, and those that are
        // with others the categories of these.
        let slices = |class: &str| matches!(class, "chart:circle" | "chart:ring");
        let against = |second: bool| {
            let own = plots
                .iter()
                .filter(|(p, c)| !slices(c) && is_second(p) == second);
            own.collect::<Vec<_>>()
        };
        let all_dots = |second: bool| {
            let own = against(second);
            !own.is_empty() && own.iter().all(|(_, c)| dots(c))
        };
        // Each pair of axes has the categories of the first series against
        // it, and slices, which have no axes, those of the first pair.
        let mut categories: [Option<String>; 2] = Default::default();
        for (at, second) in [(0, false), (1, true)] {
            let mut own = plots
                .iter()
                .filter(|(p, c)| !dots(c) && is_second(p) == second);
            let cat = own.find_map(|(p, _)| all(p, "ser").find_map(|s| part(s, "cat")));
            categories[at] = cat.and_then(|c| self.cells(c)).map(|cells| {
                let address = attr("table:cell-range-address", cells);
                format!("<chart:categories{address}/>")
            });
        }
        let [near, far] = categories.map(Option::unwrap_or_default);
        let round = slices(main);
        let second = |n: usize| other.and_then(|p| axis(axes(p).get(n)));
        let mut body = String::new();
        // The plot that says how the values against a pair of axes lie: bars
        // say how wide they are too.
        let speaks = |second: bool| {
            let between = |n: &str| super::super::chart::crosses_between(n) == "between";
            let own: Vec<&Node> = plots
                .iter()
                .map(|p| p.0)
                .filter(|p| is_second(p) == second)
                .collect();
            let find = |test: &dyn Fn(&str) -> bool| own.iter().find(|p| test(local(p)));
            let found = find(&|n| n.starts_with("bar")).or_else(|| find(&between));
            found.or(own.first()).copied().unwrap_or(first)
        };
        let (one, other_one) = (speaks(false), speaks(true));
        for (dimension, name, node, plot, inner) in [
            ("x", "primary-x", axis(own_axes.first()), one, near.as_str()),
            ("y", "primary-y", axis(own_axes.get(1)), one, ""),
            ("x", "secondary-x", second(0), other_one, far.as_str()),
            ("y", "secondary-y", second(1), other_one, ""),
            ("z", "primary-z", axis(own_axes.get(2)), one, ""),
        ] {
            if node.is_none() && !name.starts_with("primary-x") && name != "primary-y" {
                if beside && name.starts_with("secondary") {
                    let _ = write!(
                        body,
                        r#"<chart:axis chart:dimension="{dimension}" chart:name="{name}">{inner}</chart:axis>"#
                    );
                }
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
            let numbers = dimension == "y" || all_dots(name.starts_with("secondary"));
            // Excel reads where an axis is crossed from the one that is.
            let origin = node
                .and_then(|n| val(n, "crossAx"))
                .and_then(|id| axis(Some(&id.to_owned())))
                .and_then(|n| val(n, "crossesAt"));
            body += &self.axis(
                node.unwrap_or(&none),
                plot,
                (dimension, name, origin),
                numbers,
                inner,
                &base,
            );
        }

        self.along = all_series
            .iter()
            .any(|(_, class, s, _)| *class == "chart:scatter" && part(s, "xVal").is_some());
        for (i, drawn) in all_series.iter().enumerate() {
            let plot = drawn.0;
            let model = read.and_then(|r| {
                let at = plots.iter().position(|(p, _)| std::ptr::eq(*p, plot))?;
                Some((r, r.plots.get(at)?))
            });
            let usual = usual_of(plot);
            body += &self.series(i, drawn, model, is_second(plot), &usual, &base);
        }
        body += &self.between(&plots);

        let mut inside = format!(
            r#"<style:chart-properties{} chart:treat-empty-cells="{blanks}""#,
            usual_of(first)
        );
        let (place, moved) = self.place(area, true);
        inside += &attr("chart:auto-position", !moved);
        let mut round_plots = plots.iter().filter(|(_, c)| slices(c)).map(|p| p.0);
        if let Some(own) = round_plots.next() {
            inside += &self.pie(chart, own);
            // One angle is said for all.
            let start = |p: &Node| number(p, "firstSliceAng").unwrap_or(0.) % 360.;
            if round_plots.any(|p| start(p) != start(own)) {
                self.lost.add(SETTINGS);
            }
        }
        if plots.iter().any(|(p, _)| part(p, "serLines").is_some()) && main == "chart:bar" {
            inside += r#" chart:connect-bars="true""#;
        }
        if main == "chart:stock" && part(first, "upDownBars").is_some() {
            inside += r#" chart:japanese-candle-stick="true""#;
        }
        if matches!(main, "chart:scatter" | "chart:line")
            && all(first, "ser").next().is_some()
            && all(first, "ser").all(|s| flag(s, "smooth"))
        {
            inside += r#" chart:interpolation="cubic-spline""#;
        }
        let mut view = String::new();
        if is_solid(first) {
            let (settings, turned) = self.view(chart, first);
            inside += &settings;
            view = turned;
        }
        inside += "/>";
        let plot_area = self.style(&inside);
        let mut walls = String::new();
        if is_solid(first) && !round {
            let look = |out: &mut Self, name: &str| {
                let wall = part(chart, name).unwrap_or(&none);
                out.shape(wall, None, None)
            };
            let back = look(self, "backWall");
            if look(self, "sideWall") != back
                || self.shape(area, None, None) != self.shape(&none, None, None)
            {
                self.lost.add(LOOKS);
            }
            let floor = look(self, "floor");
            for (tag, inside) in [("wall", back), ("floor", floor)] {
                let style = self.style(&inside);
                let _ = write!(walls, "<chart:{tag}{}/>", attr("chart:style-name", style));
            }
        } else {
            let wall = self.shape(area, None, None);
            let style = self.style(&wall);
            let _ = write!(walls, "<chart:wall{}/>", attr("chart:style-name", style));
        }
        // Where the plot itself is and not the names beside it too.
        let inner = part(area, "layout")
            .and_then(|l| part(l, "manualLayout"))
            .and_then(|l| val(l, "layoutTarget"))
            == Some("inner");
        let region = if moved && inner {
            format!("<chart:coordinate-region{place}/>")
        } else {
            String::new()
        };
        let table = self.table();
        let (width, height) = self.size;
        let size = attr("svg:width", inches(width)) + &attr("svg:height", inches(height));
        // A pie some of whose slices are in another beside it.
        let parted = match (local(first), val(first, "ofPieType")) {
            ("ofPieChart", Some("bar")) => r#" loext:sub-bar="true""#,
            ("ofPieChart", _) => r#" loext:sub-pie="true""#,
            _ => "",
        };
        Some(format!(
            r#"{DECLARATION}<office:document-content{SPACES}><office:automatic-styles>{}</office:automatic-styles><office:body><office:chart><chart:chart chart:class="{}"{size}{parted}{}>{heading}{key}<chart:plot-area{}{place}{view}>{region}{body}{walls}</chart:plot-area>{table}</chart:chart></office:chart></office:body></office:document-content>"#,
            self.styles,
            as_written(main),
            attr("chart:style-name", whole),
            attr("chart:style-name", plot_area),
        ))
    }

    /// Notes what a chart has that has no form in a document.
    fn unsaid(&mut self, space: &Node, chart: &Node, area: &Node, plots: &[(&Node, &str)]) {
        if flag(space, "roundedCorners") {
            self.lost.add(LOOKS);
        }
        if part(area, "dTable").is_some() {
            self.lost.add(TABLES);
        }
        // Shapes drawn in the chart.
        if part(space, "userShapes").is_some() {
            self.lost.add(MORE);
        }
        for (plot, class) in plots {
            if part(plot, "dropLines").is_some() {
                self.lost.add(DROPS);
            }
            if part(plot, "serLines").is_some() && local(plot) == "ofPieChart" {
                self.series_lines(plot);
            }
            // Series that are filtered out, which only later editions have.
            let filtered = part(plot, "extLst")
                .into_iter()
                .flat_map(Node::nodes)
                .flat_map(Node::nodes)
                .any(|n| local(n).starts_with("filtered"));
            if filtered || flag(plot, "wireframe") {
                self.lost.add(MORE);
            }
            let other = |name: &str, usual: &str| val(plot, name).is_some_and(|v| v != usual);
            let up_down = part(plot, "upDownBars").and_then(|b| val(b, "gapWidth"));
            if *class == "chart:bubble"
                && (other("bubbleScale", "100")
                    || val(plot, "sizeRepresents") == Some("w")
                    || flag(plot, "showNegBubbles"))
                || up_down.is_some_and(|g| g != "150")
                || local(plot) == "ofPieChart"
                    && (other("gapWidth", "100")
                        || other("secondPieSize", "75")
                        || part(plot, "splitType").is_some()
                        || part(plot, "splitPos").is_some())
            {
                self.lost.add(SETTINGS);
            }
        }
        let legend = part(chart, "legend");
        for entry in legend.into_iter().flat_map(|l| all(l, "legendEntry")) {
            self.lost.add(if flag(entry, "delete") {
                SETTINGS
            } else {
                LOOKS
            });
        }
    }

    /// The lines from a pie to the one beside it, whose look is lost where
    /// it has one.
    fn series_lines(&mut self, plot: &Node) {
        if part(plot, "serLines").is_some_and(|l| part(l, "spPr").is_some()) {
            self.lost.add(LOOKS);
        }
    }

    fn legend(&mut self, legend: &Node, base: &Letters) -> String {
        let place = match val(legend, "legendPos") {
            Some("l") => "start",
            Some("t") => "top",
            Some("b") => "bottom",
            Some("tr") => "top-end",
            _ => "end",
        };
        let (at, moved) = self.place(legend, true);
        // Excel puts one that has a side at that side.
        let side = if moved {
            String::new()
        } else {
            attr("chart:legend-position", place) + r#" chart:legend-align="center""#
        };
        let inside = format!(
            r#"<style:chart-properties chart:auto-position="{}"/>"#,
            !moved
        ) + &self.shape(legend, None, None)
            + &self.letters(legend, base);
        let style = self.style(&inside);
        let mut more = String::new();
        if at.contains("svg:width") {
            more += r#" style:legend-expansion="custom""#;
        }
        if flag(legend, "overlay") {
            more += r#" loext:overlay="true""#;
        }
        format!(
            r#"<chart:legend{side}{}{at}{more}/>"#,
            attr("chart:style-name", style)
        )
    }

    /// What the plot area says of the slices of a pie or a ring.
    fn pie(&mut self, chart: &Node, plot: &Node) -> String {
        let angle = if is_solid(plot) {
            part(chart, "view3D").and_then(|v| number(v, "rotY"))
        } else {
            number(plot, "firstSliceAng")
        };
        let mut out = String::new();
        if let Some(angle) = angle {
            // Excel counts from the top, where the standard has 90 there.
            // It takes an angle with a unit for the top, as LibreOffice
            // does, so that one starts there for every program.
            out += &match (360. - angle).rem_euclid(360.) {
                0. => attr("chart:angle-offset", "90deg"),
                angle => attr("chart:angle-offset", angle),
            };
        }
        if local(plot) == "doughnutChart" {
            let hole = val(plot, "holeSize").unwrap_or("10");
            out += &attr(
                "chart:hole-size",
                format!("{}%", hole.trim_end_matches('%')),
            );
        }
        out
    }

    /// How a chart in three dimensions is seen: what its style says, and
    /// what its plot area does.
    fn view(&mut self, chart: &Node, plot: &Node) -> (String, String) {
        let none = Node::default();
        let view = part(chart, "view3D").unwrap_or(&none);
        let (tip, turn) = (
            number(view, "rotX").unwrap_or(15.),
            number(view, "rotY").unwrap_or(20.),
        );
        let right = flag(view, "rAngAx");
        let far = number(view, "perspective").unwrap_or(30.);
        let deep = number(view, "depthPercent").unwrap_or(100.);
        let gap = number(plot, "gapDepth").unwrap_or(150.);
        if deep != 100.
            || gap != 150.
            || part(view, "hPercent").is_some()
            || val(plot, "shape").is_some_and(|s| s.ends_with("ToMax"))
        {
            self.lost.add(LOOKS);
        }
        let pie = local(plot).starts_with("pie");
        let rows = matrix(if pie { tip - 90. } else { tip }, turn);
        let numbers: Vec<String> = rows.iter().flatten().map(f64::to_string).collect();
        let three = |v: [f64; 3]| format!("({} {} {})", v[0], v[1], v[2]);
        let from = FAR.map(|n| n * if right { NO_FAR } else { distance(far) });
        let turned = attr(
            "dr3d:transform",
            format!("matrix ({} 0cm 0cm 0cm)", numbers.join(" ")),
        ) + &attr("dr3d:vrp", three(from))
            + &attr("dr3d:vpn", three(NORMAL))
            + &attr("dr3d:vup", three(UP))
            + r#" dr3d:projection="perspective" dr3d:distance="4.2cm" dr3d:focal-length="8cm""#;
        (attr("chart:right-angled-axes", right), turned)
    }

    /// The lines and bars between the series of a plot.
    fn between(&mut self, plots: &[(&Node, &str)]) -> String {
        let mut out = String::new();
        let find = |path: &[&str]| {
            plots
                .iter()
                .find_map(|(plot, _)| path.iter().try_fold(*plot, |n, name| part(n, name)))
        };
        for (path, tag, fill) in [
            (
                &["upDownBars", "upBars"][..],
                "gain-marker",
                Some("#F9F9F9"),
            ),
            (&["upDownBars", "downBars"], "loss-marker", Some("#3F3F3F")),
            (&["hiLowLines"], "range-line", None),
        ] {
            if let Some(node) = find(path) {
                let inside = self.shape(node, fill, Some(("#000000", 9525)));
                let style = self.style(&inside);
                let _ = write!(
                    out,
                    "<chart:stock-{tag}{}/>",
                    attr("chart:style-name", style)
                );
            }
        }
        out
    }

    fn axis(
        &mut self,
        axis: &Node,
        plot: &Node,
        (dimension, name, origin): (&str, &str, Option<&str>),
        numbers: bool,
        inner: &str,
        base: &Letters,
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
        let dates = local(axis) == "dateAx";
        let skip = val(axis, "tickLblSkip");
        // Excel counts those of dates from the first of them, in units it
        // finds itself, and would show a time that has none.
        let end = |name: &str| val(&scaling, name).filter(|_| !dates);
        if dates && ["min", "max"].iter().any(|n| part(&scaling, n).is_some()) {
            self.lost.add(SETTINGS);
        }
        for (name, value) in [
            ("chart:minimum", end("min")),
            ("chart:maximum", end("max")),
            (
                "chart:interval-major",
                val(axis, "majorUnit").or(skip.filter(|_| !numbers)),
            ),
        ] {
            if let Some(value) = value {
                inside += &attr(name, value);
            }
        }
        // The steps between are said as parts of the others.
        let (major, minor) = (number(axis, "majorUnit"), number(axis, "minorUnit"));
        if let Some(minor) = minor.filter(|_| !dates) {
            let parts = major
                .map(|m| m / minor)
                .filter(|p| *p >= 1. && *p < 1000. && (p - p.round()).abs() < 1e-6);
            match parts {
                Some(parts) => {
                    inside += &attr("chart:interval-minor-divisor", parts.round());
                }
                None => self.lost.add(SETTINGS),
            }
        }
        match (val(axis, "crossesAt"), val(axis, "crosses")) {
            (Some(at), _) => inside += &attr("chart:axis-position", at),
            (_, Some("min")) => inside += r#" chart:axis-position="start""#,
            (_, Some("max")) => inside += r#" chart:axis-position="end""#,
            // The second one is at the far end where nothing is said.
            _ if name == "secondary-y" => inside += r#" chart:axis-position="0""#,
            _ => {}
        }
        if let Some(origin) = origin {
            inside += &attr("chart:origin", origin);
        }
        self.unsaid_axis(axis, plot, &scaling);
        if dimension == "y" && local(plot).starts_with("bar") {
            inside += &attr("chart:gap-width", val(plot, "gapWidth").unwrap_or("150"));
            inside += &attr("chart:overlap", val(plot, "overlap").unwrap_or("0"));
        }
        inside += &paint::turned(axis);
        let format = self.format(axis);
        inside += &attr("chart:link-data-style-to-source", format.is_none());
        inside += "/>";
        inside += &self.shape(axis, None, Some(("#898989", 9525)));
        inside += &self.letters(axis, base);
        let style = self.style_as(&inside, format.as_deref());
        let kind = match (
            local(axis),
            part(axis, "auto").is_some() && !flag(axis, "auto"),
        ) {
            ("dateAx", true) => r#" chartooo:axis-type="date""#,
            ("dateAx", false) => r#" chartooo:axis-type="auto""#,
            ("catAx", true) => r#" chartooo:axis-type="text""#,
            _ => "",
        };
        let mut out = format!(
            r#"<chart:axis chart:dimension="{dimension}" chart:name="{name}"{}{kind}>"#,
            attr("chart:style-name", style)
        );
        if dates {
            let unit =
                |name: &str| val(axis, name).filter(|u| ["days", "months", "years"].contains(u));
            let mut says = String::new();
            if let Some(unit) = unit("baseTimeUnit") {
                says += &attr("chart:base-time-unit", unit);
            }
            for (way, by) in [("major", major), ("minor", minor)] {
                if let Some(by) = by {
                    says += &attr(&format!("chart:{way}-interval-value"), by);
                    let unit = unit(&format!("{way}TimeUnit")).unwrap_or("days");
                    says += &attr(&format!("chart:{way}-interval-unit"), unit);
                }
            }
            if !says.is_empty() {
                let _ = write!(out, "<chartooo:date-scale{says}/>");
            }
        }
        if let Some(title) = part(axis, "title") {
            let letters = base.bold(base.size);
            out += &self.title(title, &letters, "Axis Title");
        }
        out += inner;
        for (tag, class) in [("majorGridlines", "major"), ("minorGridlines", "minor")] {
            if let Some(grid) = part(axis, tag) {
                let inside = self.shape(grid, None, Some(("#898989", 9525)));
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

    /// Notes what an axis has that has no form in a document.
    fn unsaid_axis(&mut self, axis: &Node, plot: &Node, scaling: &Node) {
        let other = |name: &str, usual: &str| val(axis, name).is_some_and(|v| v != usual);
        let usually = super::super::chart::crosses_between(local(plot));
        if part(axis, "dispUnits").is_some()
            || number(scaling, "logBase").is_some_and(|b| b != 10.)
            || other("tickMarkSkip", "1")
            || other("lblOffset", "100")
            || other("lblAlgn", "ctr")
            || other("crossBetween", usually) && class(plot) != Some("chart:scatter")
        {
            self.lost.add(SETTINGS);
        }
    }

    fn series(
        &mut self,
        place: usize,
        &(plot, class, series, read): &Drawn<'_>,
        model: Option<(&model::Chart, &model::Plot)>,
        second: bool,
        usual: &str,
        base: &Letters,
    ) -> String {
        // A series that says no colour has one of the theme's in turn.
        let index = val(series, "idx").and_then(|i| i.parse::<usize>().ok());
        let index = index.unwrap_or(place);
        let hex = |rgb: u32| format!("#{rgb:06X}");
        let theme = self.theme;
        let turn = |i: usize| hex(theme[4 + i % 6]);
        let own = match (model, read) {
            (Some((chart, plot)), Some(series)) => hex(chart.drawn_color(plot, series)),
            _ => turn(index),
        };
        // With depth a line is a ribbon, which is filled.
        let lines = is_lined(class) && !is_solid(plot);
        let round = matches!(class, "chart:circle" | "chart:ring");
        let drawn = part(series, "spPr");
        // The line of one that says nothing of it.
        let line = (own.as_str(), 28_575);
        let line = lines.then_some(line).filter(|_| {
            class != "chart:stock"
                && !(class == "chart:scatter" && val(plot, "scatterStyle") == Some("marker"))
        });
        let mut look = if lines {
            self.look(series, None, line)
        } else {
            self.look(series, Some(&own), None)
        };
        let mut said = usual.to_owned();
        if lines {
            let (symbol, color) = self.symbol(plot, class, series, drawn, &own);
            said += &symbol;
            // What the marks are drawn in, where there is no line.
            if look.contains(r#"draw:stroke="none""#) && !symbol.contains(r#""none""#) {
                look += &attr("svg:stroke-color", color);
            }
            if flag(series, "smooth") {
                said += r#" chart:interpolation="cubic-spline""#;
            } else if matches!(class, "chart:line" | "chart:scatter") {
                said += r#" chart:interpolation="none""#;
            }
        }
        if flag(series, "invertIfNegative")
            || flag(series, "bubble3D")
            || part(series, "pictureOptions").is_some()
            || part(series, "shape").is_some() && form(series) != form(plot)
        {
            self.lost.add(LOOKS);
        }
        let pulled = val(series, "explosion").filter(|_| round);
        if let Some(by) = pulled {
            said += &attr("chart:pie-offset", by);
        }
        let labels = self.labels(plot, series, read, base, round);
        let (bars, indicators) = self.error_bars(series);
        let trends = self.trendlines(series, base);
        let graphics = format!("<style:graphic-properties{look}/>");
        let style = self.style_as(
            &format!(
                "<style:chart-properties{said}{}{bars}>{}</style:chart-properties>{graphics}{}",
                labels.settings, labels.inside, labels.letters
            ),
            labels.format.as_deref(),
        );

        let value_name = if part(series, "yVal").is_some() {
            "yVal"
        } else {
            "val"
        };
        let mut values = part(series, value_name).and_then(|v| self.cells(v));
        let mut domains = Vec::new();
        if class == "chart:bubble" {
            // Its cells are the sizes, after how far along and how high. The
            // standard has those two the other way round, but Excel writes
            // and reads them so.
            domains.extend(values.take());
            values = part(series, "bubbleSize").and_then(|v| self.cells(v));
        }
        if dots(class) {
            let along = match part(series, "xVal") {
                Some(along) => self.cells(along),
                // Without any they are one after another.
                None if class == "chart:bubble" || self.along => {
                    let count = part(series, "yVal").and_then(cached).map_or(0, |l| l.len());
                    self.keep((1..=count).map(|n| (n.to_string(), true)).collect())
                }
                None => None,
            };
            domains.splice(0..0, along);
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
        out += &attr("chart:class", as_written(class));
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
        out += &labels.frame;
        out += &trends;
        out += &indicators;

        // Points with a look or a label of their own, and slices, which
        // all have one.
        let mut points: BTreeMap<usize, &Node> = BTreeMap::new();
        for point in all(series, "dPt") {
            if let Some(at) = val(point, "idx").and_then(|i| i.parse().ok()) {
                points.entry(at).or_insert(point);
            }
        }
        let count = part(series, value_name)
            .and_then(cached)
            .map_or(0, |c| c.len());
        let varies = !lines
            && if part(plot, "varyColors").is_some() {
                flag(plot, "varyColors") && (round || all(plot, "ser").count() == 1)
            } else {
                round
            };
        let slices = if varies { count.min(MOST_POINTS) } else { 0 };
        let last = |at: Option<&usize>| at.map_or(0, |l| l + 1);
        let end = last(points.keys().last()).max(last(labels.points.keys().last()));
        if end > MOST_POINTS {
            self.lost.add(MORE);
        }
        let mut same: (String, usize) = (String::new(), 0);
        for at in 0..slices.max(end.min(MOST_POINTS)) {
            let point = points.get(&at).copied();
            let label = labels.points.get(&at);
            let text = if point.is_none() && label.is_none() && !varies {
                "/>".to_owned()
            } else {
                let color = varies.then(|| match (model, read) {
                    (Some((chart, _)), Some(series)) => {
                        hex(chart.drawn_point_color(series, at as u32, count, true))
                    }
                    _ => turn(at),
                });
                let fill = color.as_deref().unwrap_or(&own);
                let styled = point.is_some_and(|p| part(p, "spPr").is_some());
                let mut look = match point.filter(|_| styled) {
                    Some(point) if lines => self.look(point, None, line),
                    Some(point) => self.look(point, Some(fill), None),
                    // What a slice does not say is the series'.
                    None if varies => {
                        let mut own = look.clone();
                        if drawn.is_none() {
                            own = self.look(series, Some(fill), None);
                        }
                        own
                    }
                    None => look.clone(),
                };
                let mut said = String::new();
                if let Some(by) = point.and_then(|p| val(p, "explosion")).filter(|_| round) {
                    said += &attr("chart:pie-offset", by);
                }
                if lines && let Some(point) = point.filter(|p| part(p, "marker").is_some()) {
                    // Its marks are the colour of its own line.
                    let line = part(point, "spPr").or(drawn);
                    let (symbol, color) = self.symbol(plot, class, point, line, &own);
                    if styled
                        && look.contains(r#"draw:stroke="none""#)
                        && !symbol.contains(r#""none""#)
                    {
                        look += &attr("svg:stroke-color", color);
                    }
                    said += &symbol;
                }
                if point.is_some_and(|p| flag(p, "invertIfNegative") || flag(p, "bubble3D")) {
                    self.lost.add(LOOKS);
                }
                let (settings, inside, letters, format) = match label {
                    Some(l) => (&l.settings, &l.inside, &l.letters, &l.format),
                    None => (
                        &labels.settings,
                        &labels.inside,
                        &labels.letters,
                        &labels.format,
                    ),
                };
                let style = self.style_as(
                    &format!(
                        "<style:chart-properties{said}{settings}>{inside}</style:chart-properties><style:graphic-properties{look}/>{letters}"
                    ),
                    format.as_deref(),
                );
                let (place, element) =
                    label.map_or(("", ""), |l| (l.place.as_str(), l.element.as_str()));
                format!(
                    "{}{place}>{element}</chart:data-point>",
                    attr("chart:style-name", style)
                )
            };
            // Those that are alike are one, but for their labels.
            if text == same.0 && !text.contains("<chart:data-label") {
                same.1 += 1;
            } else {
                put_point(&mut out, &same);
                same = (text, 1);
            }
        }
        put_point(&mut out, &same);
        out + "</chart:series>"
    }

    /// The marks of a series, or with `node` one of its points, as a style
    /// says them, and the colour they are drawn in. `drawn` is the look of
    /// the series and `own` the colour of one that has none.
    fn symbol(
        &mut self,
        plot: &Node,
        class: &str,
        node: &Node,
        drawn: Option<&Node>,
        own: &str,
    ) -> (String, String) {
        let usual = match class {
            "chart:line" => flag(plot, "marker"),
            "chart:radar" => val(plot, "radarStyle") == Some("marker"),
            _ => true,
        };
        let marker = part(node, "marker");
        let line = drawn.and_then(|d| part(d, "ln"));
        let look = marker.and_then(|m| part(m, "spPr"));
        let line_color = solid_fill(line).and_then(|f| self.color(f)).map(|c| c.0);
        let mark_color = solid_fill(look).and_then(|f| self.color(f)).map(|c| c.0);
        let shown = line.is_none_or(|l| part(l, "noFill").is_none());
        let color = match (shown, &mark_color) {
            (false, Some(mark)) => mark.clone(),
            _ => line_color.unwrap_or_else(|| own.to_owned()),
        };
        let symbol = marker.and_then(|m| val(m, "symbol"));
        let said = match symbol {
            Some("none") => return (r#" chart:symbol-type="none""#.into(), color),
            None if !usual => return (r#" chart:symbol-type="none""#.into(), color),
            None | Some("auto") => "",
            Some("diamond") => "diamond",
            Some("square") => "square",
            Some("triangle") => "arrow-up",
            Some("x") => "x",
            Some("star") => "asterisk",
            Some("circle") => "circle",
            Some("plus") => "plus",
            Some("dash") => "horizontal-bar",
            Some("dot") => {
                self.lost.add(LOOKS);
                "horizontal-bar"
            }
            // A picture.
            Some(_) => {
                self.lost.add(LOOKS);
                ""
            }
        };
        // Marks are the colour of their series here, whole and with no
        // other line round them.
        if let Some(look) = look {
            let plain = mark_color.as_ref() == Some(&color);
            let ring = part(look, "ln").is_none_or(|l| {
                part(l, "noFill").is_some()
                    || solid_fill(Some(l))
                        .and_then(|f| self.color(f))
                        .is_none_or(|c| c.0 == color)
            });
            let casts = part(look, "effectLst").is_some_and(|e| e.nodes().next().is_some());
            if !plain || !ring || casts {
                self.lost.add(LOOKS);
            }
        }
        let mut out = if said.is_empty() {
            r#" chart:symbol-type="automatic""#.to_owned()
        } else {
            r#" chart:symbol-type="named-symbol""#.to_owned() + &attr("chart:symbol-name", said)
        };
        let size = marker.and_then(|m| number(m, "size"));
        if let Some(size) = size.or((!said.is_empty()).then_some(5.)) {
            out += &attr("chart:symbol-width", in_points(size));
            out += &attr("chart:symbol-height", in_points(size));
        }
        (out, color)
    }
}

fn solid_fill(node: Option<&Node>) -> Option<&Node> {
    node.and_then(|n| part(n, "solidFill"))
}

/// Points of a series, the text of one after its name and how many there
/// are of it.
fn put_point(out: &mut String, (text, count): &(String, usize)) {
    if *count == 0 {
        return;
    }
    *out += "<chart:data-point";
    if *count > 1 {
        *out += &attr("chart:repeated", count);
    }
    *out += text;
}

/// How a chart that is tipped and turned so many degrees is seen, as rows
/// of three.
fn matrix(tip: f64, turn: f64) -> [[f64; 3]; 3] {
    let ((se, ce), (st, ct)) = (tip.to_radians().sin_cos(), turn.to_radians().sin_cos());
    let turned = [
        [ct, -st * se, st * ce],
        [0., ce, se],
        [-st, -ct * se, ct * ce],
    ];
    let seen = plane(NORMAL, UP);
    turned.map(|row| std::array::from_fn(|i| (0..3).map(|n| row[n] * seen[n][i]).sum::<f64>()))
}

/// The three directions of who looks along `normal` with `up` up: to the
/// right, up and towards them.
pub(in super::super) fn plane(normal: [f64; 3], up: [f64; 3]) -> [[f64; 3]; 3] {
    let right = [
        up[1] * normal[2] - up[2] * normal[1],
        up[2] * normal[0] - up[0] * normal[2],
        up[0] * normal[1] - up[1] * normal[0],
    ];
    [right, up, normal]
}
