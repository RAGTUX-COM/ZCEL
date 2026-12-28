//! The colours and the style of a diagram (`dgm:colorsDef` and
//! `dgm:styleDef`): for each of the looks a layout names, which of the
//! theme's lines, fills and effects its shapes have, and in what colours.

use std::collections::HashMap;

use super::super::escape;
use super::super::tree::{Element, Item};

/// Looks by their names.
#[derive(Default)]
pub(super) struct Looks {
    styles: HashMap<String, Element>,
    colors: HashMap<String, Element>,
}

impl Looks {
    pub fn read(style: &str, colors: &str) -> Self {
        let labels = |xml: &str| -> HashMap<String, Element> {
            let root = Element::parse(xml);
            let items = root.map_or_else(Vec::new, |r| r.items);
            let labels = items.into_iter().filter_map(|item| match item {
                Item::Element(e) if e.name() == "styleLbl" => Some((e.tag.get("name")?, e)),
                _ => None,
            });
            labels.collect()
        };
        Self {
            styles: labels(style),
            colors: labels(colors),
        }
    }

    /// The `dsp:style` of shape `n` of `count` with a look, and what the
    /// look adds to its properties.
    pub fn of(&self, look: &str, n: usize, count: usize) -> (Element, Vec<Element>) {
        // One the file has no such look for is a plain node.
        let found =
            |all: &HashMap<String, Element>| all.get(look).or_else(|| all.get("node1")).cloned();
        let label = found(&self.styles);
        let style = label.as_ref().and_then(|l| l.child("style"));
        let colors = found(&self.colors);
        let color = |list: &str| {
            let list = colors.as_ref()?.child(list)?;
            pick(list, n, count)
        };
        let mut out = Element::new("dsp:style");
        for (name, usual, list) in [
            ("lnRef", "2", "linClrLst"),
            ("fillRef", "1", "fillClrLst"),
            ("effectRef", "0", "effectClrLst"),
            ("fontRef", "minor", "txFillClrLst"),
        ] {
            let said = style.and_then(|s| s.child(name));
            let index = said.and_then(|s| s.tag.get("idx"));
            let own = said.and_then(|s| s.items.iter().find_map(Item::element).cloned());
            let index = index.unwrap_or_else(|| usual.to_owned());
            let mut new = Element::new(&format!("a:{name}")).with("idx", escape(&index));
            let painted = color(list).or(own).or_else(|| {
                let black = Element::new("a:scrgbClr")
                    .with("r", "0")
                    .with("g", "0")
                    .with("b", "0");
                (name != "fontRef").then_some(black)
            });
            new.items.extend(painted.map(Item::Element));
            out.items.push(Item::Element(new));
        }
        let solid = label
            .as_ref()
            .and_then(|l| l.child("sp3d"))
            .filter(|s| !s.items.is_empty() || !s.tag.attrs.is_empty());
        let adds = solid.map_or_else(Vec::new, |solid| {
            let scene = label.as_ref().and_then(|l| l.child("scene3d"));
            let called = |e: &Element, name: &str| {
                let mut e = e.clone();
                e.tag.name = name.to_owned();
                e
            };
            let scene = scene.map(|s| called(s, "a:scene3d"));
            scene.into_iter().chain([called(solid, "a:sp3d")]).collect()
        });
        (out, adds)
    }
}

/// The colour shape `n` of `count` has from a list, by the list's way.
fn pick(list: &Element, n: usize, count: usize) -> Option<Element> {
    let colors: Vec<&Element> = list.items.iter().filter_map(Item::element).collect();
    let last = colors.len().checked_sub(1)?;
    if last == 0 {
        return Some(colors[0].clone());
    }
    match list.tag.get("meth").as_deref() {
        Some("repeat") => Some(colors[n % colors.len()].clone()),
        // There and back.
        Some("cycle") => {
            let at = n % (last * 2);
            Some(colors[at.min(last * 2 - at)].clone())
        }
        // From the first to the last over all the shapes.
        _ => {
            let at = n as f64 / count.saturating_sub(1).max(1) as f64 * last as f64;
            let low = (at.floor() as usize).min(last);
            let high = (low + 1).min(last);
            Some(between(colors[low], colors[high], at - low as f64))
        }
    }
}

/// A colour between two that are changed alike; else the nearer.
fn between(a: &Element, b: &Element, at: f64) -> Element {
    let nearer = if at < 0.5 { a } else { b };
    let changes = |e: &Element| -> Vec<(String, f64)> {
        let items = e.items.iter().filter_map(Item::element);
        let of = |c: &Element| Some((c.tag.name.clone(), c.tag.get("val")?.parse().ok()?));
        items.filter_map(of).collect()
    };
    let (from, to) = (changes(a), changes(b));
    let alike = a.tag.name == b.tag.name
        && a.tag.get("val") == b.tag.get("val")
        && from.len() == a.items.len()
        && from.len() == to.len()
        && from.iter().zip(&to).all(|(x, y)| x.0 == y.0);
    if !alike {
        return nearer.clone();
    }
    let mut out = Element {
        tag: a.tag.clone(),
        items: Vec::new(),
    };
    for ((name, x), (_, y)) in from.into_iter().zip(to) {
        let value = (x + (y - x) * at).round();
        out = out.holding(Element::new(&name).with("val", value.to_string()));
    }
    out
}
