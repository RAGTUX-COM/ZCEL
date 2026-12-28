//! Where the parts of a chart were put by hand
//! ([`Chart::places`](zcel_core::chart::Chart::places)), read from and
//! written into the `c:layout` of each as Excel 365 writes it when one is
//! dragged (`chart-part-layouts.xlsx`): a title at its corner, the legend
//! and the plot area at theirs with their size, a data label by how far it
//! is from where it would be, all in shares of the chart.

use zcel_core::chart::{Along, Chart, Part, Place};

use super::super::Doc;
use super::formats::{changed, way};
use super::styles::put;
use super::{child, declared, namespaces, num};
use crate::charts::Node;

/// The most shares of the chart a part is from its corner, or large.
const FURTHEST: f64 = 100.;

/// The place `node`, the element of a part, says it has.
fn place(node: &Node, part: Part) -> Option<Place> {
    let layout = node.at(&["layout", "manualLayout"])?;
    // One further off than any part is put is no place.
    let number = |name: &str| {
        let share = layout.val(name)?.parse::<f64>().ok()?;
        (share.abs() <= FURTHEST).then_some(share)
    };
    let edge = |name: &str| layout.val(name) == Some("edge");
    let along = |name: &str, mode: &str| {
        let share = number(name).unwrap_or(0.);
        if edge(mode) {
            Along::At(share)
        } else {
            Along::By(share)
        }
    };
    let (x, y) = (along("x", "xMode"), along("y", "yMode"));
    // A width can be given as where its far side is.
    let long = |name: &str, mode: &str, from: Along| {
        let share = number(name)?;
        Some(match from {
            Along::At(at) if edge(mode) => share - at,
            _ => share,
        })
    };
    let size = part
        .sizes()
        .then(|| long("w", "wMode", x).zip(long("h", "hMode", y)))
        .flatten()
        .filter(|(w, h)| *w > 0. && *h > 0.);
    let area = part == Part::PlotArea;
    // A plot area is where its file says or where the layout has it.
    let whole = size.is_some() && matches!((x, y), (Along::At(_), Along::At(_)));
    (!area || whole).then_some(Place {
        x,
        y,
        size,
        outer: area && layout.val("layoutTarget") != Some("inner"),
    })
}

/// Reads the places of the parts of `chart` from `space`, its part; `axes`
/// are the nodes of its axes, in the order of [`Chart::axes`].
pub(crate) fn read(space: &Node, chart: &mut Chart, axes: [Option<&Node>; 4]) {
    let mut found: Vec<(Part, Place)> = Vec::new();
    let mut take = |part: Part, node: Option<&Node>| {
        found.extend(node.and_then(|n| place(n, part)).map(|p| (part, p)));
    };
    let of = |name: &str| space.at(&["chart", name]);
    take(Part::PlotArea, of("plotArea"));
    take(Part::Title, of("title"));
    take(Part::Legend, of("legend"));
    for (n, axis) in axes.into_iter().enumerate() {
        take(Part::AxisTitle(n), axis.and_then(|a| a.child("title")));
    }
    let series = of("plotArea")
        .into_iter()
        .flat_map(|a| &a.children)
        .filter(|n| n.name.ends_with("Chart"))
        .flat_map(|n| n.all("ser"));
    for ser in series {
        let index = |n: &Node| n.val("idx").and_then(|i| i.parse::<u32>().ok());
        let Some(series) = index(ser) else {
            continue;
        };
        for label in ser.child("dLbls").into_iter().flat_map(|l| l.all("dLbl")) {
            if let Some(point) = index(label) {
                take(Part::DataLabel { series, point }, Some(label));
            }
        }
        for (n, trend) in ser.all("trendline").enumerate() {
            let part = Part::TrendlineLabel {
                series,
                n: n as u32,
            };
            take(part, trend.child("trendlineLbl"));
        }
    }
    for (part, place) in found {
        if chart.has_part(part) {
            chart.set_place(part, Some(place));
        }
    }
}

/// The `c:layout` of a part at `place`.
fn layout(place: &Place, part: Part) -> String {
    let mut out = "<c:layout><c:manualLayout>".to_owned();
    if part == Part::PlotArea && !place.outer {
        out += r#"<c:layoutTarget val="inner"/>"#;
    }
    for (name, along) in [("xMode", place.x), ("yMode", place.y)] {
        if let Along::At(_) = along {
            out += &format!(r#"<c:{name} val="edge"/>"#);
        }
    }
    let share = |along: Along| match along {
        Along::At(v) | Along::By(v) => v,
    };
    let mut numbers = vec![("x", share(place.x)), ("y", share(place.y))];
    if let Some((w, h)) = place.size {
        numbers.extend([("w", w), ("h", h)]);
    }
    for (name, value) in numbers {
        out += &format!(r#"<c:{name} val="{}"/>"#, num(value));
    }
    out + "</c:manualLayout></c:layout>"
}

/// `xml`, a chart's part, with the parts of `chart` where they were put;
/// `None` when they are there.
pub(super) fn apply(xml: &str, chart: &Chart) -> Option<String> {
    let was = crate::charts::read_like(xml, chart)?;
    if was.places == chart.places {
        return None;
    }
    let mut parts: Vec<Part> = [&was.places, &chart.places]
        .into_iter()
        .flatten()
        .map(|(part, _)| *part)
        .filter(|part| was.place(*part) != chart.place(*part))
        .collect();
    parts.sort_unstable();
    parts.dedup();
    let decls = namespaces(xml);
    let mut doc = Doc::parse(xml)?;
    let mut any = false;
    for part in parts {
        let place = chart.place(part);
        let Some((steps, order)) = way(part) else {
            continue;
        };
        let el = match place {
            Some(place) => layout(place, part),
            None => "<c:layout/>".to_owned(),
        };
        let el = child("c:layout", declared(&el, &decls));
        any |= changed(&mut doc.children, &steps, chart, &|kids| {
            put(kids, &["layout"], std::slice::from_ref(&el), order, "");
        });
    }
    any.then(|| doc.to_xml())
}
