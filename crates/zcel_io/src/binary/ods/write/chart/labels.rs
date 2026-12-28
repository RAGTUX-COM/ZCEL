//! The labels of the points of a series, its trendlines and its error
//! bars.

use std::collections::{BTreeMap, HashSet};
use std::fmt::Write;

use zcel_core::NumberFormat;
use zcel_core::chart::{self as model, Datum, LabelField, LabelPiece};

use super::super::super::super::model::attr;
use super::super::super::super::xml::Node;
use super::super::rules::{local, part};
use super::super::{inches, paragraphs};
use super::paint::{Letters, turned};
use super::{
    CALLOUTS, Document, FROM_CELLS, LOOKS, MORE, MOVED, SETTINGS, all, extension, flag, number, val,
};

/// The most points of a series that are written one by one: as many as a
/// chart in Excel shows.
pub(super) const MOST_POINTS: usize = 32_000;

/// The labels of a series, for those of its points to be told from.
#[derive(Default)]
pub(super) struct Labels {
    /// What the style of the series says of them, for one of its points.
    pub settings: String,
    pub inside: String,
    pub letters: String,
    pub format: Option<String>,
    /// The element that says how their boxes look.
    pub frame: String,
    /// What is said of single points.
    pub points: BTreeMap<usize, Point>,
}

/// The label of one point.
#[derive(Default, Clone)]
pub(super) struct Point {
    pub settings: String,
    pub inside: String,
    pub letters: String,
    pub format: Option<String>,
    /// The element with its box and its words.
    pub element: String,
    /// What the point itself says of where it is.
    pub place: String,
}

/// What a label says of itself.
struct Said {
    settings: String,
    inside: String,
    format: Option<String>,
}

impl Document<'_, '_> {
    /// What the group of settings in `node`, a `dLbls` or a `dLbl`, says.
    fn label(&mut self, node: &Node) -> Said {
        let shown = match (flag(node, "showVal"), flag(node, "showPercent")) {
            (true, true) => "value-and-percentage",
            (true, false) => "value",
            (false, true) => "percentage",
            (false, false) => "none",
        };
        if flag(node, "showBubbleSize") {
            self.lost.add(SETTINGS);
        }
        let mut settings = attr("chart:data-label-number", shown);
        settings += &attr("chart:data-label-text", flag(node, "showCatName"));
        settings += &attr("chart:data-label-symbol", flag(node, "showLegendKey"));
        settings += &attr("chart:data-label-series", flag(node, "showSerName"));
        let place = match val(node, "dLblPos") {
            Some("ctr") => "center",
            Some("inEnd") => "inside",
            Some("inBase") => "near-origin",
            Some("outEnd") => "outside",
            Some("bestFit") => "avoid-overlap",
            Some("t") => "top",
            Some("b") => "bottom",
            Some("l") => "left",
            Some("r") => "right",
            _ => "",
        };
        if !place.is_empty() {
            settings += &attr("chart:label-position", place);
        }
        settings += &turned(node);
        let format = self.format(node);
        if format.is_some() {
            settings += r#" chart:link-data-style-to-source="false""#;
        }
        let inside = part(node, "separator").map_or_else(String::new, |s| {
            format!(
                "<chart:label-separator>{}</chart:label-separator>",
                paragraphs(&s.text())
            )
        });
        if extension(node, "spPr")
            .and_then(|s| part(s, "prstGeom"))
            .and_then(|g| g.get("prst"))
            .is_some_and(|form| form != "rect")
        {
            self.lost.add(CALLOUTS);
        }
        Said {
            settings,
            inside,
            format,
        }
    }

    /// The labels of `series`, a `ser` of `plot`; `read` is what zcel makes
    /// of it.
    pub(super) fn labels(
        &mut self,
        plot: &Node,
        series: &Node,
        read: Option<&model::Series>,
        base: &Letters,
        pie: bool,
    ) -> Labels {
        let mut out = Labels::default();
        let own = part(series, "dLbls");
        let of_plot = part(plot, "dLbls").filter(|l| own.is_none() && shows(l));
        let Some(node) = own.or(of_plot).filter(|l| !flag(l, "delete")) else {
            return out;
        };
        let detail = read.and_then(|s| s.detail.labels.as_ref());
        let from_cells = detail.is_some_and(|l| l.from_cells && l.cells.is_some());
        if !shows(node) && detail.is_none() && all(node, "dLbl").next().is_none() {
            return out;
        }
        let said = self.label(node);
        let letters = self.letters_of(node, base);
        let frame = self.shape(node, None, None);
        let style = self.style(&(frame.clone() + &letters.properties()));
        out.frame = format!("<chart:data-label{}/>", attr("chart:style-name", style));
        out.settings = said.settings;
        // Those that say cells alone are seen where they say something.
        let alone = from_cells && !shows(node);
        if alone {
            out.settings = out.settings.replacen(
                r#"data-label-number="none""#,
                r#"data-label-number="value""#,
                1,
            );
        }
        out.inside = said.inside;
        out.letters = letters.properties();
        out.format = said.format;
        let mut nodes: BTreeMap<usize, &Node> = BTreeMap::new();
        for label in all(node, "dLbl") {
            if let Some(at) = val(label, "idx").and_then(|i| i.parse().ok()) {
                nodes.entry(at).or_insert(label);
            }
        }
        // A label that says cells says their text here, each its own.
        let mut wanted: HashSet<usize> = nodes.keys().copied().collect();
        if from_cells {
            self.lost.add(FROM_CELLS);
            let count = read
                .and_then(|s| s.values.as_ref())
                .map_or(0, |v| v.cached.len());
            wanted.extend(0..count.min(MOST_POINTS));
        }
        if wanted.iter().any(|at| *at >= MOST_POINTS) {
            self.lost.add(MORE);
            wanted.retain(|at| *at < MOST_POINTS);
        }
        let mut wanted: Vec<usize> = wanted.into_iter().collect();
        wanted.sort_unstable();
        let words = Words::new(read, pie);
        for at in wanted {
            let label = nodes.get(&at).copied();
            if label.is_some_and(|l| flag(l, "delete")) {
                out.points.insert(at, hidden(&out.letters));
                continue;
            }
            let mut point = Point {
                settings: out.settings.clone(),
                inside: out.inside.clone(),
                letters: out.letters.clone(),
                format: out.format.clone(),
                ..Point::default()
            };
            let mut place = String::new();
            let mut style = frame.clone() + &out.letters;
            if let Some(label) = label {
                let said = self.label(label);
                point.settings = said.settings;
                point.inside = said.inside;
                point.format = said.format;
                let own = self.letters_of(label, &letters);
                point.letters = own.properties();
                let frame = if part(label, "spPr").is_some() {
                    self.shape(label, None, None)
                } else {
                    frame.clone()
                };
                style = frame + &point.letters;
                (place, point.place) = self.label_place(label);
            }
            let index = at as u32;
            let own = detail.and_then(|l| model::of_point(&l.own, index));
            // One with a node of its own says cells where that says so.
            let cells = from_cells && label.is_none_or(says_cells);
            if cells && !point.settings.contains(r#"="true""#) {
                point.settings = point.settings.replacen(
                    r#"data-label-number="none""#,
                    r#"data-label-number="value""#,
                    1,
                );
            }
            let text = match own {
                Some(pieces) => Some(words.of(pieces, index)),
                None if cells => detail.map(|l| words.fields(l, index)),
                None => None,
            };
            if own.is_some_and(|o| {
                o.iter()
                    .any(|p| matches!(p, LabelPiece::Field(LabelField::Cells)))
            }) {
                self.lost.add(FROM_CELLS);
            }
            if cells && text.as_ref().is_some_and(String::is_empty) {
                out.points.insert(at, hidden(&out.letters));
                continue;
            }
            let moved = if place.is_empty() { "true" } else { "false" };
            let style = self.style(&format!(
                r#"<style:chart-properties chart:auto-position="{moved}"/>{style}"#
            ));
            let text = text.map_or_else(String::new, |t| paragraphs(&t));
            point.element = format!(
                "<chart:data-label{}{place}>{text}</chart:data-label>",
                attr("chart:style-name", style)
            );
            out.points.insert(at, point);
        }
        out
    }

    /// Where a label was moved to: what is said in its element, for one at
    /// a place in the chart, and in its point's, for one that is so far
    /// from where it would be. Only LibreOffice reads the last.
    fn label_place(&mut self, label: &Node) -> (String, String) {
        let none = || (String::new(), String::new());
        let Some(layout) = part(label, "layout").and_then(|l| part(l, "manualLayout")) else {
            return none();
        };
        let edge = |name: &str| val(layout, name) == Some("edge");
        if edge("xMode") && edge("yMode") {
            return (self.place(label, false).0, String::new());
        }
        if edge("xMode") || edge("yMode") {
            self.lost.add(MOVED);
            return none();
        }
        let (x, y) = (number(layout, "x"), number(layout, "y"));
        if x.is_none() && y.is_none() {
            return none();
        }
        let place = attr("loext:custom-label-pos-x", x.unwrap_or(0.))
            + &attr("loext:custom-label-pos-y", y.unwrap_or(0.));
        (String::new(), place)
    }

    /// The trendlines of `series`.
    pub(super) fn trendlines(&mut self, series: &Node, base: &Letters) -> String {
        let mut out = String::new();
        // Excel has room for no more.
        for trend in all(series, "trendline").take(255) {
            let kind = match val(trend, "trendlineType") {
                Some("exp") => "exponential",
                Some("log") => "logarithmic",
                Some("poly") => "polynomial",
                Some("power") => "power",
                Some("movingAvg") => "moving-average",
                _ => "linear",
            };
            let mut says = attr("chart:regression-type", kind);
            if let Some(name) = part(trend, "name").map(Node::text) {
                says += &attr("chart:regression-name", name);
            }
            if kind == "polynomial" {
                let order = val(trend, "order").unwrap_or("2");
                says += &attr("chart:regression-max-degree", order);
            }
            if kind == "moving-average" {
                let period = val(trend, "period").unwrap_or("2");
                says += &attr("chart:regression-period", period);
                says += r#" chart:regression-moving-type="prior""#;
            }
            if let Some(at) = number(trend, "intercept") {
                says += r#" chart:regression-force-intercept="true""#;
                says += &attr("chart:regression-intercept-value", at);
            }
            for way in ["forward", "backward"] {
                if let Some(by) = number(trend, way).filter(|by| *by != 0.) {
                    says += &attr(&format!("loext:regression-extrapolate-{way}"), by);
                }
            }
            let look = self.shape(trend, None, Some(("#000000", 9525)));
            let style = self.style(&format!("<style:chart-properties{says}/>{look}"));
            let _ = write!(
                out,
                "<chart:regression-curve{}>",
                attr("chart:style-name", style)
            );
            let (equation, square) = (flag(trend, "dispEq"), flag(trend, "dispRSqr"));
            if equation || square {
                let none = Node::default();
                let label = part(trend, "trendlineLbl").unwrap_or(&none);
                if part(label, "tx").is_some() {
                    self.lost.add(SETTINGS);
                }
                let (place, moved) = self.place(label, false);
                let format = self.format(label);
                let inside = format!(
                    r#"<style:chart-properties chart:auto-position="{}"{}/>"#,
                    !moved,
                    turned(label)
                ) + &self.shape(label, None, None)
                    + &self.letters(label, base);
                let style = self.style_as(&inside, format.as_deref());
                let _ = write!(
                    out,
                    r#"<chart:equation chart:automatic-content="true" chart:display-equation="{equation}" chart:display-r-square="{square}"{}{place}/>"#,
                    attr("chart:style-name", style)
                );
            }
            out += "</chart:regression-curve>";
        }
        out
    }

    /// The error bars of `series`: what its own style says of those along
    /// the values, which is where Excel looks, and the elements for all.
    pub(super) fn error_bars(&mut self, series: &Node) -> (String, String) {
        let (mut own, mut out) = (String::new(), String::new());
        // Excel takes the last ones for those along the values.
        let mut every: Vec<&Node> = all(series, "errBars").take(2).collect();
        every.sort_by_key(|bars| val(bars, "errDir") != Some("x"));
        for bars in every {
            // Ones as long as cells say, and of none.
            let of_cells = val(bars, "errValType") == Some("cust");
            if of_cells && part(bars, "plus").or(part(bars, "minus")).is_none() {
                continue;
            }
            let along_x = val(bars, "errDir") == Some("x");
            let amount = number(bars, "val").unwrap_or(1.);
            let mut says = match val(bars, "errValType") {
                Some("percentage") => {
                    attr("chart:error-category", "percentage")
                        + &attr("chart:error-percentage", amount)
                }
                Some("stdDev") => {
                    let mut says = attr("chart:error-category", "standard-deviation");
                    if amount != 1. {
                        says += &attr("loext:error-standard-weight", amount);
                    }
                    says
                }
                Some("stdErr") => attr("chart:error-category", "standard-error"),
                Some("cust") => {
                    let mut says = attr("chart:error-category", "cell-range");
                    for (name, way) in [("plus", "upper"), ("minus", "lower")] {
                        let cells = part(bars, name).and_then(|n| self.cells(n));
                        if let Some(cells) = cells {
                            says += &attr(&format!("chart:error-{way}-range"), cells);
                        }
                    }
                    says
                }
                _ => {
                    attr("chart:error-category", "constant")
                        + &attr("chart:error-lower-limit", amount)
                        + &attr("chart:error-upper-limit", amount)
                }
            };
            let way = val(bars, "errBarType").unwrap_or("both");
            says += &attr("chart:error-upper-indicator", way != "minus");
            says += &attr("chart:error-lower-indicator", way != "plus");
            if flag(bars, "noEndCap") {
                self.lost.add(LOOKS);
            }
            let look = self.shape(bars, None, Some(("#000000", 9525)));
            let style = self.style(&format!("<style:chart-properties{says}/>{look}"));
            let _ = write!(
                out,
                "<chart:error-indicator{}{}/>",
                attr("chart:dimension", if along_x { "x" } else { "y" }),
                attr("chart:style-name", style)
            );
            if !along_x {
                own = says;
            }
        }
        (own, out)
    }
}

/// What the style of a point says whose label is taken away.
const HIDDEN: &str = r#" chart:data-label-number="none" chart:data-label-text="false" chart:data-label-symbol="false" chart:data-label-series="false""#;

fn hidden(letters: &str) -> Point {
    Point {
        settings: HIDDEN.into(),
        letters: letters.to_owned(),
        ..Point::default()
    }
}

/// Whether labels say anything.
fn shows(node: &Node) -> bool {
    node.nodes()
        .filter(|n| local(n).starts_with("show"))
        .any(|n| {
            local(n) != "showLegendKey"
                && local(n) != "showLeaderLines"
                && !matches!(n.get("val"), Some("0" | "false"))
        })
}

fn says_cells(label: &Node) -> bool {
    extension(label, "showDataLabelsRange")
        .is_some_and(|n| !matches!(n.get("val"), Some("0" | "false")))
}

/// What labels say of the points of a series, worked out.
struct Words<'a> {
    series: Option<&'a model::Series>,
    format: Option<NumberFormat>,
    /// What all values are together, for the share of each.
    whole: f64,
    /// What stands between two parts, where nothing says so.
    between: &'static str,
}

impl<'a> Words<'a> {
    fn new(series: Option<&'a model::Series>, pie: bool) -> Self {
        let values = series.and_then(|s| s.values.as_ref());
        let detail = series.and_then(|s| s.detail.labels.as_ref());
        let format = detail
            .and_then(|l| l.format.as_ref())
            .or_else(|| values.and_then(|v| v.format.as_ref()));
        let whole = values.map_or(0., |v| {
            let numbers = v.cached.iter().map(|d| match d {
                Some(Datum::Number(n)) => n.max(0.),
                _ => 0.,
            });
            numbers.sum()
        });
        Self {
            series,
            format: format.map(|f| NumberFormat::new(f.clone())),
            whole,
            between: if pie { "\n" } else { ", " },
        }
    }

    fn field(&self, field: LabelField, point: u32) -> String {
        let Some(series) = self.series else {
            return String::new();
        };
        let at = |source: Option<&model::Source>| {
            source
                .and_then(|s| s.cached.get(point as usize))
                .and_then(Option::as_ref)
                .cloned()
        };
        let plain = |datum: Option<Datum>| match datum {
            Some(Datum::Number(n)) => zcel_core::format_general(n),
            Some(Datum::Text(text)) => text,
            None => String::new(),
        };
        match field {
            LabelField::Cells => {
                let labels = series.detail.labels.as_ref();
                plain(at(labels.and_then(|l| l.cells.as_ref())))
            }
            LabelField::Series => {
                let name = series.name.as_ref();
                plain(name.and_then(|n| n.cached.iter().flatten().next().cloned()))
            }
            LabelField::Category => plain(at(series.categories.as_ref())),
            LabelField::Value => match (at(series.values.as_ref()), &self.format) {
                (Some(Datum::Number(n)), Some(format)) => format.format(n),
                (datum, _) => plain(datum),
            },
            LabelField::Percent => match at(series.values.as_ref()) {
                Some(Datum::Number(n)) if self.whole > 0. => {
                    NumberFormat::new("0%").format(n.max(0.) / self.whole)
                }
                _ => String::new(),
            },
        }
    }

    fn of(&self, pieces: &[LabelPiece], point: u32) -> String {
        let text = |piece: &LabelPiece| match piece {
            LabelPiece::Text(text) => text.clone(),
            LabelPiece::Field(field) => self.field(*field, point),
        };
        pieces.iter().map(text).collect()
    }

    fn fields(&self, labels: &model::DataLabels, point: u32) -> String {
        let words: Vec<String> = labels
            .fields()
            .map(|f| self.field(f, point))
            .filter(|t| !t.is_empty())
            .collect();
        words.join(labels.separator.as_deref().unwrap_or(self.between))
    }
}

/// A size in points as a length.
pub(super) fn points(size: f64) -> String {
    inches(size / 72.)
}
