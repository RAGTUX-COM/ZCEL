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
//! `edits.rs` write.

use zcel_core::chart::{Chart, Part, PartFormat};

use super::super::{Child, Doc, Tag, children, local};
use super::edits::{FILLS, after, find, index_of, primary_axes, secondary_axes};
use super::looks::DATA_LABELS;
use super::styles::{AXIS, CHART_SPACE, LABELS, LEGEND, PLOT_AREA, SERIES, TITLE, put};
use super::{child, declared, namespaces, rebuilt};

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
const TREND_LABEL: &[&str] = &["layout", "tx", "numFmt", "spPr", "txPr", "extLst"];

/// Where `part` is in a chart's part, from its root, and the order of
/// the elements it holds.
pub(super) fn way(part: Part) -> Option<(Vec<Step>, &'static [&'static str])> {
    use Step::{Axis, Label, Named, PlotOf, PlotWith, Series, Trendline};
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
        Part::HighLowLines => (
            within(&[PlotWith("hiLowLines"), Named("hiLowLines")]),
            ONLY_SHAPE,
        ),
        _ => return None,
    })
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
            Self::Label(point) => kids
                .iter()
                .position(|k| local(&k.name) == "dLbl" && index_of(&k.xml) == Some(point)),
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
    let same: String = kids
        .iter()
        .filter(|k| {
            let name = local(&k.name);
            matches!(name, "numFmt" | "dLblPos" | "separator")
                || (name.starts_with("show") && name != "showLeaderLines")
        })
        .map(|k| k.xml.as_str())
        .collect();
    let prefix = kids
        .first()
        .and_then(|k| k.name.split_once(':'))
        .map_or("c", |(prefix, _)| prefix);
    let xml = format!(r#"<{prefix}:dLbl><{prefix}:idx val="{point}"/>{same}</{prefix}:dLbl>"#);
    let before =
        |k: &Child| local(&k.name) == "dLbl" && index_of(&k.xml).is_some_and(|index| index < point);
    let at = kids.iter().rposition(before).map_or(0, |i| i + 1);
    kids.insert(at, child(&format!("{prefix}:dLbl"), xml));
    at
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
        (None, Step::Label(point)) => add_label(kids, point),
        (None, _) => return false,
    };
    let mut inner = children(&kids[at].xml);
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

fn color(rgb: u32) -> String {
    format!(
        r#"<a:solidFill><a:srgbClr val="{:06X}"/></a:solidFill>"#,
        rgb & 0xFF_FFFF
    )
}

/// `kids` with their fill made `fill` (no fill for `None`), put at `at`
/// where they had none.
fn set_fill(kids: &mut Vec<Child>, fill: Option<u32>, at: usize, decls: &str) {
    let was = kids.iter().position(|k| FILLS.contains(&local(&k.name)));
    let at = was.unwrap_or(at);
    if let Some(was) = was {
        kids.remove(was);
    }
    let el = match fill {
        Some(rgb) => child("a:solidFill", declared(&color(rgb), decls)),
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
    match format.line {
        Some(line) => set_fill(&mut kids, line, 0, decls),
        // A weight or dashes given to no line make one, in black.
        None if unseen && (format.weight.is_some() || format.dash.is_some()) => {
            set_fill(&mut kids, Some(0), 0, decls);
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
fn shape(sp: Option<&str>, format: &PartFormat, decls: &str) -> Option<String> {
    let xml = sp.map_or_else(|| declared("<c:spPr/>", decls), str::to_owned);
    let mut kids = children(&xml);
    let geometry = ["xfrm", "custGeom", "prstGeom"];
    if let Some(fill) = format.fill {
        let at = after(&kids, &geometry, 0);
        set_fill(&mut kids, fill, at, decls);
    }
    if format.line.is_some() || format.weight.is_some() || format.dash.is_some() {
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
    rebuilt(&xml, &kids)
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
    if let Some(rgb) = format.color {
        let at = after(&kids, &["ln"], 0);
        set_fill(&mut kids, Some(rgb), at, "");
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

/// The children of a part's element with what `format` says of its text:
/// in its text properties and, for a title that says its text itself, in
/// that text.
fn letters(kids: &mut Vec<Child>, order: &[&str], format: &PartFormat, decls: &str) {
    let mut found = 0;
    for name in ["tx", "txPr"] {
        if let Some(i) = find(kids, name) {
            let (xml, count) = runs(&kids[i].xml, format);
            kids[i].xml = xml;
            found += count;
        }
    }
    // A title whose text is typed in it takes its look from that text.
    let typed = find(kids, "tx").is_some_and(|i| kids[i].xml.contains(":rich"));
    if found == 0 {
        let (xml, _) = runs(PLAIN_TEXT, format);
        if typed {
            // Its runs say nothing of how they look: the paragraphs do.
            if let Some(i) = find(kids, "tx") {
                let props = xml
                    .find("<a:pPr>")
                    .zip(xml.find("</a:pPr>"))
                    .map(|(from, to)| &xml[from..to + "</a:pPr>".len()]);
                if let Some(props) = props {
                    kids[i].xml = kids[i]
                        .xml
                        .replace("<a:p><a:r>", &format!("<a:p>{props}<a:r>"));
                }
            }
        } else {
            let el = child("c:txPr", declared(&xml, decls));
            put(kids, &["txPr"], &[el], order, "");
        }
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
    let in_style = chart
        .formats
        .iter()
        .any(|(_, f)| f.reset)
        .then(|| styled(xml))
        .flatten()
        .and_then(|xml| Doc::parse(&xml));
    let mut any = false;
    for (part, format) in &chart.formats {
        let Some((steps, order)) = way(*part) else {
            continue;
        };
        // What the style has of the part: its shape and its text.
        let theirs: Option<Vec<Child>> = match (&in_style, format.reset) {
            (Some(styled), true) if steps.is_empty() => Some(styled.children.clone()),
            // A chart put in its style keeps the labels it has: theirs
            // are as Excel gives a series its labels.
            (Some(_), true) if matches!(part, Part::DataLabels(_)) => {
                Some(children(&format!("<c:look>{DATA_LABELS}</c:look>")))
            }
            (Some(styled), true) => {
                reached(&styled.children, &steps, chart).map(|el| children(&el))
            }
            _ => None,
        };
        any |= changed(&mut doc.children, &steps, chart, &|kids| {
            if let Some(theirs) = &theirs {
                put(kids, &["spPr", "txPr"], theirs, order, decls);
            }
            if format.shapes() {
                let was = find(kids, "spPr").map(|i| kids[i].xml.clone());
                if let Some(sp) = shape(was.as_deref(), format, decls) {
                    put(kids, &["spPr"], &[child("c:spPr", sp)], order, "");
                }
            }
            if format.letters() {
                letters(kids, order, format, decls);
            }
        });
    }
    any.then(|| doc.to_xml())
}
