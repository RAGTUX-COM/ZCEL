//! How the parts of a chart look: their fills, lines and shadows, which
//! are those of shapes, and their letters.

use super::super::super::super::model::attr;
use super::super::super::super::xml::Node;
use super::super::rules::{local, part};
use super::super::shapes::{LOOKS as SHAPES, PATTERNS as TILES, own_xml};
use super::super::{inches, paragraphs};
use super::{Document, LOOKS, MORE, MOVED, PATTERNS, PICTURES, flag};
use crate::binary::source::Lost;

/// Letters as they are set, `rPr` upon `rPr`.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Letters {
    pub size: f64,
    bold: bool,
    italic: bool,
    /// The kind of line under them, in the words of DrawingML.
    underline: String,
    strike: String,
    /// The colour, and how much of what is under it is hidden.
    color: (String, f64),
    /// A font that is not the theme's.
    family: Option<String>,
    caps: String,
    /// In points.
    spacing: f64,
    raised: f64,
}

impl Letters {
    pub(super) fn new() -> Self {
        Self {
            size: 10.,
            bold: false,
            italic: false,
            underline: "none".into(),
            strike: "noStrike".into(),
            color: ("#000000".into(), 1.),
            family: None,
            caps: "none".into(),
            spacing: 0.,
            raised: 0.,
        }
    }

    /// These in bold, `size` points large.
    pub(super) fn bold(&self, size: f64) -> Self {
        Self {
            size,
            bold: true,
            ..self.clone()
        }
    }

    /// As a style has them.
    fn attributes(&self) -> String {
        let weight = if self.bold { "bold" } else { "normal" };
        let slant = if self.italic { "italic" } else { "normal" };
        let mut out = attr("fo:color", &self.color.0);
        if self.color.1 < 1. {
            out += &attr("loext:opacity", percent(self.color.1));
        }
        if let Some(family) = &self.family {
            out += &attr("fo:font-family", xml_plain(family));
        }
        out += &attr("fo:font-size", format!("{}pt", self.size));
        out += &attr("fo:font-weight", weight);
        out += &attr("fo:font-style", slant);
        let line = match self.underline.as_str() {
            "none" => None,
            "dbl" => Some(("solid", "double", "auto")),
            "heavy" => Some(("solid", "single", "bold")),
            "dotted" => Some(("dotted", "single", "auto")),
            "dottedHeavy" => Some(("dotted", "single", "bold")),
            "dash" => Some(("dash", "single", "auto")),
            "dashHeavy" => Some(("dash", "single", "bold")),
            "dashLong" => Some(("long-dash", "single", "auto")),
            "dashLongHeavy" => Some(("long-dash", "single", "bold")),
            "dotDash" => Some(("dot-dash", "single", "auto")),
            "dotDashHeavy" => Some(("dot-dash", "single", "bold")),
            "dotDotDash" => Some(("dot-dot-dash", "single", "auto")),
            "dotDotDashHeavy" => Some(("dot-dot-dash", "single", "bold")),
            "wavy" => Some(("wave", "single", "auto")),
            "wavyHeavy" => Some(("wave", "single", "bold")),
            "wavyDbl" => Some(("wave", "double", "auto")),
            _ => Some(("solid", "single", "auto")),
        };
        if let Some((style, kind, width)) = line {
            out += &attr("style:text-underline-style", style);
            out += &attr("style:text-underline-type", kind);
            out += &attr("style:text-underline-width", width);
        }
        if self.strike != "noStrike" {
            let double = self.strike == "dblStrike";
            out += r#" style:text-line-through-style="solid""#;
            let kind = if double { "double" } else { "single" };
            out += &attr("style:text-line-through-type", kind);
        }
        match self.caps.as_str() {
            "all" => out += r#" fo:text-transform="uppercase""#,
            "small" => out += r#" fo:font-variant="small-caps""#,
            _ => {}
        }
        if self.spacing != 0. {
            out += &attr("fo:letter-spacing", format!("{}pt", self.spacing));
        }
        if self.raised != 0. {
            out += &attr(
                "style:text-position",
                format!("{} 66%", percent(self.raised)),
            );
        }
        out
    }

    /// As the element of a style.
    pub(super) fn properties(&self) -> String {
        format!("<style:text-properties{}/>", self.attributes())
    }
}

/// A name without the letters no file can have.
fn xml_plain(text: &str) -> String {
    text.chars().filter(|c| *c >= ' ').collect()
}

pub(super) fn percent(share: f64) -> String {
    format!("{}%", (share * 1e4).round() / 1e2)
}

/// The text a part of a chart is set in: its `txPr`, or what is written
/// in it.
fn text_of(node: &Node) -> Option<&Node> {
    part(node, "txPr").or_else(|| part(node, "tx").and_then(|t| part(t, "rich")))
}

/// What there is of the text of `rich` that is said in paragraphs.
fn first_paragraph(rich: &Node) -> Option<&Node> {
    part(rich, "p")
}

/// How far text is turned, against the clock, and whether its letters
/// stand on one another; `None` where that is left to the program.
pub(super) fn turn_of(node: &Node) -> (Option<f64>, bool) {
    let body = text_of(node).and_then(|t| part(t, "bodyPr"));
    let turn = body
        .and_then(|b| b.get("rot")?.parse::<f64>().ok())
        .map(|r| -r / 60_000.)
        // As far as text can be turned; a turn of a thousand degrees is
        // how files leave it open.
        .filter(|r| r.abs() <= 90.);
    let upright = match body.and_then(|b| b.get("vert")) {
        Some("vert270") => 90.,
        Some("vert" | "eaVert") => 270.,
        Some("wordArtVert" | "wordArtVertRtl" | "mongolianVert") => return (None, true),
        _ => 0.,
    };
    let turn = match (turn, upright) {
        (turn, 0.) => turn,
        (turn, upright) => Some(turn.unwrap_or(0.) + upright),
    };
    // Not less than none, which files write as `-0`.
    (turn.map(|t| (t + 360.) % 360.), false)
}

/// [`turn_of`] as a style of the chart has it.
pub(super) fn turned(node: &Node) -> String {
    match turn_of(node) {
        (_, true) => r#" style:direction="ttb""#.into(),
        (Some(turn), _) => attr("style:rotation-angle", turn),
        _ => String::new(),
    }
}

impl Document<'_, '_> {
    /// Notes what was left out of a part's look under what charts call it.
    fn note(&mut self) {
        for what in std::mem::take(&mut self.writer.lost).0 {
            self.lost.add(match what {
                SHAPES => LOOKS,
                TILES => PATTERNS,
                "some pictures" => PICTURES,
                other => other,
            });
        }
    }

    /// The fill, the line and the shadow `node` has in its `spPr`, as the
    /// attributes of a style. What it does not say is `fill` and `line`, a
    /// colour and for the line its width in EMU; `None` there is none.
    pub(super) fn look(
        &mut self,
        node: &Node,
        fill: Option<&str>,
        line: Option<(&str, u32)>,
    ) -> String {
        let shape = part(node, "spPr");
        let solid = |color: &str| {
            format!(
                r#"<a:solidFill><a:srgbClr val="{}"/></a:solidFill>"#,
                color.trim_start_matches('#')
            )
        };
        let is_fill = |n: &Node| local(n) == "noFill" || local(n).ends_with("Fill");
        let mut xml = String::new();
        let children = || shape.into_iter().flat_map(Node::nodes);
        match children().find(|n| is_fill(n)) {
            Some(own) => own_xml(own, &mut xml),
            None => xml += &fill.map_or_else(|| "<a:noFill/>".to_owned(), solid),
        }
        let ln = shape.and_then(|s| part(s, "ln"));
        let own = ln.is_some_and(|l| l.nodes().any(is_fill));
        xml += "<a:ln";
        let width = line.map_or(9525, |(_, width)| width);
        if ln.is_none_or(|l| l.get("w").is_none()) {
            xml += &attr("w", width);
        }
        for (name, value) in ln.into_iter().flat_map(|l| &l.tag.attrs) {
            xml += &attr(name, value);
        }
        xml.push('>');
        if !own {
            xml += &line.map_or_else(|| "<a:noFill/>".to_owned(), |(color, _)| solid(color));
        }
        for child in ln.into_iter().flat_map(Node::nodes) {
            own_xml(child, &mut xml);
        }
        xml += "</a:ln>";
        for child in children().filter(|n| local(n).starts_with("effect")) {
            own_xml(child, &mut xml);
        }
        // What the contour of a solid form is, its line is too.
        let solid = children().find(|n| local(n) == "sp3d");
        if solid.is_some_and(|s| {
            s.get("prstMaterial").is_some() || s.nodes().any(|n| local(n).starts_with("bevel"))
        }) {
            self.lost.add(LOOKS);
        }
        if let Some(known) = self.looks.get(&xml) {
            return known.clone();
        }
        let out = self.writer.surface(&xml, &self.links);
        self.note();
        if self.looks.len() > 4096 {
            self.looks.clear();
        }
        self.looks.insert(xml, out.clone());
        out
    }

    /// [`Self::look`] as the element of a style.
    pub(super) fn shape(
        &mut self,
        node: &Node,
        fill: Option<&str>,
        line: Option<(&str, u32)>,
    ) -> String {
        format!("<style:graphic-properties{}/>", self.look(node, fill, line))
    }

    /// `under` with what `run`, an `rPr` or the like, says instead.
    fn over(&mut self, under: &mut Letters, run: &Node) {
        let on = |v: &str| v == "1" || v == "true";
        let number = |name: &str| run.get(name)?.parse::<f64>().ok();
        if let Some(size) = number("sz") {
            under.size = (size / 100.).clamp(1., 4000.);
        }
        if let Some(bold) = run.get("b") {
            under.bold = on(bold);
        }
        if let Some(italic) = run.get("i") {
            under.italic = on(italic);
        }
        for (slot, name) in [
            (&mut under.underline, "u"),
            (&mut under.strike, "strike"),
            (&mut under.caps, "cap"),
        ] {
            if let Some(value) = run.get(name) {
                value.clone_into(slot);
            }
        }
        if let Some(spacing) = number("spc") {
            under.spacing = spacing / 100.;
        }
        if let Some(raised) = number("baseline") {
            under.raised = raised / 100_000.;
        }
        if let Some(face) = part(run, "latin").and_then(|l| l.get("typeface")) {
            let own = !face.is_empty() && !face.starts_with('+');
            under.family = own.then(|| face.to_owned());
        }
        if let Some(color) = part(run, "solidFill").and_then(|f| self.color(f)) {
            under.color = color;
        }
        let more = run.nodes().any(|n| {
            matches!(local(n), "gradFill" | "pattFill" | "blipFill")
                || local(n).starts_with("effect") && n.nodes().next().is_some()
                || local(n) == "ln" && part(n, "noFill").is_none() && n.nodes().next().is_some()
        });
        if more {
            self.lost.add(LOOKS);
        }
    }

    /// The letters of `node`, by its `txPr` or its own text; what it does
    /// not say is `usual`.
    pub(super) fn letters_of(&mut self, node: &Node, usual: &Letters) -> Letters {
        let mut out = usual.clone();
        let Some(rich) = text_of(node) else {
            return out;
        };
        let Some(first) = first_paragraph(rich) else {
            return out;
        };
        if let Some(own) = part(first, "pPr").and_then(|p| part(p, "defRPr")) {
            self.over(&mut out, own);
        }
        // What is written in more than one look has that of its start.
        let runs = rich
            .nodes()
            .filter(|p| local(p) == "p")
            .flat_map(Node::nodes)
            .filter(|r| matches!(local(r), "r" | "fld"));
        let mut start: Option<Letters> = None;
        for run in runs {
            let mut own = out.clone();
            if let Some(look) = part(run, "rPr") {
                self.over(&mut own, look);
            }
            match &start {
                None => start = Some(own),
                Some(start) if *start != own => self.lost.add(LOOKS),
                Some(_) => {}
            }
        }
        start.unwrap_or(out)
    }

    pub(super) fn letters(&mut self, node: &Node, usual: &Letters) -> String {
        self.letters_of(node, usual).properties()
    }

    /// Where the part `node` was put, as its attributes, and whether it
    /// was. One moved by so much from where it would be has no form here.
    pub(super) fn place(&mut self, node: &Node, sizes: bool) -> (String, bool) {
        let none = (String::new(), false);
        let Some(layout) = part(node, "layout").and_then(|l| part(l, "manualLayout")) else {
            return none;
        };
        let number = |name: &str| {
            let value = super::val(layout, name)?.parse::<f64>().ok()?;
            value.is_finite().then_some(value)
        };
        let edge = |name: &str| super::val(layout, name) == Some("edge");
        let (x, y) = (number("x"), number("y"));
        if x.is_none() && y.is_none() && number("w").is_none() && number("h").is_none() {
            return none;
        }
        let (Some(x), Some(y), true) = (x, y, edge("xMode") && edge("yMode")) else {
            self.lost.add(MOVED);
            return none;
        };
        let (width, height) = self.size;
        let mut out = attr("svg:x", inches(x * width));
        out += &attr("svg:y", inches(y * height));
        if sizes && let (Some(mut w), Some(mut h)) = (number("w"), number("h")) {
            if edge("wMode") {
                w -= x;
            }
            if edge("hMode") {
                h -= y;
            }
            out += &attr("svg:width", inches(w.max(0.) * width));
            out += &attr("svg:height", inches(h.max(0.) * height));
        }
        (out, true)
    }

    /// The title `node`, whose letters are `usual`; `words` is what one
    /// that says nothing shows.
    pub(super) fn title(&mut self, node: &Node, usual: &Letters, words: &str) -> String {
        let tx = part(node, "tx");
        let mut from = None;
        let lines = match tx.and_then(|t| part(t, "rich")) {
            Some(rich) => rich
                .nodes()
                .filter(|n| local(n) == "p")
                .map(words_of)
                .collect(),
            None => {
                let (cell, text) =
                    tx.map_or((None, None), |tx| (self.linked(tx), super::first_text(tx)));
                if cell.is_none() && tx.is_some_and(|t| part(t, "strRef").is_some()) {
                    // Of another file: the words stay.
                    self.lost.add(MORE);
                }
                from = cell;
                vec![text.unwrap_or_else(|| {
                    if tx.is_some() {
                        String::new()
                    } else {
                        words.to_owned()
                    }
                })]
            }
        };
        if from.is_none() && lines.iter().all(|l: &String| l.trim().is_empty()) {
            return String::new();
        }
        let (place, moved) = self.place(node, false);
        let mut inside = format!(
            r#"<style:chart-properties chart:auto-position="{}"{}/>"#,
            !moved,
            turned(node)
        );
        inside += &self.shape(node, None, None);
        inside += &self.letters(node, usual);
        let style = self.style(&inside);
        let mut out = format!("<chart:title{}{place}", attr("chart:style-name", style));
        if flag(node, "overlay") {
            out += r#" loext:overlay="true""#;
        }
        if let Some(cell) = from {
            out += &attr("table:cell-range", cell);
        }
        format!("{out}>{}</chart:title>", paragraphs(&lines.join("\n")))
    }
}

/// The words of a paragraph of a text; a break in it is a line's end.
pub(super) fn words_of(paragraph: &Node) -> String {
    let mut out = String::new();
    for run in paragraph.nodes() {
        match local(run) {
            "br" => out.push('\n'),
            "r" | "fld" => out += &part(run, "t").map(Node::text).unwrap_or_default(),
            _ => {}
        }
    }
    out
}

/// Takes the lost things of `from` too.
pub(super) fn join(into: &mut Lost, from: Lost) {
    for what in from.0 {
        into.add(what);
    }
}
