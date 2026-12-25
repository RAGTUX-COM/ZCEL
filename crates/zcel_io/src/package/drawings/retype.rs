//! The text of a shape typed over: the letters that stay keep their run,
//! with all it says of them, and the paragraphs that stay keep theirs. An
//! equation is in the text between two marks, as its linear form or as
//! its tree (`zcel_core::math::edit`, which is how one is typed in), and
//! stays the element it was while nothing between them changes.

use zcel_core::math::edit::{self, ZONE_TREE};
use zcel_core::math::linear::{self, ZONE_END, ZONE_START};
use zcel_core::math::{Equation, Justify};

use super::super::{equations, escape, unescape};
use super::tree::{Element, Item};
use super::{mend, omml};
use crate::charts::Node;

/// The element an equation is in a paragraph.
const MATH: &str = "a14:m";

/// What a text body holds, in order.
pub(super) const BODY: &[&[&str]] = &[&["bodyPr"], &["lstStyle"], &["p"]];
const PARAGRAPH: &[&[&str]] = &[&["pPr"], &["r", "br", "fld"], &["endParaRPr"]];

/// A letter of the old text: the run it is in and the paragraph, by their
/// places. A break within a paragraph is a letter of its own `br`.
#[derive(Clone, Copy)]
struct Letter {
    char: char,
    run: Option<usize>,
    paragraph: usize,
}

/// Text in `run`, which a break or a field may have been.
fn run_of(run: &Element, text: &str) -> Element {
    let mut out = Element::new("a:r");
    out.items = run
        .items
        .iter()
        .filter(|i| i.element().is_some_and(|e| e.name() == "rPr"))
        .cloned()
        .collect();
    let mut letters = Element::new("a:t");
    letters.items.push(Item::Raw(escape(text)));
    out.holding(letters)
}

/// The equation an element holds.
fn equation_in(holder: &Element) -> Option<Equation> {
    let root = Node::parse(&holder.to_xml())?;
    equations::read(root.children.first()?)
}

/// The text an equation is among the letters: its linear form between
/// the marks, or with `tree` its tree.
fn zone_of(holder: &Element, tree: bool) -> Option<String> {
    let equation = equation_in(holder)?;
    Some(if tree {
        edit::zone(&equation)
    } else {
        linear::zone(&equation)
    })
}

/// What `text`, typed where the equation `was` or between two marks, is
/// in a paragraph: the equation its linear form builds up to, changed only
/// where that differs from the one before and looking as `plain` text does
/// where there was none, and plain text when a mark is gone. `display`
/// says whether it is one or in a line of text.
fn equation_of(was: &Element, text: &str, plain: &Element, display: bool) -> Option<Element> {
    let tree = text.starts_with(ZONE_TREE);
    let inside = text
        .strip_prefix([ZONE_START, ZONE_TREE])
        .and_then(|t| t.strip_suffix(ZONE_END))
        .filter(|t| !t.contains(edit::is_zone_mark));
    let Some(inside) = inside else {
        let text = edit::cleaned(text);
        return (!text.is_empty()).then(|| run_of(plain, &text));
    };
    let of_text = || plain.items.iter().filter_map(Item::element).next();
    let mut look = match omml::first_look(was) {
        Some(look) => look.clone(),
        None => omml::look_from(of_text()),
    };
    // Each run says for itself whether it is upright.
    look.tag.set("i", "1");
    // Its tree is the equation as it is; its linear form is built up.
    let old = equation_in(was);
    let equation = Equation {
        display,
        justify: old.as_ref().map_or(Justify::default(), |e| e.justify),
        row: if tree {
            edit::decode(inside)
        } else {
            linear::build(inside)
        },
    };
    let mended = old.and_then(|old| mend::mended(was, &old, &equation, &look));
    Some(mended.unwrap_or_else(|| omml::written(&equation, &look)))
}

fn text_of(run: &mut Element, tree: bool) -> String {
    if run.name() == "br" {
        return "\n".to_owned();
    }
    if run.name() == "m" {
        return zone_of(run, tree).unwrap_or_default();
    }
    let raw: String = run
        .child_mut("t")
        .map(|t| t.items.iter())
        .into_iter()
        .flatten()
        .filter_map(|i| match i {
            Item::Raw(raw) => Some(raw.as_str()),
            Item::Element(_) => None,
        })
        .collect();
    // As the reader has it: a mark of an equation in a file is none.
    edit::cleaned(&unescape(&raw))
}

/// Makes `text` the text of `body`, a paragraph to a line. Its equations
/// are told from those the body has by the form `text` has any in: trees
/// where it has a tree, linear forms otherwise.
pub(super) fn retype(body: &mut Element, text: &str) {
    let tree = text.contains(ZONE_TREE);
    body.child_or("a:bodyPr", BODY);
    body.child_or("a:lstStyle", BODY);
    let mut paragraphs: Vec<Element> = Vec::new();
    body.items.retain(|item| match item.element() {
        Some(e) if e.name() == "p" => {
            paragraphs.push(e.clone());
            false
        }
        _ => true,
    });
    if paragraphs.is_empty() {
        paragraphs.push(Element::new("a:p"));
    }
    let mut runs: Vec<(Element, String)> = Vec::new();
    // The equations in a line of text, though nothing else is in it.
    let mut inline: Vec<usize> = Vec::new();
    let mut old: Vec<Letter> = Vec::new();
    for (paragraph, element) in paragraphs.iter_mut().enumerate() {
        if paragraph > 0 {
            old.push(Letter {
                char: '\n',
                run: None,
                paragraph: paragraph - 1,
            });
        }
        for run in element.items.iter_mut().filter_map(Item::element_mut) {
            if !matches!(run.name(), "r" | "br" | "fld" | "m") {
                continue;
            }
            let text = text_of(run, tree);
            old.extend(text.chars().map(|char| Letter {
                char,
                run: Some(runs.len()),
                paragraph,
            }));
            runs.push((run.clone(), text));
        }
        if let [.., (last, _)] = &runs[..]
            && last.name() == "m"
            && (element.items.iter().filter_map(Item::element))
                .filter(|e| matches!(e.name(), "r" | "br" | "fld" | "m"))
                .count()
                == 1
            && last.child("oMathPara").is_none()
        {
            inline.push(runs.len() - 1);
        }
    }
    let typed: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    let same = |(a, b): &(&Letter, &char)| a.char == **b;
    let head = old.iter().zip(&typed).take_while(same).count();
    let room = old.len().min(typed.len()) - head;
    let tail = old
        .iter()
        .rev()
        .zip(typed.iter().rev())
        .take(room)
        .take_while(same)
        .count();
    let middle = &typed[head..typed.len() - tail];
    // What is typed goes on in the run before it, or starts the one after.
    let last = paragraphs.len() - 1;
    let paragraph = match head.checked_sub(1).map(|i| old[i]) {
        Some(l) if l.char == '\n' && l.run.is_none() => l.paragraph + 1,
        Some(l) => l.paragraph,
        None => 0,
    }
    .min(last);
    let within = |l: Option<&Letter>| {
        let l = l?;
        let run = l.run.filter(|r| runs[*r].0.name() == "r")?;
        (l.paragraph == paragraph).then_some(run)
    };
    let run =
        within(head.checked_sub(1).and_then(|i| old.get(i))).or_else(|| within(old.get(head)));
    let mut new: Vec<Letter> = old[..head].to_vec();
    new.extend(middle.iter().map(|&char| Letter {
        char,
        run: run.filter(|_| char != '\n'),
        paragraph,
    }));
    new.extend_from_slice(&old[old.len() - tail..]);

    // A run typed where there was none looks as the paragraph's end does.
    let plain = |paragraph: &Element| {
        let mut run = Element::new("a:r");
        let end = paragraph.items.iter().filter_map(Item::element);
        if let Some(end) = end.into_iter().find(|e| e.name() == "endParaRPr") {
            let mut props = end.clone();
            props.tag.name = "a:rPr".to_owned();
            run.items.push(Item::Element(props));
        }
        run
    };
    let mut lines: Vec<Vec<Letter>> = vec![Vec::new()];
    let mut from: Vec<usize> = Vec::new();
    for letter in new {
        if letter.char == '\n' && letter.run.is_none() {
            from.push(
                lines
                    .last()
                    .and_then(|l| l.first())
                    .map_or(letter.paragraph, |l| l.paragraph),
            );
            lines.push(Vec::new());
        } else if let Some(line) = lines.last_mut() {
            line.push(letter);
        }
    }
    let end = lines.last().and_then(|l| l.first()).map(|l| l.paragraph);
    from.push(end.unwrap_or(if tail > 0 || middle.is_empty() {
        last
    } else {
        paragraph
    }));
    // What is between the marks of an equation is all the equation's,
    // typed or not.
    for line in &mut lines {
        let mut open = None;
        for i in 0..line.len() {
            match line[i].char {
                ZONE_START | ZONE_TREE => open = Some(i),
                ZONE_END => {
                    let Some(start) = open.take() else { continue };
                    let was = [start, i]
                        .into_iter()
                        .find_map(|at| line[at].run.filter(|r| runs[*r].0.name() == "m"));
                    // Typed over as it was, it is the equation it was.
                    let text: String = line[start..=i].iter().map(|l| l.char).collect();
                    let same = || runs.iter().position(|(e, t)| e.name() == "m" && *t == text);
                    let zone = was.or_else(same).unwrap_or_else(|| {
                        runs.push((Element::new(MATH), String::new()));
                        runs.len() - 1
                    });
                    for letter in &mut line[start..=i] {
                        letter.run = Some(zone);
                    }
                }
                _ => {}
            }
        }
    }
    for (line, from) in lines.iter().zip(from) {
        let was = &paragraphs[from];
        let keep = |name: &str| {
            let all = was.items.iter().filter_map(Item::element);
            all.into_iter().find(|e| e.name() == name).cloned()
        };
        let mut out = Element::new("a:p");
        out.items.extend(keep("pPr").map(Item::Element));
        let mut at = 0;
        while at < line.len() {
            let run = line[at].run;
            let long = line[at..].iter().take_while(|l| l.run == run).count();
            let text: String = line[at..at + long].iter().map(|l| l.char).collect();
            let element = match run {
                Some(run) if runs[run].1 == text => {
                    let kept = &runs[run].0;
                    // One that stood by itself and now has text beside it
                    // is in the line of that text.
                    let beside = long < line.len();
                    let shown = equation_in(kept).filter(|e| e.display && beside);
                    let moved = shown.and_then(|shown| {
                        let inline = Equation {
                            display: false,
                            ..shown.clone()
                        };
                        let look = omml::look_from(None);
                        mend::mended(kept, &shown, &inline, &look)
                    });
                    Some(moved.unwrap_or_else(|| kept.clone()))
                }
                Some(run) if runs[run].0.name() == "m" => {
                    // It looks as the letters before it do.
                    let before = line[..at].iter().rev().find_map(|l| l.run);
                    let before = before.map(|r| &runs[r].0).filter(|r| r.name() == "r");
                    let plain = before.cloned().unwrap_or_else(|| plain(was));
                    let display = long == line.len() && !inline.contains(&run);
                    equation_of(&runs[run].0, &text, &plain, display)
                }
                Some(run) => Some(run_of(&runs[run].0, &edit::cleaned(&text))),
                None => Some(run_of(&plain(was), &edit::cleaned(&text))),
            };
            out.items.extend(element.map(Item::Element));
            at += long;
        }
        out.items.extend(keep("endParaRPr").map(Item::Element));
        body.items.push(Item::Element(out));
    }
}

/// The properties of a paragraph.
pub(super) fn paragraph_props(paragraph: &mut Element) -> &mut Element {
    paragraph.child_or("a:pPr", PARAGRAPH)
}

/// Shows `see` the properties of all the text of `body`, and of what would
/// be typed at the end of each paragraph.
pub(super) fn each_letters(body: &mut Element, see: &mut dyn FnMut(&mut Element)) {
    body.child_or("a:bodyPr", BODY);
    body.child_or("a:lstStyle", BODY);
    body.child_or("a:p", BODY);
    let paragraphs = body.items.iter_mut().filter_map(Item::element_mut);
    for paragraph in paragraphs.filter(|e| e.name() == "p") {
        for run in paragraph.items.iter_mut().filter_map(Item::element_mut) {
            if matches!(run.name(), "r" | "br" | "fld") {
                see(run.child_or("a:rPr", &[&["rPr"], &["pPr"], &["t"]]));
            } else if run.name() == "m" {
                each_look(run, see);
            }
        }
        see(paragraph.child_or("a:endParaRPr", PARAGRAPH));
    }
}

/// Shows `see` what says how the text of an equation looks: the run
/// properties of DrawingML in it, which stand beside those of mathematics.
fn each_look(element: &mut Element, see: &mut dyn FnMut(&mut Element)) {
    for child in element.items.iter_mut().filter_map(Item::element_mut) {
        if child.tag.name == "a:rPr" {
            see(child);
        } else {
            each_look(child, see);
        }
    }
}

/// Whether an equation is in `element`.
fn holds_math(element: &Element) -> bool {
    element.tag.name == MATH
        || element
            .items
            .iter()
            .filter_map(Item::element)
            .any(holds_math)
}

/// Puts every shape with an equation that is not yet written in two ways
/// into the element that has both (`mc:AlternateContent`): the shape for
/// readers that know equations, and room for what the others are given,
/// which [`refresh_fallbacks`] fills.
pub(super) fn wrap_equations(element: &mut Element) {
    const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
    for child in element.items.iter_mut().filter_map(Item::element_mut) {
        match child.name() {
            // Written in two ways already.
            "AlternateContent" => {}
            "sp" if holds_math(child) => {
                let shape = std::mem::replace(child, Element::new("mc:AlternateContent"));
                let choice = Element::new("mc:Choice")
                    .with("xmlns:a14", A14)
                    .with("Requires", "a14")
                    .holding(shape);
                child.tag.set("xmlns:mc", MC);
                child.items.push(Item::Element(choice));
                child.items.push(Item::Element(Element::new("mc:Fallback")));
            }
            _ => wrap_equations(child),
        }
    }
}

/// Makes what a reader without equations is given (`mc:Fallback`) the
/// shape as it now is, each equation in linear form, as Excel writes it.
pub(super) fn refresh_fallbacks(element: &mut Element) {
    fn flatten(element: &mut Element) {
        for child in element.items.iter_mut().filter_map(Item::element_mut) {
            if child.tag.name != MATH {
                flatten(child);
                continue;
            }
            let mut run = Element::new("a:r");
            run.items
                .extend(omml::first_look(child).cloned().map(Item::Element));
            let text = edit::cleaned(&zone_of(child, false).unwrap_or_default());
            *child = run_of(&run, &text);
        }
    }
    for child in element.items.iter_mut().filter_map(Item::element_mut) {
        refresh_fallbacks(child);
    }
    if element.name() != "AlternateContent" {
        return;
    }
    let ways = || element.items.iter().filter_map(Item::element);
    let Some(choice) = ways().find(|e| e.name() == "Choice" && holds_math(e)) else {
        return;
    };
    let mut items = choice.items.clone();
    for item in items.iter_mut().filter_map(Item::element_mut) {
        flatten(item);
    }
    if let Some(fallback) = element.child_mut("Fallback") {
        fallback.items = items;
    }
}
