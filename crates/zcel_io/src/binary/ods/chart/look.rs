//! What the styles of a chart's document say: of fills, lines and shadows,
//! which are those of shapes, and of letters.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

use super::super::super::model::{DECLARATION, attr, text_value};
use super::super::super::source::Lost;
use super::super::super::xml::{Child, Node};
use super::super::looks::{Looks, inches, rgb};
use super::super::shapes::{
    Fill, Said, color_of, effects_of, fill_of, fills_nearly, line_of, run_xml,
};
use super::{LOOKS, MORE};

const FILLS: &str = "the exact hatching and gradients of some charts";

/// The pictures that a chart is painted with: a name of a file in the
/// chart's folder becomes the id of the picture it is.
pub(super) type Images<'a> = RefCell<&'a mut dyn FnMut(&str) -> Option<String>>;

/// What a style says of what is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Of {
    /// The fill and the line.
    Shape,
    /// The line alone, as series of lines and axes have it.
    Line,
}

pub(super) struct Styles<'a> {
    list: HashMap<&'a str, &'a Node>,
    looks: Looks,
    said: RefCell<HashMap<&'a str, Rc<Said>>>,
    shapes: RefCell<HashMap<(&'a str, Of), Rc<str>>>,
    pub images: Images<'a>,
    pub lost: RefCell<&'a mut Lost>,
}

impl<'a> Styles<'a> {
    /// The styles of `document`; `named` is its `styles.xml`, which has
    /// the gradients and the like.
    pub(super) fn new(
        document: &'a Node,
        named: Option<&Node>,
        images: &'a mut dyn FnMut(&str) -> Option<String>,
        lost: &'a mut Lost,
    ) -> Self {
        let own = document.child("office:automatic-styles");
        let list = own
            .into_iter()
            .flat_map(|s| s.all("style:style"))
            .filter_map(|n| Some((n.get("style:name")?, n)))
            .collect();
        let mut looks = Looks::default();
        let named = named.and_then(|n| n.child("office:document-styles"));
        for (place, automatic) in [
            (named.and_then(|n| n.child("office:styles")), false),
            (own, true),
        ] {
            // Those of charts are found by their names here.
            let drawn = place
                .into_iter()
                .flat_map(Node::nodes)
                .filter(|n| n.tag.name.starts_with("draw:") || n.tag.name.starts_with("number:"));
            let children = drawn.cloned().map(Child::Node).collect();
            let some = Node {
                children,
                ..Node::default()
            };
            looks.add(some, automatic);
        }
        Self {
            list,
            looks,
            said: RefCell::default(),
            shapes: RefCell::default(),
            images: RefCell::new(images),
            lost: RefCell::new(lost),
        }
    }

    pub(super) fn lose(&self, what: &'static str) {
        self.lost.borrow_mut().add(what);
    }

    fn style(&self, node: &Node) -> Option<(&'a str, &'a Node)> {
        let (name, style) = self.list.get_key_value(node.get("chart:style-name")?)?;
        Some((name, style))
    }

    /// The name of the style of `node`, which says all that is said here
    /// of what looks alike.
    pub(super) fn name(&self, node: &Node) -> &'a str {
        self.style(node).map_or("", |(name, _)| name)
    }

    /// A setting of the chart itself.
    pub(super) fn chart(&self, node: &Node, name: &str) -> Option<&'a str> {
        let (_, style) = self.style(node)?;
        // One of LibreOffice's own, as it is called once it is adopted.
        style.child("style:chart-properties")?.get(name)
    }

    /// What stands inside the settings of the chart itself.
    pub(super) fn inside(&self, node: &Node, name: &str) -> Option<&'a Node> {
        let (_, style) = self.style(node)?;
        style.child("style:chart-properties")?.child(name)
    }

    pub(super) fn on(&self, node: &Node, name: &str) -> bool {
        self.chart(node, name) == Some("true")
    }

    pub(super) fn value(&self, node: &Node, name: &str) -> Option<f64> {
        let value = self.chart(node, name)?.trim_end_matches('%');
        let value = value.parse::<f64>().ok()?;
        value.is_finite().then_some(value)
    }

    fn said(&self, node: &Node) -> Option<(&'a str, Rc<Said>)> {
        let (name, style) = self.style(node)?;
        let mut known = self.said.borrow_mut();
        let said = known.entry(name).or_insert_with(|| {
            let mut said = Said::default();
            for group in ["style:graphic-properties", "style:text-properties"] {
                if let Some(group) = style.child(group) {
                    said.put(group);
                }
            }
            Rc::new(said)
        });
        Some((name, said.clone()))
    }

    /// What a node is painted with, in an `<c:spPr>`; nothing where its
    /// style says nothing.
    pub(super) fn shape(&self, node: &Node, of: Of) -> Rc<str> {
        let Some((name, said)) = self.said(node) else {
            return "".into();
        };
        if let Some(known) = self.shapes.borrow().get(&(name, of)) {
            return known.clone();
        }
        let mut out = String::new();
        let fills = said.get("draw:fill").is_some() || said.get("draw:fill-color").is_some();
        if of == Of::Shape && fills {
            if fills_nearly(&said, &self.looks) {
                self.lose(FILLS);
            }
            match fill_of(&said, false, &self.looks) {
                Fill::Xml(xml) => out += &xml,
                Fill::Picture(href, after) => match (self.images.borrow_mut())(&href) {
                    Some(id) => {
                        let _ = write!(out, r#"<a:blipFill><a:blip r:embed="{id}{after}"#);
                    }
                    None => out += "<a:noFill/>",
                },
            }
        }
        let lined = said
            .get("svg:stroke-color")
            .is_some_and(|c| rgb(c).is_some());
        if said.get("draw:stroke") == Some("none") || lined {
            // One as thin as can be has no width there.
            out += &line_of(&said, false, &self.looks).replacen(r#"<a:ln w="0""#, "<a:ln", 1);
        }
        out += &effects_of(&said);
        if said.is_more_than_shown() {
            self.lose(LOOKS);
        }
        let out: Rc<str> = if out.is_empty() {
            "".into()
        } else {
            format!("<c:spPr>{out}</c:spPr>").into()
        };
        self.shapes.borrow_mut().insert((name, of), out.clone());
        out
    }

    /// Whether it is filled, and whether it has a line.
    pub(super) fn painted(&self, node: &Node) -> (bool, bool) {
        let said = self.said(node);
        let has = |name: &str| {
            let said = said.as_ref().and_then(|(_, said)| said.get(name));
            said.is_some_and(|way| way != "none")
        };
        (has("draw:fill"), has("draw:stroke"))
    }

    /// The colour lines are drawn in, whether or not they show.
    pub(super) fn line_color(&self, node: &Node) -> Option<String> {
        let (_, said) = self.said(node)?;
        let color = rgb(said.get("svg:stroke-color")?)?;
        Some(color_of(color, 1.))
    }

    /// How far text is turned, as a `bodyPr` says it.
    pub(super) fn body(&self, node: &Node) -> String {
        if self.chart(node, "style:direction") == Some("ttb") {
            return r#"<a:bodyPr rot="0" vert="wordArtVert"/>"#.into();
        }
        let Some(turn) = self.turn(node) else {
            return "<a:bodyPr/>".into();
        };
        format!(
            r#"<a:bodyPr rot="{}" vert="horz"/>"#,
            (-turn * 60_000.).round() as i64
        )
    }

    /// Degrees against the clock, as far as Excel turns text.
    fn turn(&self, node: &Node) -> Option<f64> {
        let turn = self.chart(node, "style:rotation-angle")?;
        let turn = turn.trim_end_matches("deg").parse::<f64>().ok()?;
        let turn = turn.is_finite().then(|| turn.rem_euclid(360.))?;
        let turn = if turn > 180. { turn - 360. } else { turn };
        // Text on its head is not for Excel.
        Some(match turn {
            t if t > 90. => t - 180.,
            t if t < -90. => t + 180.,
            t => t,
        })
    }

    /// The look of letters, as the element `tag`; `None` where the style
    /// says nothing of them.
    pub(super) fn run(&self, node: &Node, tag: &str) -> Option<String> {
        let (_, said) = self.said(node)?;
        let out = run_xml(&said, &self.looks, tag);
        (out != format!("<{tag}/>")).then_some(out)
    }

    /// The letters of `node` and how they are turned, in a `<c:txPr>`.
    pub(super) fn text(&self, node: &Node) -> String {
        let run = self.run(node, "a:defRPr");
        let turned = self.chart(node, "style:rotation-angle").is_some()
            || self.chart(node, "style:direction") == Some("ttb");
        if run.is_none() && !turned {
            return String::new();
        }
        format!(
            r#"<c:txPr>{}<a:lstStyle/><a:p><a:pPr>{}</a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>"#,
            self.body(node),
            run.unwrap_or_else(|| "<a:defRPr/>".into())
        )
    }

    /// The number format of `node`, one of its own and not of its cells.
    pub(super) fn format(&self, node: &Node, percent: bool) -> Option<String> {
        let (_, style) = self.style(node)?;
        let linked = self.chart(node, "chart:link-data-style-to-source");
        if linked == Some("true") {
            return None;
        }
        let own = percent.then(|| style.get("style:percentage-data-style-name"));
        let name = own
            .flatten()
            .or_else(|| style.get("style:data-style-name"))?;
        match self.looks.code(name) {
            Some(code) => Some(code),
            None => (linked == Some("false")).then(|| "General".to_owned()),
        }
    }

    /// The place `node` was put at, as a `<c:layout>`, in a chart of the
    /// size `whole`; `inner` for that of the plot without the names beside
    /// it.
    pub(super) fn place(
        &self,
        node: &Node,
        whole: (f64, f64),
        inner: Option<&Node>,
        sizes: bool,
    ) -> String {
        if self.chart(node, "chart:auto-position") != Some("false") {
            return String::new();
        }
        let from = inner.unwrap_or(node);
        let length = |name: &str| from.get(name).and_then(inches);
        let (Some(x), Some(y)) = (length("svg:x"), length("svg:y")) else {
            return String::new();
        };
        let (width, height) = whole;
        if width <= 0. || height <= 0. {
            return String::new();
        }
        let mut out = String::from("<c:layout><c:manualLayout>");
        if inner.is_some() {
            out += r#"<c:layoutTarget val="inner"/>"#;
        }
        out += r#"<c:xMode val="edge"/><c:yMode val="edge"/>"#;
        let share = |v: f64| (v * 1e6).round() / 1e6;
        let _ = write!(
            out,
            r#"<c:x val="{}"/><c:y val="{}"/>"#,
            share(x / width),
            share(y / height)
        );
        if sizes
            && let (Some(w), Some(h)) = (length("svg:width"), length("svg:height"))
            && w > 0.
            && h > 0.
        {
            let _ = write!(
                out,
                r#"<c:w val="{}"/><c:h val="{}"/>"#,
                share(w / width),
                share(h / height)
            );
        }
        out + "</c:manualLayout></c:layout>"
    }

    /// The title `node`; `cells` is the formula of the cells an address
    /// is of.
    pub(super) fn title(
        &self,
        node: &Node,
        whole: (f64, f64),
        cells: &dyn Fn(&str) -> Option<String>,
    ) -> String {
        let lines: Vec<String> = node.all("text:p").map(words).collect();
        let text = lines.join("\n");
        let from = node.get("table:cell-range").and_then(cells);
        let place = self.place(node, whole, None, false);
        let over = u8::from(node.get("loext:overlay") == Some("true"));
        let shape = self.shape(node, Of::Shape);
        if text.trim().is_empty() && from.is_none() {
            // What Excel writes of a title that is the name of the series.
            return format!(
                r#"<c:title>{place}<c:overlay val="{over}"/>{shape}{}</c:title>"#,
                self.text(node)
            );
        }
        if let Some(formula) = from {
            return format!(
                r#"<c:title><c:tx><c:strRef><c:f>{}</c:f><c:strCache><c:ptCount val="1"/><c:pt idx="0"><c:v>{}</c:v></c:pt></c:strCache></c:strRef></c:tx>{place}<c:overlay val="{over}"/>{shape}{}</c:title>"#,
                text_value(&formula),
                text_value(&text),
                self.text(node)
            );
        }
        let run = |tag: &str| self.run(node, tag).unwrap_or_else(|| format!("<{tag}/>"));
        let (paragraph, letters) = (run("a:defRPr"), run("a:rPr"));
        let paragraphs: String = text
            .split('\n')
            .map(|line| {
                format!(
                    "<a:p><a:pPr>{paragraph}</a:pPr><a:r>{letters}<a:t>{}</a:t></a:r></a:p>",
                    text_value(line)
                )
            })
            .collect();
        format!(
            r#"<c:title><c:tx><c:rich>{}<a:lstStyle/>{paragraphs}</c:rich></c:tx>{place}<c:overlay val="{over}"/>{shape}</c:title>"#,
            self.body(node)
        )
    }

    /// Whether lines go from point to point in a curve the way `way`, of
    /// which Excel has one.
    pub(super) fn smooth(&self, way: Option<&str>) -> bool {
        match way {
            None | Some("none") => false,
            Some("cubic-spline") => true,
            Some(_) => {
                self.lose(MORE);
                true
            }
        }
    }
}

/// The words of a paragraph, with the spaces and the breaks that have
/// elements of their own.
pub(super) fn words(node: &Node) -> String {
    /// More spaces than a line has room for.
    const SPACES: usize = 1024;
    let mut out = String::new();
    for child in &node.children {
        match child {
            Child::Text(text) => out += text,
            Child::Node(node) => match node.tag.name.as_str() {
                "text:s" => out += &" ".repeat((node.tag.count("text:c") as usize).min(SPACES)),
                "text:tab" => out.push('\t'),
                "text:line-break" => out.push('\n'),
                _ => out += &words(node),
            },
        }
    }
    out
}

/// The relationships of a chart to its pictures: their ids and the names
/// they have among the media.
pub(in super::super) fn relations(images: &[(String, String)]) -> String {
    let mut out = format!(
        r#"{DECLARATION}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
    );
    for (id, name) in images {
        let _ = write!(
            out,
            r#"<Relationship{} Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image"{}/>"#,
            attr("Id", id),
            attr("Target", format!("../media/{name}"))
        );
    }
    out + "</Relationships>"
}
