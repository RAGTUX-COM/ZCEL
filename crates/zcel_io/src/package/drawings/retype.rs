//! The text of a shape typed over: the letters that stay keep their run,
//! with all it says of them, and the paragraphs that stay keep theirs.

use super::super::{escape, unescape};
use super::tree::{Element, Item};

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

fn text_of(run: &mut Element) -> String {
    if run.name() == "br" {
        return "\n".to_owned();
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
    unescape(&raw)
}

/// Makes `text` the text of `body`, a paragraph to a line.
pub(super) fn retype(body: &mut Element, text: &str) {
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
            if !matches!(run.name(), "r" | "br" | "fld") {
                continue;
            }
            let text = text_of(run);
            old.extend(text.chars().map(|char| Letter {
                char,
                run: Some(runs.len()),
                paragraph,
            }));
            runs.push((run.clone(), text));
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
            out.items.push(Item::Element(match run {
                Some(run) if runs[run].1 == text => runs[run].0.clone(),
                Some(run) => run_of(&runs[run].0, &text),
                None => run_of(&plain(was), &text),
            }));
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
            }
        }
        see(paragraph.child_or("a:endParaRPr", PARAGRAPH));
    }
}
