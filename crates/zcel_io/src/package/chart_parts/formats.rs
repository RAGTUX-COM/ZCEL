//! What was set by hand on parts of a chart
//! ([`Chart::formats`](zcel_core::chart::Chart::formats)), written into
//! each part's own `c:spPr` and `c:txPr` as Excel writes Shape Fill,
//! Shape Outline and the font commands on a part that is selected: the
//! fill replaced, the line's width, colour and dashes set in its `a:ln`,
//! the size, weight and colour of the text set where its runs take them
//! from. Nothing else of the chart's part is touched.
//!
//! The colour of a series and of a point are the chart's own
//! (`Series::fill`, `Series::point_fills`), which the edits of
//! `edits.rs` write; one picked from the theme is written over it here,
//! by its name.

use std::collections::{HashMap, HashSet};

use zcel_core::chart::{Chart, Ink, MarkerFormat, Part, PartFormat, PlotKind};

use super::super::drawings::{gradient_text, paint_xml};
use super::super::{Child, Doc, Tag, children, local};
use super::edits::{FILLS, after, find, index_of, primary_axes, secondary_axes};
use super::looks::{DATA_LABELS, ERROR_BARS, TRENDLINE_LABEL};
use super::styles::{
    AXIS, CHART_SPACE, LABELS, LEGEND, PLOT_AREA, SERIES, TITLE, put, restyle_title,
};
use super::{child, declared, esc, namespaces, rebuilt};

/// A step from an element to one inside it.
#[derive(Clone, Copy)]
pub(super) enum Step {
    Named(&'static str),
    /// The plot that holds the series of this index.
    PlotOf(u32),
    /// The first plot with this element.
    PlotWith(&'static str),
    Series(u32),
    /// The label of a point on its own, which is made if there is none.
    Label(u32),
    /// The same in a look of its own, that of the others to begin with.
    Dressed(u32),
    /// A point with a look of its own, made in the series' if it is none.
    Point(u32),
    /// An entry of the legend, made in the look of the others.
    Entry(u32),
    /// The error bars along x, or along the values.
    Bars(bool),
    /// The trendline at this place among a series'.
    Trendline(u32),
    /// An axis by its place in [`Chart::axes`](zcel_core::chart::Chart::axes).
    Axis(usize),
}

const ONLY_SHAPE: &[&str] = &["spPr"];
/// The order of what is in a point's own label, and in a trendline's.
const ONE_LABEL: &[&str] = &[
    "idx",
    "delete",
    "layout",
    "tx",
    "numFmt",
    "spPr",
    "txPr",
    "dLblPos",
    "showLegendKey",
    "showVal",
    "showCatName",
    "showSerName",
    "showPercent",
    "showBubbleSize",
    "separator",
    "extLst",
];
/// The order of what is in a point, in an entry of the legend, in a
/// trendline, in error bars and in a data table.
const POINT: &[&str] = &[
    "idx",
    "invertIfNegative",
    "marker",
    "bubble3D",
    "explosion",
    "spPr",
    "pictureOptions",
    "extLst",
];
const MARKER: &[&str] = &["symbol", "size", "spPr", "extLst"];
const ENTRY: &[&str] = &["idx", "delete", "txPr", "extLst"];
const TRENDLINE: &[&str] = &[
    "name",
    "spPr",
    "trendlineType",
    "order",
    "period",
    "forward",
    "backward",
    "intercept",
    "dispRSqr",
    "dispEq",
    "trendlineLbl",
    "extLst",
];
const ERROR_BAR: &[&str] = &[
    "errDir",
    "errBarType",
    "errValType",
    "noEndCap",
    "plus",
    "minus",
    "val",
    "spPr",
    "extLst",
];
const TABLE: &[&str] = &[
    "showHorzBorder",
    "showVertBorder",
    "showOutline",
    "showKeys",
    "spPr",
    "txPr",
    "extLst",
];
const TREND_LABEL: &[&str] = &["layout", "tx", "numFmt", "spPr", "txPr", "extLst"];

/// Where `part` is in a chart's part, from its root, and the order of
/// the elements it holds.
pub(super) fn way(part: Part) -> Option<(Vec<Step>, &'static [&'static str])> {
    use Step::{Axis, Bars, Entry, Label, Named, PlotOf, PlotWith, Point, Series, Trendline};
    let area = [Named("chart"), Named("plotArea")];
    let within = |steps: &[Step]| [&area[..], steps].concat();
    Some(match part {
        Part::ChartArea => (Vec::new(), CHART_SPACE),
        Part::PlotArea => (area.to_vec(), PLOT_AREA),
        Part::Title => (vec![Named("chart"), Named("title")], TITLE),
        Part::Legend => (vec![Named("chart"), Named("legend")], LEGEND),
        Part::Axis(n) => (within(&[Axis(n)]), AXIS),
        Part::AxisTitle(n) => (within(&[Axis(n), Named("title")]), TITLE),
        Part::Gridlines { axis, minor } => {
            let name = if minor {
                "minorGridlines"
            } else {
                "majorGridlines"
            };
            (within(&[Axis(axis), Named(name)]), ONLY_SHAPE)
        }
        Part::Series(index) => (within(&[PlotOf(index), Series(index)]), SERIES),
        Part::DataLabels(index) => (
            within(&[PlotOf(index), Series(index), Named("dLbls")]),
            LABELS,
        ),
        Part::DataLabel { series, point } => (
            within(&[PlotOf(series), Series(series), Named("dLbls"), Label(point)]),
            ONE_LABEL,
        ),
        Part::TrendlineLabel { series, n } => (
            within(&[
                PlotOf(series),
                Series(series),
                Trendline(n),
                Named("trendlineLbl"),
            ]),
            TREND_LABEL,
        ),
        Part::UpBars | Part::DownBars => {
            let name = if part == Part::UpBars {
                "upBars"
            } else {
                "downBars"
            };
            let bars = [PlotWith("upDownBars"), Named("upDownBars"), Named(name)];
            (within(&bars), ONLY_SHAPE)
        }
        Part::DropLines => (
            within(&[PlotWith("dropLines"), Named("dropLines")]),
            ONLY_SHAPE,
        ),
        Part::SeriesLines => (
            within(&[PlotWith("serLines"), Named("serLines")]),
            ONLY_SHAPE,
        ),
        Part::DataTable => (within(&[Named("dTable")]), TABLE),
        Part::LegendEntry(n) => (vec![Named("chart"), Named("legend"), Entry(n)], ENTRY),
        Part::Point { series, point } => {
            let to = [PlotOf(series), Series(series), Point(point)];
            (within(&to), POINT)
        }
        Part::Trendline { series, n } => {
            let to = [PlotOf(series), Series(series), Trendline(n)];
            (within(&to), TRENDLINE)
        }
        Part::ErrorBars { series, along_x } => {
            let to = [PlotOf(series), Series(series), Bars(along_x)];
            (within(&to), ERROR_BAR)
        }
        Part::HighLowLines => (
            within(&[PlotWith("hiLowLines"), Named("hiLowLines")]),
            ONLY_SHAPE,
        ),
    })
}

/// Which of `kids` is the element `name` of index `n`.
fn numbered(kids: &[Child], name: &str, n: u32) -> Option<usize> {
    kids.iter()
        .position(|k| local(&k.name) == name && index_of(&k.xml) == Some(n))
}

/// The prefix the names of `kids` have.
fn prefix(kids: &[Child]) -> &str {
    kids.first()
        .and_then(|k| k.name.split_once(':'))
        .map_or("c", |(prefix, _)| prefix)
}

impl Step {
    /// Which of `kids` it leads to.
    fn find(self, kids: &[Child], chart: &Chart) -> Option<usize> {
        let plot = |test: &dyn Fn(&[Child]) -> bool| {
            kids.iter()
                .position(|k| local(&k.name).ends_with("Chart") && test(&children(&k.xml)))
        };
        let series = |kids: &[Child], index: u32| {
            kids.iter()
                .position(|k| local(&k.name) == "ser" && index_of(&k.xml) == Some(index))
        };
        match self {
            Self::Named(name) => find(kids, name),
            Self::PlotOf(index) => plot(&|kids| series(kids, index).is_some()),
            Self::PlotWith(name) => plot(&|kids| find(kids, name).is_some()),
            Self::Series(index) => series(kids, index),
            Self::Label(point) | Self::Dressed(point) => numbered(kids, "dLbl", point),
            Self::Point(point) => numbered(kids, "dPt", point),
            Self::Entry(n) => numbered(kids, "legendEntry", n),
            Self::Bars(along_x) => kids.iter().position(|k| {
                let across = || {
                    let kids = children(&k.xml);
                    let dir = find(&kids, "errDir").map(|i| kids[i].xml.contains(r#""x""#));
                    dir.unwrap_or(false)
                };
                local(&k.name) == "errBars" && across() == along_x
            }),
            Self::Trendline(n) => kids
                .iter()
                .enumerate()
                .filter(|(_, k)| local(&k.name) == "trendline")
                .nth(n as usize)
                .map(|(at, _)| at),
            Self::Axis(n) => {
                let scatter = chart.plots.first().is_some_and(|p| p.kind.has_x_values());
                let (category, value) = primary_axes(kids, scatter);
                let (far_category, far_value) = secondary_axes(kids, scatter);
                [category, value, far_value, far_category][n % 4]
            }
        }
    }
}

/// The element `steps` lead to from the children `kids` of one.
fn reached(kids: &[Child], steps: &[Step], chart: &Chart) -> Option<String> {
    let (first, rest) = steps.split_first()?;
    let kid = &kids[first.find(kids, chart)?];
    if rest.is_empty() {
        return Some(kid.xml.clone());
    }
    reached(&children(&kid.xml), rest, chart)
}

/// Puts a label of its own for `point` among `kids`, those of a series'
/// `dLbls`, saying what the others do; where it is.
fn add_label(kids: &mut Vec<Child>, point: u32) -> usize {
    let label = new_label(kids, point);
    let before =
        |k: &Child| local(&k.name) == "dLbl" && index_of(&k.xml).is_some_and(|index| index < point);
    let at = kids.iter().rposition(before).map_or(0, |i| i + 1);
    kids.insert(at, label);
    at
}

/// A label for `point` of the series whose labels `kids` are, saying what
/// the others do.
pub(super) fn new_label(kids: &[Child], point: u32) -> Child {
    let same: String = kids
        .iter()
        .filter(|k| {
            let name = local(&k.name);
            matches!(name, "numFmt" | "dLblPos" | "separator")
                || (name.starts_with("show") && name != "showLeaderLines")
        })
        .map(|k| k.xml.as_str())
        .collect();
    let prefix = prefix(kids);
    let xml = format!(r#"<{prefix}:dLbl><{prefix}:idx val="{point}"/>{same}</{prefix}:dLbl>"#);
    child(&format!("{prefix}:dLbl"), xml)
}

/// The elements `names` of `kids`, one after another.
fn of(kids: &[Child], names: &[&str]) -> String {
    kids.iter()
        .filter(|k| names.contains(&local(&k.name)))
        .map(|k| k.xml.as_str())
        .collect()
}

/// Puts a point in the look of its series among `kids`, those of a
/// series' `ser`, as Excel does before it gives the point its own; where
/// it is.
fn add_point(kids: &mut Vec<Child>, point: u32) -> usize {
    let new = new_point(kids, point);
    let start = SERIES.iter().position(|n| *n == "dPt").unwrap_or(0);
    let start = after(kids, &SERIES[..start], 0);
    let before =
        |k: &Child| local(&k.name) == "dPt" && index_of(&k.xml).is_some_and(|index| index < point);
    let at = kids.iter().rposition(before).map_or(start, |i| i + 1);
    kids.insert(at, new);
    at
}

/// The point [`add_point`] puts in.
fn new_point(kids: &[Child], point: u32) -> Child {
    let c = prefix(kids);
    let invert = match find(kids, "invertIfNegative") {
        Some(_) => format!(r#"<{c}:invertIfNegative val="0"/>"#),
        None => String::new(),
    };
    let look = of(kids, &["spPr"]);
    let xml = format!(
        r#"<{c}:dPt><{c}:idx val="{point}"/>{invert}<{c}:bubble3D val="0"/>{look}</{c}:dPt>"#
    );
    child(&format!("{c}:dPt"), xml)
}

/// Changes the points or the labels (`name`) of the indices `formats` has
/// among `kids`, those of a series' `ser` or `dLbls`, with `change`, and
/// puts in those that are not there, as `new` makes them, at `start`: in
/// one go, as there can be very many.
fn change_numbered(
    kids: &mut Vec<Child>,
    (name, start): (&str, usize),
    formats: &HashMap<u32, &PartFormat>,
    new: &dyn Fn(&[Child], u32) -> Child,
    change: &dyn Fn(&mut Vec<Child>, &PartFormat),
) {
    let is = |k: &Child| local(&k.name) == name;
    let at = kids.iter().position(is).unwrap_or(start);
    let mut single: Vec<(Option<u32>, Child)> = Vec::new();
    kids.retain(|k| {
        if is(k) {
            single.push((index_of(&k.xml), k.clone()));
        }
        !is(k)
    });
    let known: HashSet<u32> = single.iter().filter_map(|(index, _)| *index).collect();
    let mut added: Vec<u32> = formats.keys().copied().collect();
    added.retain(|index| !known.contains(index));
    if !added.is_empty() {
        single.extend(added.into_iter().map(|n| (Some(n), new(kids, n))));
        single.sort_by_key(|(index, _)| *index);
    }
    let mut done = HashSet::new();
    for (index, el) in &mut single {
        // Of two of one index the first is the one that is seen to.
        let Some(format) = index
            .filter(|n| done.insert(*n))
            .and_then(|n| formats.get(&n))
        else {
            continue;
        };
        let mut parts = children(&el.xml);
        change(&mut parts, format);
        if let Some(xml) = rebuilt(&el.xml, &parts) {
            el.xml = xml;
        }
    }
    kids.splice(at..at, single.into_iter().map(|(_, k)| k));
}

/// Gives the element of children `kids` the shape `format` says.
fn put_shape(
    kids: &mut Vec<Child>,
    format: &PartFormat,
    order: &[&str],
    accents: &[u32; 6],
    decls: &str,
) {
    let was = find(kids, "spPr").map(|i| kids[i].xml.clone());
    if let Some(sp) = shape(was.as_deref(), format, accents, decls) {
        put(kids, &["spPr"], &[child("c:spPr", sp)], order, "");
    }
}

/// Puts entry `n` of the legend among `kids`, those of the `legend`, its
/// text as the others'; where it is.
fn add_entry(kids: &mut Vec<Child>, n: u32) -> usize {
    let c = prefix(kids).to_owned();
    let look = of(kids, &["txPr"]);
    let xml = format!(r#"<{c}:legendEntry><{c}:idx val="{n}"/>{look}</{c}:legendEntry>"#);
    let start = after(kids, &["legendPos"], 0);
    let before = |k: &Child| {
        local(&k.name) == "legendEntry" && index_of(&k.xml).is_some_and(|index| index < n)
    };
    let at = kids.iter().rposition(before).map_or(start, |i| i + 1);
    kids.insert(at, child(&format!("{c}:legendEntry"), xml));
    at
}

/// The look the labels of a series have, `kids` those of its `dLbls`.
fn looks_of(kids: &[Child]) -> Vec<Child> {
    let looks = ["spPr", "txPr"].iter();
    looks
        .filter_map(|name| Some(kids[find(kids, name)?].clone()))
        .collect()
}

/// Gives a label, its children `own`, the look of the others (`theirs`)
/// where it says none of its own.
fn dress_label(own: &mut Vec<Child>, theirs: &[Child]) {
    let theirs: Vec<Child> = theirs
        .iter()
        .filter(|k| find(own, local(&k.name)).is_none())
        .cloned()
        .collect();
    let missing: Vec<&str> = theirs.iter().map(|k| local(&k.name)).collect();
    put(own, &missing, &theirs, ONE_LABEL, "");
}

/// `kids` with the children of the element `steps` lead to changed by
/// `change`; `false` if there is no such element.
pub(super) fn changed(
    kids: &mut Vec<Child>,
    steps: &[Step],
    chart: &Chart,
    change: &dyn Fn(&mut Vec<Child>),
) -> bool {
    let Some((first, rest)) = steps.split_first() else {
        change(kids);
        return true;
    };
    let at = match (first.find(kids, chart), *first) {
        (Some(at), _) => at,
        (None, Step::Label(point) | Step::Dressed(point)) => add_label(kids, point),
        (None, Step::Point(point)) => add_point(kids, point),
        (None, Step::Entry(n)) => add_entry(kids, n),
        (None, _) => return false,
    };
    let mut inner = children(&kids[at].xml);
    if let Step::Dressed(_) = first {
        dress_label(&mut inner, &looks_of(kids));
    }
    if !changed(&mut inner, rest, chart, change) {
        return false;
    }
    match rebuilt(&kids[at].xml, &inner) {
        Some(xml) => {
            kids[at].xml = xml;
            true
        }
        None => false,
    }
}

/// A solid fill of `ink`, by its name in the theme when it was picked
/// there, so it follows a change of theme.
fn color(ink: &Ink) -> String {
    match &ink.theme {
        Some(theme) => paint_xml(theme),
        None if ink.alpha < 1. => format!(
            concat!(
                r#"<a:solidFill><a:srgbClr val="{:06X}"><a:alpha val="{}"/>"#,
                "</a:srgbClr></a:solidFill>"
            ),
            ink.rgb & 0xFF_FFFF,
            (f64::from(ink.alpha) * 100.).round() as i64 * 1000,
        ),
        None => format!(
            r#"<a:solidFill><a:srgbClr val="{:06X}"/></a:solidFill>"#,
            ink.rgb & 0xFF_FFFF
        ),
    }
}

/// Where Excel keeps the fill and the line a shape had before it was given
/// none, to give them back when it is turned on again: an extension each.
const HIDDEN_FILL: &str = "{909E8E84-426E-40DD-AFC4-6F175D3DCCD1}";
const HIDDEN_LINE: &str = "{91240B29-F687-4F45-9708-019B960494DF}";
const A14: &str = r#"xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main""#;

/// A solid fill as such an extension has it, its colour said without the
/// theme; `None` for one that is not known without it.
fn resolved(fill: &str, accents: &[u32; 6]) -> Option<String> {
    let kids = children(fill);
    let color = kids.first()?;
    if local(&color.name) != "schemeClr" {
        return Some(fill.to_owned());
    }
    let tag = Tag::parse(&color.xml)?;
    let changes: String = children(&color.xml)
        .iter()
        .map(|k| k.xml.as_str())
        .collect();
    let (name, attributes) = match tag.get("val")?.as_str() {
        "bg1" | "lt1" => ("sysClr", r#"val="window" lastClr="FFFFFF""#.to_owned()),
        "tx1" | "dk1" => ("sysClr", r#"val="windowText" lastClr="000000""#.to_owned()),
        accent => {
            let n: usize = accent.strip_prefix("accent")?.parse().ok()?;
            let rgb = accents.get(n.checked_sub(1)?)?;
            ("srgbClr", format!(r#"val="{rgb:06X}""#))
        }
    };
    let color = if changes.is_empty() {
        format!("<a:{name} {attributes}/>")
    } else {
        format!("<a:{name} {attributes}>{changes}</a:{name}>")
    };
    Some(format!("<a:solidFill>{color}</a:solidFill>"))
}

/// The children `kids` of an `spPr` without what the extension `uri`
/// keeps.
fn forget(kids: &mut Vec<Child>, uri: &str) {
    let Some(at) = find(kids, "extLst") else {
        return;
    };
    let mut kept = children(&kids[at].xml);
    let had = kept.len();
    kept.retain(|k| !k.xml.contains(uri));
    if kept.is_empty() {
        kids.remove(at);
    } else if kept.len() < had
        && let Some(xml) = rebuilt(&kids[at].xml, &kept)
    {
        kids[at].xml = xml;
    }
}

/// The children `kids` of an `spPr` with `what` kept in the extension
/// `uri`.
fn keep(kids: &mut Vec<Child>, uri: &str, what: &str, decls: &str) {
    forget(kids, uri);
    let ext = declared(&format!(r#"<a:ext uri="{uri}">{what}</a:ext>"#), decls);
    let mut kept = match find(kids, "extLst") {
        Some(at) => children(&kids.remove(at).xml),
        None => Vec::new(),
    };
    kept.push(child("a:ext", ext));
    let inner: String = kept.iter().map(|k| k.xml.as_str()).collect();
    let list = declared(&format!("<a:extLst>{inner}</a:extLst>"), decls);
    kids.push(child("a:extLst", list));
}

/// Keeps the solid fill of the shape `kids` are the children of, which is
/// about to have none.
fn keep_fill(kids: &mut Vec<Child>, accents: &[u32; 6], decls: &str) {
    let fill = find(kids, "solidFill").and_then(|i| resolved(&kids[i].xml, accents));
    if let Some(fill) = fill {
        let what = format!("<a14:hiddenFill {A14}>{fill}</a14:hiddenFill>");
        keep(kids, HIDDEN_FILL, &what, decls);
    }
}

/// Keeps the solid line of the shape `kids` are the children of, which is
/// about to have none.
fn keep_line(kids: &mut Vec<Child>, accents: &[u32; 6], decls: &str) {
    let was = kids.clone();
    keep_line_of(&was, kids, accents, decls);
}

/// [`keep_line`] of the shape `was`, which `kids` are what it has become.
pub(super) fn keep_line_of(was: &[Child], kids: &mut Vec<Child>, accents: &[u32; 6], decls: &str) {
    let hidden = find(was, "ln").and_then(|i| {
        let ln = &was[i].xml;
        let parts = children(ln);
        let fill = resolved(&parts[find(&parts, "solidFill")?].xml, accents)?;
        let rest: String = parts
            .iter()
            .filter(|k| local(&k.name) != "solidFill")
            .map(|k| k.xml.as_str())
            .collect();
        let tag = Tag::parse(ln)?;
        let said: String = tag
            .attrs
            .iter()
            .filter(|(name, _)| !name.starts_with("xmlns"))
            .map(|(name, value)| format!(r#" {name}="{value}""#))
            .collect();
        Some(format!(
            "<a14:hiddenLine {A14}{said}>{fill}{rest}</a14:hiddenLine>"
        ))
    });
    if let Some(what) = hidden {
        keep(kids, HIDDEN_LINE, &what, decls);
    }
}

/// Forgets the fill kept for the shape `kids` are the children of, which
/// has one again.
pub(super) fn forget_fill(kids: &mut Vec<Child>) {
    forget(kids, HIDDEN_FILL);
}

/// Forgets the line kept for the shape `kids` are the children of, which
/// has one again.
pub(super) fn forget_line(kids: &mut Vec<Child>) {
    forget(kids, HIDDEN_LINE);
}

/// `kids` with their fill made `fill` (no fill for `None`), put at `at`
/// where they had none.
fn set_fill(kids: &mut Vec<Child>, fill: Option<&Ink>, at: usize, decls: &str) {
    let was = kids.iter().position(|k| FILLS.contains(&local(&k.name)));
    let at = was.unwrap_or(at);
    if let Some(was) = was {
        kids.remove(was);
    }
    let el = match fill {
        Some(ink) => child("a:solidFill", declared(&color(ink), decls)),
        None => child("a:noFill", declared("<a:noFill/>", decls)),
    };
    kids.insert(at, el);
}

/// A line (`a:ln`) with what `format` says of it.
fn line(ln: Option<&str>, format: &PartFormat, decls: &str) -> Option<String> {
    let xml = ln.map_or_else(|| declared("<a:ln/>", decls), str::to_owned);
    let mut tag = Tag::parse(&xml)?;
    let mut kids = children(&xml);
    if let Some(points) = format.weight {
        tag.set("w", ((points * 12_700.).round() as i64).to_string());
    }
    let unseen = find(&kids, "noFill").is_some();
    match &format.line {
        Some(line) => set_fill(&mut kids, line.as_ref(), 0, decls),
        // A weight or dashes given to no line make one, in black.
        None if unseen && (format.weight.is_some() || format.dash.is_some()) => {
            set_fill(&mut kids, Some(&Ink::rgb(0)), 0, decls);
        }
        None => {}
    }
    if let Some(dash) = format.dash {
        kids.retain(|k| !matches!(local(&k.name), "prstDash" | "custDash"));
        let at = after(&kids, &FILLS, 0);
        let el = format!(r#"<a:prstDash val="{}"/>"#, dash.name());
        kids.insert(at, child("a:prstDash", declared(&el, decls)));
    }
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

/// Shape properties (`c:spPr`) with what `format` says of them.
fn shape(sp: Option<&str>, format: &PartFormat, accents: &[u32; 6], decls: &str) -> Option<String> {
    let xml = sp.map_or_else(|| declared("<c:spPr/>", decls), str::to_owned);
    let mut kids = children(&xml);
    let geometry = ["xfrm", "custGeom", "prstGeom"];
    if let Some(fill) = &format.fill {
        match fill {
            Some(_) => forget_fill(&mut kids),
            None => keep_fill(&mut kids, accents, decls),
        }
        let at = after(&kids, &geometry, 0);
        set_fill(&mut kids, fill.as_ref(), at, decls);
    }
    if let Some(fade) = &format.gradient {
        forget_fill(&mut kids);
        let at = after(&kids, &geometry, 0);
        let was = kids.iter().position(|k| FILLS.contains(&local(&k.name)));
        if let Some(was) = was {
            kids.remove(was);
        }
        let xml = declared(&gradient_text(&fade.gradient), decls);
        kids.insert(was.unwrap_or(at), child("a:gradFill", xml));
    }
    if format.line.is_some() || format.weight.is_some() || format.dash.is_some() {
        match &format.line {
            Some(None) => keep_line(&mut kids, accents, decls),
            _ => forget_line(&mut kids),
        }
        let was = find(&kids, "ln");
        let ln = line(was.map(|i| kids[i].xml.as_str()), format, decls)?;
        match was {
            Some(i) => kids[i].xml = ln,
            None => {
                let at = after(&kids, &[&geometry[..], &FILLS[..]].concat(), 0);
                kids.insert(at, child("a:ln", ln));
            }
        }
    }
    if format.shadow.is_some() || format.glow.is_some() {
        effects(&mut kids, format, decls);
    }
    rebuilt(&xml, &kids)
}

/// A shadow before its numbers are set.
const NEW_SHADOW: &str = r#"<a:outerShdw blurRad="0" dist="0" dir="0" rotWithShape="0"/>"#;

/// The order of an `effectLst`.
const EFFECTS: &[&str] = &[
    "blur",
    "fillOverlay",
    "glow",
    "innerShdw",
    "outerShdw",
    "prstShdw",
    "reflection",
    "softEdge",
];

/// The children `kids` of an `spPr` with the shadow and the glow `format`
/// says; what other effects there are stay.
fn effects(kids: &mut Vec<Child>, format: &PartFormat, decls: &str) {
    let was = find(kids, "effectLst");
    let mut list = was.map(|i| children(&kids[i].xml)).unwrap_or_default();
    let emu = |points: f32| ((f64::from(points) * 12_700.).round() as i64).to_string();
    let shade = |ink: &Ink| {
        let fill = color(ink);
        let inner = fill.strip_prefix("<a:solidFill>").unwrap_or_default();
        inner
            .strip_suffix("</a:solidFill>")
            .unwrap_or_default()
            .to_owned()
    };
    let add = |list: &mut Vec<Child>, name: &str, xml: String| {
        let end = EFFECTS.iter().position(|n| *n == name).unwrap_or(0);
        let at = after(list, &EFFECTS[..end], 0);
        list.insert(at, child(&format!("a:{name}"), declared(&xml, decls)));
    };
    if let Some(glow) = &format.glow {
        list.retain(|k| local(&k.name) != "glow");
        if let Some((ink, reach)) = glow {
            let xml = format!(r#"<a:glow rad="{}">{}</a:glow>"#, emu(*reach), shade(ink));
            add(&mut list, "glow", xml);
        }
    }
    if let Some(shadow) = &format.shadow {
        // One of another size or slant keeps those.
        let old = find(&list, "outerShdw").and_then(|i| Tag::parse(&list[i].xml));
        list.retain(|k| !matches!(local(&k.name), "innerShdw" | "outerShdw" | "prstShdw"));
        if let Some(cast) = shadow {
            let new = || Tag::parse(NEW_SHADOW);
            if let Some(mut tag) = old.or_else(new) {
                let angle = f64::from(cast.angle).rem_euclid(360.) * 60_000.;
                tag.set("blurRad", emu(cast.blur));
                tag.set("dist", emu(cast.distance));
                tag.set("dir", (angle.round() as i64).to_string());
                add(&mut list, "outerShdw", tag.to_xml(&shade(&cast.ink)));
            }
        }
    }
    let inner: String = list.iter().map(|k| k.xml.as_str()).collect();
    let xml = match inner.is_empty() {
        true => "<a:effectLst/>".to_owned(),
        false => format!("<a:effectLst>{inner}</a:effectLst>"),
    };
    let el = child("a:effectLst", declared(&xml, decls));
    match was {
        Some(i) => kids[i] = el,
        None => {
            kids.retain(|k| local(&k.name) != "effectDag");
            let before = [&["xfrm", "custGeom", "prstGeom"][..], &FILLS[..], &["ln"]].concat();
            let at = after(kids, &before, 0);
            kids.insert(at, el);
        }
    }
}

/// A marker as Excel gives a line one, in the colour `made`, a fill.
pub(super) fn new_marker(made: &str, decls: &str) -> String {
    let marker = format!(
        concat!(
            r#"<c:marker><c:symbol val="circle"/><c:size val="5"/><c:spPr>{made}"#,
            r#"<a:ln w="9525">{made}</a:ln><a:effectLst/></c:spPr></c:marker>"#
        ),
        made = made
    );
    declared(&marker, decls)
}

/// The children `kids` of a series' `ser` with its markers as `format`
/// says: `made` is the colour of those Excel gives a line that has none.
fn markers(
    kids: &mut Vec<Child>,
    format: &MarkerFormat,
    made: &str,
    accents: &[u32; 6],
    decls: &str,
) {
    let was = find(kids, "marker");
    let there = was.map(|i| children(&kids[i].xml)).filter(|parts| {
        let symbol = find(parts, "symbol").and_then(|i| super::val_of(&parts[i].xml));
        symbol.as_deref() != Some("none")
    });
    let mut parts = there.unwrap_or_else(|| children(&new_marker(made, decls)));
    let mut say = |name: &str, value: String, before: &[&str]| {
        let xml = declared(&format!(r#"<c:{name} val="{value}"/>"#), decls);
        let el = child(&format!("c:{name}"), xml);
        match find(&parts, name) {
            Some(i) => parts[i] = el,
            None => {
                let at = after(&parts, before, 0);
                parts.insert(at, el);
            }
        }
    };
    if let Some(kind) = format.kind {
        say("symbol", kind.name().to_owned(), &[]);
    }
    if let Some(size) = format.size {
        let size = size.round().clamp(2., 72.) as u32;
        say("size", size.to_string(), &["symbol"]);
    }
    let look = format.shape();
    if look.shapes() {
        let sp = find(&parts, "spPr");
        let shape = shape(sp.map(|i| parts[i].xml.as_str()), &look, accents, decls);
        // Nothing is kept of what a marker had before.
        let shape = shape.and_then(|xml| {
            let mut kids = children(&xml);
            forget_fill(&mut kids);
            forget_line(&mut kids);
            rebuilt(&xml, &kids)
        });
        if let Some(xml) = shape {
            put(&mut parts, &["spPr"], &[child("c:spPr", xml)], MARKER, "");
        }
    }
    let inner: String = parts.iter().map(|k| k.xml.as_str()).collect();
    let el = declared(&format!("<c:marker>{inner}</c:marker>"), decls);
    put(kids, &["marker"], &[child("c:marker", el)], SERIES, "");
}

/// A run's properties (`a:defRPr`, `a:rPr`) with what `format` says of
/// text.
fn run(xml: &str, format: &PartFormat) -> Option<String> {
    let mut tag = Tag::parse(xml)?;
    let mut kids = children(xml);
    if let Some(points) = format.size {
        tag.set("sz", ((points * 100.).round() as i64).to_string());
    }
    if let Some(bold) = format.bold {
        tag.set("b", if bold { "1" } else { "0" });
    }
    if let Some(italic) = format.italic {
        tag.set("i", if italic { "1" } else { "0" });
    }
    if let Some(underline) = format.underline {
        tag.set("u", if underline { "sng" } else { "none" });
    }
    if let Some(ink) = &format.color {
        let at = after(&kids, &["ln"], 0);
        set_fill(&mut kids, Some(ink), at, "");
    }
    if let Some(family) = format.family {
        kids.retain(|k| !matches!(local(&k.name), "latin" | "ea" | "cs"));
        let later = ["sym", "hlinkClick", "hlinkMouseOver", "rtl", "extLst"];
        let at = kids
            .iter()
            .position(|k| later.contains(&local(&k.name)))
            .unwrap_or(kids.len());
        // The theme's text font for each script, or the one picked for
        // all, as Excel's font box writes it.
        let faces = [("latin", "+mn-lt"), ("ea", "+mn-ea"), ("cs", "+mn-cs")];
        let faces = faces.map(|(name, theirs)| {
            let face = family.map_or(theirs.to_owned(), |f| esc(f.name()));
            let xml = format!(r#"<a:{name} typeface="{face}"/>"#);
            child(&format!("a:{name}"), xml)
        });
        kids.splice(at..at, faces);
    }
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    Some(tag.to_xml(&inner))
}

/// `xml` with every run's properties in it changed as `format` says, and
/// how many there were.
fn runs(xml: &str, format: &PartFormat) -> (String, usize) {
    let mut out = String::with_capacity(xml.len() + 64);
    let mut rest = xml;
    let mut count = 0;
    loop {
        let next = ["<a:defRPr", "<a:rPr"]
            .iter()
            .filter_map(|open| {
                let at = rest.find(open)?;
                let after = rest[at + open.len()..].chars().next()?;
                matches!(after, ' ' | '/' | '>').then_some((at, &open[1..]))
            })
            .min();
        let Some((at, name)) = next else {
            break;
        };
        let Some(tag_end) = rest[at..].find('>').map(|i| at + i + 1) else {
            break;
        };
        let end = if rest[..tag_end].ends_with("/>") {
            Some(tag_end)
        } else {
            let close = format!("</{name}>");
            rest[tag_end..]
                .find(&close)
                .map(|i| tag_end + i + close.len())
        };
        let Some(end) = end else {
            break;
        };
        out += &rest[..at];
        match run(&rest[at..end], format) {
            Some(new) => out += &new,
            None => out += &rest[at..end],
        }
        count += 1;
        rest = &rest[end..];
    }
    out += rest;
    (out, count)
}

/// Text properties for an element that has none, to be changed.
const PLAIN_TEXT: &str = concat!(
    "<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr/></a:pPr>",
    r#"<a:endParaRPr lang="en-US"/></a:p></c:txPr>"#
);

/// `xml`, text or its properties, turned so many degrees clockwise.
fn turned(xml: &str, degrees: Option<f32>) -> String {
    let open = xml.find("<a:bodyPr");
    let end = open.and_then(|at| Some(at + xml[at..].find('>')? + 1));
    let (Some(degrees), Some(open), Some(end)) = (degrees, open, end) else {
        return xml.to_owned();
    };
    let Some(mut tag) = Tag::parse(&xml[open..end]) else {
        return xml.to_owned();
    };
    let turn = (f64::from(degrees.clamp(-90., 90.)) * 60_000.).round() as i64;
    tag.set("rot", turn.to_string());
    // Letters one under another are not turned as well.
    if tag.get("vert").is_some_and(|vert| vert != "horz") {
        tag.set("vert", "horz".to_owned());
    }
    let body = match xml[..end].ends_with("/>") {
        true => tag.to_xml(""),
        false => {
            let whole = tag.to_xml("-");
            whole[..whole.find('>').map_or(0, |i| i + 1)].to_owned()
        }
    };
    format!("{}{body}{}", &xml[..open], &xml[end..])
}

/// The children of a part's element with what `format` says of its text:
/// in its text properties and, for a title that says its text itself, in
/// that text.
fn letters(kids: &mut Vec<Child>, order: &[&str], format: &PartFormat, decls: &str) {
    // A title whose text is typed in it takes its look from that text.
    if let Some(i) = find(kids, "tx")
        && let Some(tx) = with_run_look(&kids[i].xml)
    {
        kids[i].xml = tx;
    }
    let mut found = 0;
    for name in ["tx", "txPr"] {
        if let Some(i) = find(kids, name) {
            let (xml, count) = runs(&kids[i].xml, format);
            kids[i].xml = turned(&xml, format.turn);
            found += count;
        }
    }
    if found == 0 {
        let (xml, _) = runs(&turned(PLAIN_TEXT, format.turn), format);
        let el = child("c:txPr", declared(&xml, decls));
        put(kids, &["txPr"], &[el], order, "");
    }
}

/// `tx`, a text typed in a part, with a place in each of its paragraphs
/// for how their runs look (`a:defRPr`), which those take that say nothing
/// of it themselves; `None` for a text that is a cell's.
fn with_run_look(tx: &str) -> Option<String> {
    let mut kids = children(tx);
    let rich = find(&kids, "rich")?;
    let mut parts = children(&kids[rich].xml);
    for p in parts.iter_mut().filter(|k| k.name == "a:p") {
        let mut runs = children(&p.xml);
        let pr = find(&runs, "pPr").unwrap_or_else(|| {
            runs.insert(0, child("a:pPr", "<a:pPr/>".to_owned()));
            0
        });
        let mut said = children(&runs[pr].xml);
        if find(&said, "defRPr").is_none() {
            // It comes last but for the extensions.
            let at = find(&said, "extLst").unwrap_or(said.len());
            said.insert(at, child("a:defRPr", "<a:defRPr/>".to_owned()));
            runs[pr].xml = rebuilt(&runs[pr].xml, &said)?;
            p.xml = rebuilt(&p.xml, &runs)?;
        }
    }
    kids[rich].xml = rebuilt(&kids[rich].xml, &parts)?;
    rebuilt(tx, &kids)
}

/// The look Excel gives a part of `chart` its style says nothing of when
/// it adds it.
fn default_look(chart: &Chart, part: Part) -> Option<String> {
    Some(match part {
        Part::DataLabels(_) | Part::DataLabel { .. } => DATA_LABELS.to_owned(),
        Part::TrendlineLabel { .. } => TRENDLINE_LABEL.to_owned(),
        Part::ErrorBars { .. } => ERROR_BARS.to_owned(),
        Part::AxisTitle(n) => super::edits::title_look(matches!(n % 4, 1 | 2)),
        Part::Trendline { series, .. } => format!(
            r#"<c:spPr><a:ln w="19050" cap="rnd">{}<a:prstDash val="sysDot"/></a:ln><a:effectLst/></c:spPr>"#,
            super::edits::toned(chart.automatic_tone(series))
        ),
        _ => return None,
    })
}

/// The colour the series of `index` is drawn in, as a fill.
pub(super) fn drawn_fill(chart: &Chart, index: u32) -> String {
    let at = chart.series_at(index);
    let color = at.map(|(p, n)| {
        let plot = &chart.plots[p];
        chart.drawn_color(plot, &plot.series[n])
    });
    match color {
        Some(rgb) if rgb != chart.automatic_color(index) => {
            super::edits::solid(rgb, &chart.accents)
        }
        _ => super::edits::toned(chart.automatic_tone(index)),
    }
}

/// Says of a plot of lines that it has markers, as Excel does once one of
/// its series has: `kids` are the plot's. Not where another series would
/// take them, one that does not say.
fn mark_plot(kids: &mut Vec<Child>, chart: &Chart, index: u32, decls: &str) {
    let lines = chart
        .series_at(index)
        .is_some_and(|(plot, _)| matches!(chart.plots[plot].kind, PlotKind::Line { .. }));
    let mut series = kids.iter().filter(|k| local(&k.name) == "ser");
    if !lines
        || find(kids, "marker").is_some()
        || !series.all(|k| find(&children(&k.xml), "marker").is_some())
    {
        return;
    }
    let before = [
        "grouping",
        "varyColors",
        "ser",
        "dLbls",
        "dropLines",
        "hiLowLines",
        "upDownBars",
    ];
    let at = after(kids, &before, 0);
    let el = declared(r#"<c:marker val="1"/>"#, decls);
    kids.insert(at, child("c:marker", el));
}

/// The text typed in the title `kids` are the children of, in the look
/// `theirs` with nothing of its own.
fn plain_title(kids: &mut Vec<Child>, theirs: &[Child], decls: &str) {
    if let Some(tx) = find(kids, "tx") {
        let mut xml = kids[tx].xml.clone();
        let mut from = 0;
        while let Some(at) = xml[from..].find("<a:rPr").map(|at| from + at) {
            let Some(end) = xml[at..].find('>').map(|end| at + end + 1) else {
                break;
            };
            let end = if xml[..end].ends_with("/>") {
                end
            } else {
                match xml[end..].find("</a:rPr>") {
                    Some(close) => end + close + "</a:rPr>".len(),
                    None => break,
                }
            };
            let language = Tag::parse(&xml[at..end]).and_then(|t| t.get("lang"));
            let plain = match language {
                Some(lang) => format!(r#"<a:rPr lang="{}"/>"#, esc(&lang)),
                None => "<a:rPr/>".to_owned(),
            };
            xml.replace_range(at..end, &plain);
            from = at + plain.len();
        }
        kids[tx].xml = xml;
    }
    let inner: String = kids.iter().map(|k| k.xml.as_str()).collect();
    let look: Vec<Child> = theirs
        .iter()
        .filter(|k| matches!(local(&k.name), "spPr" | "txPr"))
        .cloned()
        .collect();
    let title = format!("<c:title>{inner}</c:title>");
    if let Some(title) = restyle_title(&title, &look, decls) {
        *kids = children(&title);
    }
}

/// `xml`, a chart's part, with what was set by hand on the parts of
/// `chart` written into it; `None` when nothing was, or nothing of it has
/// a place in the part. `styled` gives the part in the chart's style,
/// for the parts put back as the style has them.
pub(super) fn apply(
    xml: &str,
    chart: &Chart,
    styled: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    if chart.formats.is_empty() {
        return None;
    }
    let decls = namespaces(xml);
    let decls = decls.as_str();
    let mut doc = Doc::parse(xml)?;
    // The chart in its style, the parts put back having nothing of their
    // own there: what a style says nothing of gets the look Excel adds it
    // in.
    let in_style = chart
        .formats
        .iter()
        .any(|(_, f)| f.reset)
        .then(|| {
            let mut bare = Doc::parse(xml)?;
            for (part, format) in &chart.formats {
                let lines = matches!(
                    part,
                    Part::DataTable
                        | Part::Gridlines { .. }
                        | Part::DropLines
                        | Part::SeriesLines
                        | Part::HighLowLines
                        | Part::UpBars
                        | Part::DownBars
                );
                if let Some((steps, _)) = way(*part).filter(|_| format.reset && lines) {
                    changed(&mut bare.children, &steps, chart, &|kids| {
                        kids.retain(|k| !matches!(local(&k.name), "spPr" | "txPr"));
                    });
                }
            }
            Doc::parse(&styled(&bare.to_xml())?)
        })
        .flatten();
    let mut any = false;
    // The points and the labels of each series that are not put back in
    // their style.
    let mut points: HashMap<u32, HashMap<u32, &PartFormat>> = HashMap::new();
    let mut labels: HashMap<u32, HashMap<u32, &PartFormat>> = HashMap::new();
    for (part, format) in &chart.formats {
        let (of, series, point) = match part {
            Part::Point { series, point } => (&mut points, series, point),
            Part::DataLabel { series, point } => (&mut labels, series, point),
            _ => continue,
        };
        if !format.reset {
            of.entry(*series).or_default().insert(*point, format);
        }
    }
    for (part, format) in &chart.formats {
        let Some((mut steps, order)) = way(*part) else {
            continue;
        };
        if let Part::Point { series, .. } = part
            && !format.reset
        {
            if let Some(of) = points.remove(series) {
                steps.pop();
                any |= changed(&mut doc.children, &steps, chart, &|kids| {
                    let start = SERIES.iter().position(|n| *n == "dPt").unwrap_or(0);
                    let start = after(kids, &SERIES[..start], 0);
                    let change = |kids: &mut Vec<Child>, format: &PartFormat| {
                        put_shape(kids, format, order, &chart.accents, decls);
                    };
                    change_numbered(kids, ("dPt", start), &of, &new_point, &change);
                });
            }
            continue;
        }
        // After the others, whose look they start from.
        if matches!(part, Part::DataLabel { .. }) && !format.reset {
            continue;
        }
        if let Some(last) = steps.last_mut()
            && let Step::Label(point) = *last
        {
            *last = Step::Dressed(point);
        }
        // What the style has of the part: its shape and its text.
        let theirs: Option<Vec<Child>> = match (&in_style, format.reset) {
            (Some(styled), true) if steps.is_empty() => Some(styled.children.clone()),
            // A chart put in its style keeps the labels it has: theirs
            // are as Excel gives a series its labels.
            (Some(_), true) if default_look(chart, *part).is_some() => {
                default_look(chart, *part).map(|look| children(&format!("<c:look>{look}</c:look>")))
            }
            // One in the look the others have.
            (Some(_), true) if matches!(part, Part::LegendEntry(_)) => {
                reached(&doc.children, &steps[..steps.len() - 1], chart).map(|el| {
                    let mut kids = children(&el);
                    kids.retain(|k| local(&k.name) == "txPr");
                    kids
                })
            }
            (Some(styled), true) if matches!(part, Part::Point { .. }) => {
                reached(&styled.children, &steps, chart)
                    .or_else(|| reached(&styled.children, &steps[..steps.len() - 1], chart))
                    .map(|el| children(&el))
            }
            (Some(styled), true) => {
                reached(&styled.children, &steps, chart).map(|el| children(&el))
            }
            _ => None,
        };
        any |= changed(&mut doc.children, &steps, chart, &|kids| {
            if let Some(theirs) = &theirs {
                put(kids, &["spPr", "txPr"], theirs, order, decls);
                if matches!(part, Part::Title | Part::AxisTitle(_)) {
                    plain_title(kids, theirs, decls);
                }
            }
            if format.shapes() {
                put_shape(kids, format, order, &chart.accents, decls);
            }
            if format.letters() {
                letters(kids, order, format, decls);
            }
            if let (Part::Series(index), true) = (part, format.marker != MarkerFormat::default()) {
                let made = drawn_fill(chart, *index);
                markers(kids, &format.marker, &made, &chart.accents, decls);
            }
        });
        if let Part::Series(index) = part
            && format.marker != MarkerFormat::default()
        {
            changed(
                &mut doc.children,
                &steps[..steps.len() - 1],
                chart,
                &|kids| {
                    mark_plot(kids, chart, *index, decls);
                },
            );
        }
    }
    for (series, of) in labels {
        // Any point: the way to them all.
        let one = Part::DataLabel { series, point: 0 };
        let Some((mut steps, order)) = way(one) else {
            continue;
        };
        steps.pop();
        any |= changed(&mut doc.children, &steps, chart, &|kids| {
            let theirs = looks_of(kids);
            let change = |kids: &mut Vec<Child>, format: &PartFormat| {
                dress_label(kids, &theirs);
                if format.shapes() {
                    put_shape(kids, format, order, &chart.accents, decls);
                }
                if format.letters() {
                    letters(kids, order, format, decls);
                }
            };
            change_numbered(kids, ("dLbl", 0), &of, &new_label, &change);
        });
    }
    any.then(|| doc.to_xml())
}
