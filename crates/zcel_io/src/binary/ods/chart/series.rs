//! A series of a chart: how it and its points look, their labels, and its
//! trendlines and error bars.

use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

use super::super::super::formula::number;
use super::super::super::model::text_value;
use super::super::super::xml::Node;
use super::{Kind, LOOKS, MORE, Of, Styles, Table, words};

/// The most points of a series that have a look or a label of their own:
/// as many as Excel shows.
const MOST_POINTS: usize = 32_000;

pub(super) struct Context<'a> {
    pub chart: &'a Node,
    pub area: &'a Node,
    pub styles: &'a Styles<'a>,
    pub table: &'a Table<'a>,
    pub kind: Kind,
    pub solid: bool,
    /// Its series are laid upon each other.
    pub heaped: bool,
    pub size: (f64, f64),
}

/// What a point has of its own, as its style says it: what goes into its
/// `<c:dPt>`, and into its label.
#[derive(Clone, Default)]
struct Own {
    point: String,
    label: String,
    hidden: bool,
}

impl Context<'_> {
    /// Writes what stands between the name of a series and its values, up
    /// to so many letters of what is said of its points, and says whether
    /// its points are marked.
    pub(super) fn write(&self, series: &Node, out: &mut String, room: usize) -> bool {
        let styles = self.styles;
        let of = if self.is_lined() { Of::Line } else { Of::Shape };
        let shape = styles.shape(series, of);
        *out += &shape;
        if self.kind == Kind::Surface {
            return false;
        }
        if matches!(self.kind, Kind::Bar | Kind::Bubble) {
            *out += r#"<c:invertIfNegative val="0"/>"#;
        }
        let mut marked = false;
        let marker = self.marker(series, series);
        if self.is_lined() {
            marked = !marker.contains(r#"val="none""#);
            *out += &marker;
        }
        if self.kind.is_round()
            && let Some(by) = self.pulled(series).filter(|by| *by > 0)
        {
            let _ = write!(out, r#"<c:explosion val="{by}"/>"#);
        }

        // Points, and the labels that are not as the others.
        let group = self.labels(series, series);
        let mut known: HashMap<&str, Rc<Own>> = HashMap::new();
        let (mut points, mut labels) = (String::new(), String::new());
        let mut at = 0u32;
        let mut full = false;
        for point in series.all("chart:data-point") {
            let count = point.tag.count("chart:repeated");
            let name = styles.name(point);
            let element = point.child("chart:data-label");
            let own = if name.is_empty() {
                Rc::default()
            } else {
                known
                    .entry(name)
                    .or_insert_with(|| Rc::new(self.point(point, series, &shape, &marker, &group)))
                    .clone()
            };
            let said = element.map(|e| self.label(point, element, series, e));
            let said = said.or_else(|| {
                let moved = point.get("loext:custom-label-pos-x").is_some();
                moved.then(|| self.label(point, None, series, point))
            });
            let label = match said.flatten() {
                _ if own.hidden => r#"<c:delete val="1"/>"#.to_owned(),
                Some(label) => label,
                None => own.label.clone(),
            };
            if !own.point.is_empty() || !label.is_empty() {
                for idx in at..at.saturating_add(count) {
                    if idx as usize >= MOST_POINTS || points.len() + labels.len() > room {
                        full = true;
                        break;
                    }
                    if !own.point.is_empty() {
                        let _ = write!(
                            points,
                            r#"<c:dPt><c:idx val="{idx}"/>{}</c:dPt>"#,
                            own.point
                        );
                    }
                    if !label.is_empty() {
                        let _ = write!(labels, r#"<c:dLbl><c:idx val="{idx}"/>{label}</c:dLbl>"#);
                    }
                }
            }
            if full {
                styles.lose(MORE);
                break;
            }
            at = at.saturating_add(count);
        }
        *out += &points;
        if !labels.is_empty() || !group.is_empty() {
            let group = if group.is_empty() {
                Shown::default().after()
            } else {
                group
            };
            let _ = write!(out, "<c:dLbls>{labels}{group}</c:dLbls>");
        }
        let flat = !self.solid && !self.kind.is_round();
        if flat && !matches!(self.kind, Kind::Radar | Kind::FilledRadar) {
            self.trendlines(series, out);
            self.error_bars(series, out);
        }
        marked
    }

    /// Whether it is a line: with depth one is a ribbon, which is filled.
    fn is_lined(&self) -> bool {
        self.kind.is_lined() && !self.solid
    }

    fn pulled(&self, node: &Node) -> Option<u32> {
        let by = self.styles.value(node, "chart:pie-offset")?;
        Some(by.round().clamp(0., 400.) as u32)
    }

    /// What a point says that its series does not.
    fn point(&self, point: &Node, series: &Node, shape: &str, marker: &str, group: &str) -> Own {
        let styles = self.styles;
        let mut out = Own::default();
        let lined = self.is_lined();
        if lined && styles.chart(point, "chart:symbol-type").is_some() {
            let own = self.marker(point, series);
            if own != marker {
                out.point += &own;
            }
        }
        let mut more = String::new();
        if self.kind.is_round()
            && let Some(by) = self.pulled(point)
            && by != self.pulled(series).unwrap_or(0)
        {
            let _ = write!(more, r#"<c:explosion val="{by}"/>"#);
        }
        let own = styles.shape(point, if lined { Of::Line } else { Of::Shape });
        if !own.is_empty() && *own != *shape {
            more += &own;
        }
        if !more.is_empty() || !out.point.is_empty() {
            if !lined {
                out.point += r#"<c:bubble3D val="0"/>"#;
            }
            out.point += &more;
        }
        let label = self.labels(point, series);
        if label.is_empty() {
            out.hidden = !group.is_empty();
        } else if label != group {
            out.label = label;
        }
        out
    }

    /// The marks of a series, or of one of its points.
    fn marker(&self, node: &Node, series: &Node) -> String {
        let styles = self.styles;
        let get = |name: &str| {
            [node, series, self.area, self.chart]
                .iter()
                .find_map(|n| styles.chart(n, name))
        };
        let symbol = match get("chart:symbol-type") {
            None | Some("none") => return r#"<c:marker><c:symbol val="none"/></c:marker>"#.into(),
            Some("named-symbol") => match get("chart:symbol-name") {
                Some("diamond") => "diamond",
                Some("square") => "square",
                Some("arrow-up" | "arrow-down" | "arrow-left" | "arrow-right") => "triangle",
                Some("x" | "bow-tie") => "x",
                Some("asterisk" | "star") => "star",
                Some("plus") => "plus",
                Some("horizontal-bar") => "dash",
                Some("hourglass" | "vertical-bar") => {
                    styles.lose(LOOKS);
                    "dot"
                }
                _ => "circle",
            },
            Some("image") => {
                styles.lose("pictures that mark points of charts");
                ""
            }
            Some(_) => "",
        };
        let mut out = String::from("<c:marker>");
        if !symbol.is_empty() {
            let _ = write!(out, r#"<c:symbol val="{symbol}"/>"#);
            let size = get("chart:symbol-width").and_then(super::inches);
            if let Some(size) = size {
                let size = (size * 72.).round().clamp(2., 72.);
                let _ = write!(out, r#"<c:size val="{size}"/>"#);
            }
        }
        // They have the colour of the series, whatever its place.
        if let Some(color) = styles.line_color(node) {
            let _ = write!(
                out,
                r#"<c:spPr><a:solidFill>{color}</a:solidFill><a:ln w="9525"><a:solidFill>{color}</a:solidFill></a:ln></c:spPr>"#
            );
        }
        if out == "<c:marker>" {
            return String::new();
        }
        out + "</c:marker>"
    }

    /// Where a label can be in a chart of this kind; Excel mends a file
    /// that says another place.
    fn place(&self, place: &str) -> Option<&'static str> {
        let around = matches!(
            self.kind,
            Kind::Line | Kind::Scatter | Kind::Bubble | Kind::Stock
        );
        Some(match (self.kind, place) {
            _ if self.solid && self.kind != Kind::Pie => return None,
            (Kind::Bar | Kind::Pie, "center") => "ctr",
            (Kind::Bar | Kind::Pie, "inside") => "inEnd",
            (Kind::Bar, "near-origin") => "inBase",
            (Kind::Bar, "outside") if !self.heaped => "outEnd",
            (Kind::Pie, "outside") => "outEnd",
            (Kind::Pie, "avoid-overlap") => "bestFit",
            (_, "center") if around => "ctr",
            (_, "top") if around => "t",
            (_, "bottom") if around => "b",
            (_, "left") if around => "l",
            (_, "right") if around => "r",
            _ => return None,
        })
    }

    /// What labels show, and how, for the points of `series` that are as
    /// `node` says; nothing where they show nothing.
    fn labels(&self, node: &Node, series: &Node) -> String {
        let shown = self.shown(node, series);
        if !shown.any() {
            return String::new();
        }
        let look = self.label_look(node, None, series);
        shown.format.clone() + &look + &shown.after()
    }

    fn shown(&self, node: &Node, series: &Node) -> Shown {
        let styles = self.styles;
        let get = |name: &str| {
            [node, series, self.area]
                .iter()
                .find_map(|n| styles.chart(n, name))
        };
        let numbers = get("chart:data-label-number").unwrap_or("none");
        let on = |name: &str| get(name) == Some("true");
        let between = [node, series]
            .iter()
            .find_map(|n| styles.inside(n, "chart:label-separator"))
            .map(|s| {
                let lines: Vec<String> = s.all("text:p").map(words).collect();
                lines.join("\n")
            });
        let percent = matches!(numbers, "percentage" | "value-and-percentage");
        let value = matches!(numbers, "value" | "value-and-percentage");
        let format = styles
            .format(node, percent && !value)
            .or_else(|| styles.format(series, percent && !value));
        Shown {
            value,
            percent,
            text: on("chart:data-label-text"),
            name: on("chart:data-label-series"),
            key: on("chart:data-label-symbol"),
            place: get("chart:label-position").and_then(|p| self.place(p)),
            // Excel's own.
            between: between.filter(|b| b != ", " && b.chars().count() <= 255),
            format: format.map_or_else(String::new, |code| {
                format!(
                    r#"<c:numFmt formatCode="{}" sourceLinked="0"/>"#,
                    text_value(&code)
                )
            }),
        }
    }

    /// The box and the letters of a label: `element` is what says of them
    /// more than `node`, the point.
    fn label_look(&self, node: &Node, element: Option<&Node>, series: &Node) -> String {
        let styles = self.styles;
        let own = element.into_iter();
        let frames = own.clone().chain(series.child("chart:data-label"));
        let frame = frames
            .map(|n| styles.shape(n, Of::Shape))
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        let text = own
            .chain([node, series])
            .chain(series.child("chart:data-label"))
            .map(|n| styles.text(n))
            .find(|t| !t.is_empty())
            .unwrap_or_default();
        // What is painted with nothing is as it is.
        let frame = if *frame == *NOTHING { "" } else { &*frame };
        frame.to_owned() + &text
    }

    /// The label of `point`, where that has an element or a place of its
    /// own.
    fn label(
        &self,
        point: &Node,
        element: Option<&Node>,
        series: &Node,
        from: &Node,
    ) -> Option<String> {
        let mut shown = self.shown(point, series);
        let lines: Vec<String> = from.all("text:p").map(words).collect();
        let text = lines.join("\n");
        let text = if element.is_some() {
            text
        } else {
            String::new()
        };
        if text.is_empty() && !shown.any() {
            return None;
        }
        let mut layout = String::new();
        let by = |name: &str| {
            let by = point.get(name)?.parse::<f64>().ok()?;
            (by.is_finite() && by.abs() <= 100.).then_some(by)
        };
        let (x, y) = (
            by("loext:custom-label-pos-x"),
            by("loext:custom-label-pos-y"),
        );
        if x.is_some() || y.is_some() {
            let _ = write!(
                layout,
                r#"<c:layout><c:manualLayout><c:x val="{}"/><c:y val="{}"/></c:manualLayout></c:layout>"#,
                number(x.unwrap_or(0.)),
                number(y.unwrap_or(0.))
            );
        } else if element.is_some_and(|e| {
            e.get("svg:x").is_some() && self.styles.chart(e, "chart:auto-position") == Some("false")
        }) {
            // How far that is from where it would be is not known.
            self.styles.lose("where labels of charts were moved to");
        }
        let look = self.label_look(point, element, series);
        let series_look = self.label_look(series, None, series);
        if text.is_empty() && layout.is_empty() && look == series_look {
            let same = shown == self.shown(series, series);
            if same {
                return None;
            }
        }
        let mut words = String::new();
        if !text.is_empty() {
            // Words of one's own are shown where something is.
            if !shown.any() {
                shown.value = true;
            }
            let run = element
                .and_then(|e| self.styles.run(e, "a:rPr"))
                .or_else(|| self.styles.run(point, "a:rPr"))
                .unwrap_or_default();
            words += "<c:tx><c:rich><a:bodyPr/><a:lstStyle/>";
            for line in text.split('\n') {
                let line = text_value(line);
                let _ = write!(words, "<a:p><a:r>{run}<a:t>{line}</a:t></a:r></a:p>");
            }
            words += "</c:rich></c:tx>";
        }
        Some(layout + &words + &shown.format + &look + &shown.after())
    }

    fn trendlines(&self, series: &Node, out: &mut String) {
        let styles = self.styles;
        if series.child("chart:mean-value").is_some() {
            styles.lose(MORE);
        }
        for curve in series.all("chart:regression-curve").take(255) {
            let get = |name: &str| styles.chart(curve, name);
            let value = |name: &str| {
                let own = styles.value(curve, &format!("chart:regression-{name}"));
                own.or_else(|| styles.value(curve, &format!("loext:regression-{name}")))
            };
            let kind = match get("chart:regression-type") {
                Some("logarithmic") => "log",
                Some("exponential") => "exp",
                Some("power") => "power",
                Some("polynomial") => "poly",
                Some("moving-average") => "movingAvg",
                Some("none") => continue,
                _ => "linear",
            };
            *out += "<c:trendline>";
            if let Some(name) = get("chart:regression-name").filter(|n| !n.is_empty()) {
                let _ = write!(out, "<c:name>{}</c:name>", text_value(name));
            }
            *out += &styles.shape(curve, Of::Line);
            let _ = write!(out, r#"<c:trendlineType val="{kind}"/>"#);
            if kind == "poly" {
                let order = value("max-degree").unwrap_or(2.).round().clamp(2., 6.);
                let _ = write!(out, r#"<c:order val="{order}"/>"#);
            }
            if kind == "movingAvg" {
                let period = value("period").unwrap_or(2.).round().clamp(2., 255.);
                let _ = write!(out, r#"<c:period val="{period}"/>"#);
                if get("chart:regression-moving-type").is_some_and(|t| t != "prior") {
                    styles.lose(MORE);
                }
            }
            for way in ["forward", "backward"] {
                let by = value(&format!("extrapolate-{way}")).filter(|by| *by > 0.);
                if let Some(by) = by {
                    let _ = write!(out, r#"<c:{way} val="{}"/>"#, number(by));
                }
            }
            let forced = ["chart", "loext"]
                .iter()
                .any(|s| get(&format!("{s}:regression-force-intercept")) == Some("true"));
            if forced && matches!(kind, "linear" | "exp" | "poly") {
                let at = value("intercept-value").unwrap_or(0.);
                let _ = write!(out, r#"<c:intercept val="{}"/>"#, number(at));
            }
            let label = curve.child("chart:equation");
            let on = |name: &str| label.is_some_and(|l| l.get(name) == Some("true"));
            let (square, equation) = (on("chart:display-r-square"), on("chart:display-equation"));
            let _ = write!(
                out,
                r#"<c:dispRSqr val="{}"/><c:dispEq val="{}"/>"#,
                u8::from(square),
                u8::from(equation)
            );
            if let Some(label) = label.filter(|_| square || equation) {
                let format = styles.format(label, false);
                let format = format.unwrap_or_else(|| "General".into());
                let _ = write!(
                    out,
                    r#"<c:trendlineLbl>{}<c:numFmt formatCode="{}" sourceLinked="0"/>{}{}</c:trendlineLbl>"#,
                    styles.place(label, self.size, None, false),
                    text_value(&format),
                    styles.shape(label, Of::Shape),
                    styles.text(label)
                );
            }
            *out += "</c:trendline>";
        }
    }

    fn error_bars(&self, series: &Node, out: &mut String) {
        let says = |node: &Node| {
            self.styles
                .chart(node, "chart:error-category")
                .is_some_and(|c| c != "none")
        };
        // Excel says how long they are in the style of the series.
        let elements: Vec<&Node> = series.all("chart:error-indicator").collect();
        let two = matches!(self.kind, Kind::Scatter | Kind::Bubble);
        let mut done = [false; 2];
        for element in &elements {
            let along_x = element.get("chart:dimension") == Some("x");
            if along_x && !two || std::mem::replace(&mut done[usize::from(along_x)], true) {
                continue;
            }
            let own = if says(element) {
                element
            } else if says(series) && !along_x {
                series
            } else {
                continue;
            };
            self.error_bar(own, series, Some(element), along_x, out);
        }
        if elements.is_empty() && says(series) {
            self.error_bar(series, series, None, false, out);
        }
    }

    /// Error bars that `node` says how long they are of, and `element` how
    /// they look.
    fn error_bar(
        &self,
        node: &Node,
        series: &Node,
        element: Option<&Node>,
        along_x: bool,
        out: &mut String,
    ) {
        let styles = self.styles;
        let get = |name: &str| {
            [node, series, self.area, self.chart]
                .iter()
                .find_map(|n| styles.chart(n, name))
        };
        let on = |name: &str| get(name) == Some("true");
        let way = match (
            on("chart:error-upper-indicator"),
            on("chart:error-lower-indicator"),
        ) {
            (true, true) => "both",
            (true, false) => "plus",
            (false, true) => "minus",
            (false, false) => return,
        };
        let value = |name: &str| styles.value(node, name);
        let one = |tag: &str, n: f64| {
            format!(
                r#"<c:{tag}><c:numLit><c:ptCount val="1"/><c:pt idx="0"><c:v>{}</c:v></c:pt></c:numLit></c:{tag}>"#,
                number(n)
            )
        };
        let (kind, amount) = match styles.chart(node, "chart:error-category") {
            Some("percentage") => (
                "percentage",
                value("chart:error-percentage").map_or(5., f64::abs),
            ),
            Some("standard-deviation") => {
                ("stdDev", value("loext:error-standard-weight").unwrap_or(1.))
            }
            Some("standard-error") => ("stdErr", 0.),
            Some("constant") => {
                let upper = value("chart:error-upper-limit");
                let lower = value("chart:error-lower-limit");
                match (upper, lower) {
                    (Some(a), Some(b)) if a != b && way == "both" => ("cust", 0.),
                    (a, b) => {
                        let own = if way == "minus" { b.or(a) } else { a.or(b) };
                        ("fixedVal", own.unwrap_or(1.))
                    }
                }
            }
            Some("cell-range") => ("cust", 0.),
            _ => {
                styles.lose(MORE);
                return;
            }
        };
        let mut lengths = String::new();
        if kind == "cust" {
            for (tag, side) in [("plus", "upper"), ("minus", "lower")] {
                let range = styles.chart(node, &format!("chart:error-{side}-range"));
                if let Some(data) = range.and_then(|r| self.table.data(r, false)) {
                    let _ = write!(lengths, "<c:{tag}>{data}</c:{tag}>");
                } else if let Some(n) = value(&format!("chart:error-{side}-limit")) {
                    lengths += &one(tag, n);
                }
            }
            if lengths.is_empty() {
                styles.lose(MORE);
                return;
            }
        }
        *out += "<c:errBars>";
        if matches!(self.kind, Kind::Scatter | Kind::Bubble) {
            let _ = write!(
                out,
                r#"<c:errDir val="{}"/>"#,
                if along_x { "x" } else { "y" }
            );
        }
        let _ = write!(
            out,
            r#"<c:errBarType val="{way}"/><c:errValType val="{kind}"/><c:noEndCap val="0"/>{lengths}"#
        );
        if kind != "cust" && kind != "stdErr" {
            let _ = write!(out, r#"<c:val val="{}"/>"#, number(amount));
        }
        if let Some(element) = element {
            *out += &styles.shape(element, Of::Line);
        }
        *out += "</c:errBars>";
    }
}

const NOTHING: &str = "<c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>";

/// What labels show.
#[derive(Default, PartialEq)]
struct Shown {
    value: bool,
    percent: bool,
    text: bool,
    name: bool,
    key: bool,
    place: Option<&'static str>,
    between: Option<String>,
    /// The element that says the number format.
    format: String,
}

impl Shown {
    fn any(&self) -> bool {
        self.value || self.percent || self.text || self.name
    }

    /// All of it but the number format, in the order it has in a file.
    fn after(&self) -> String {
        let mut out = String::new();
        if let Some(place) = self.place {
            let _ = write!(out, r#"<c:dLblPos val="{place}"/>"#);
        }
        for (tag, on) in [
            ("showLegendKey", self.key),
            ("showVal", self.value),
            ("showCatName", self.text),
            ("showSerName", self.name),
            ("showPercent", self.percent),
            ("showBubbleSize", false),
        ] {
            let _ = write!(out, r#"<c:{tag} val="{}"/>"#, u8::from(on));
        }
        if let Some(between) = &self.between {
            let _ = write!(out, "<c:separator>{}</c:separator>", text_value(between));
        }
        out
    }
}
