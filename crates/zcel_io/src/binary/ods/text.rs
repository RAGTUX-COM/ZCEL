//! The text of a cell, a note or a header: paragraphs, with the spaces
//! OpenDocument spells out and the runs that look another way.

use std::collections::HashMap;

use super::super::model::Rich;
use super::super::xml::{Child, Node};

/// Excel's longest text in a cell. A file can ask for any number of
/// spaces in a few bytes.
const MAX_TEXT: usize = 32_767;

/// Spans inside one another whose styles count. Each run of a text has all
/// of those it is in, so a file could ask for their product.
const MAX_STYLES: usize = 16;

/// The longest name of a style that is looked for.
const MAX_NAME: usize = 1024;

/// Text as it is gathered.
#[derive(Debug, Default)]
pub(super) struct Words {
    pub text: String,
    /// Where each run starts, in UTF-16 units, and the styles it has: a
    /// place in `known` and one more, or 0 for none.
    pub runs: Vec<(usize, usize)>,
    /// The styles met: each with that of the span around it, numbered as
    /// in `runs`.
    known: Vec<(usize, String)>,
    places: HashMap<(usize, String), usize>,
    units: usize,
    /// White space here adds nothing: a paragraph starts, or the last
    /// character was white space too.
    spaced: bool,
    paragraphs: usize,
    /// Ends of paragraphs before what comes next, which look like it.
    ends: usize,
    /// The styles of the spans open now, as in `runs`.
    styles: Vec<usize>,
    /// The first link in it, and whether there are more.
    pub link: Option<String>,
    pub more_links: bool,
    /// There was more than a cell holds.
    pub cut: bool,
}

impl Words {
    fn put(&mut self, c: char) {
        for _ in 0..std::mem::take(&mut self.ends) {
            self.add('\n');
        }
        self.add(c);
    }

    fn add(&mut self, c: char) {
        if self.units + c.len_utf16() > MAX_TEXT {
            self.cut = true;
            return;
        }
        let styles = self.runs.last().map_or(0, |(_, s)| *s);
        let now = self.styles.last().copied().unwrap_or(0);
        if styles != now {
            self.runs.push((self.units, now));
        }
        self.text.push(c);
        self.units += c.len_utf16();
    }

    /// Text as the file has it, where any white space is one space.
    fn push(&mut self, text: &str) {
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                if !self.spaced {
                    self.put(' ');
                }
                self.spaced = true;
            } else {
                self.put(c);
                self.spaced = false;
            }
        }
    }

    fn exact(&mut self, c: char, count: u32) {
        for _ in 0..count {
            if self.cut {
                return;
            }
            self.put(c);
        }
        self.spaced = false;
    }

    /// Text whose spaces all count.
    pub(super) fn verbatim(&mut self, text: &str) {
        for c in text.chars() {
            self.exact(c, 1);
        }
    }

    /// Another paragraph, `<text:p>` or a list of them.
    pub(super) fn paragraph(&mut self, node: &Node) {
        if self.paragraphs > 0 {
            self.ends += 1;
        }
        self.paragraphs += 1;
        self.spaced = true;
        self.inside(node);
    }

    fn inside(&mut self, node: &Node) {
        for child in &node.children {
            let node = match child {
                Child::Text(text) => {
                    self.push(text);
                    continue;
                }
                Child::Node(node) => node,
            };
            match node.tag.name.as_str() {
                "text:s" => self.exact(' ', node.tag.count("text:c")),
                "text:tab" => self.exact('\t', 1),
                "text:line-break" => self.exact('\n', 1),
                "text:span" => {
                    let open = self.styles.len();
                    if let Some(style) = node.get("text:style-name")
                        && open < MAX_STYLES
                        && style.len() <= MAX_NAME
                    {
                        let around = self.styles.last().copied().unwrap_or(0);
                        let style = (around, style.to_owned());
                        let place = *self.places.entry(style).or_insert_with_key(|style| {
                            self.known.push(style.clone());
                            self.known.len()
                        });
                        self.styles.push(place);
                    }
                    self.inside(node);
                    self.styles.truncate(open);
                }
                "text:a" => {
                    if let Some(link) = node.get("xlink:href") {
                        match &self.link {
                            None => self.link = Some(link.to_owned()),
                            Some(first) => self.more_links |= first != link,
                        }
                    }
                    self.inside(node);
                }
                // A ruby's reading, notes and drawings in the text.
                "text:ruby-text" | "office:annotation" | "text:note" => {}
                name if name.starts_with("draw:") => {}
                _ => self.inside(node),
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The names of the styles `place` of `runs` stands for, the innermost
    /// last.
    fn names(&self, mut place: usize) -> Vec<String> {
        let mut out = Vec::new();
        while let Some((around, name)) = place.checked_sub(1).map(|at| &self.known[at]) {
            out.push(name.clone());
            place = *around;
        }
        out.reverse();
        out
    }

    /// The text with the font of each run, which `font` finds by its
    /// styles, the innermost last.
    pub(super) fn rich(self, mut font: impl FnMut(&[String]) -> usize) -> Rich {
        let mut fonts: HashMap<usize, usize> = HashMap::new();
        let mut font = |styles: usize| {
            let find = || font(&self.names(styles));
            *fonts.entry(styles).or_insert_with(find)
        };
        let runs = self
            .runs
            .iter()
            // Text that looks like the cell says so where it is not first.
            .map(|(at, styles)| (*at, (*at > 0 || *styles != 0).then(|| font(*styles))))
            .collect();
        Rich {
            text: self.text,
            runs,
        }
    }
}

/// The paragraphs among what `node` holds.
pub(super) fn paragraphs(node: &Node) -> Words {
    let mut words = Words::default();
    add(node, &mut words);
    for _ in 0..std::mem::take(&mut words.ends) {
        words.add('\n');
    }
    words
}

fn add(node: &Node, words: &mut Words) {
    for child in node.nodes() {
        match child.tag.name.as_str() {
            "text:p" | "text:h" => words.paragraph(child),
            "text:list" | "text:list-item" => add(child, words),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::xml::Pull;
    use super::*;

    fn read(xml: &str) -> Words {
        let whole = Pull::new(format!("<a>{xml}</a>").as_bytes()).all();
        paragraphs(whole.child("a").unwrap())
    }

    #[test]
    fn spaces_are_one_unless_they_are_spelled_out() {
        let words = read(
            "<text:p>\n  a  <text:s text:c=\"2\"/>b<text:tab/>c<text:line-break/>d</text:p><text:p>e &amp; f</text:p>",
        );
        assert_eq!(words.text, "a   b\tc\nd\ne & f");
        assert!(words.runs.is_empty());
    }

    #[test]
    fn spaces_past_what_a_cell_holds_are_left_out() {
        let words = read(r#"<text:p>a<text:s text:c="4000000000"/>b</text:p>"#);
        assert_eq!(words.text.len(), MAX_TEXT);
        assert!(words.cut);
    }

    #[test]
    fn runs_start_where_the_styles_change() {
        let words = read(
            r#"<text:p>plain <text:span text:style-name="T1">b<text:span text:style-name="T2">𝄞c</text:span></text:span><text:span text:style-name="T1"> d</text:span>e</text:p>"#,
        );
        assert_eq!(words.text, "plain b𝄞c de");
        let styles =
            |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        let runs: Vec<_> = words
            .runs
            .iter()
            .map(|(at, place)| (*at, words.names(*place)))
            .collect();
        assert_eq!(
            runs,
            [
                (6, styles(&["T1"])),
                (7, styles(&["T1", "T2"])),
                (10, styles(&["T1"])),
                (12, styles(&[])),
            ]
        );
    }

    /// Every run has the styles of all the spans it is in: only so many,
    /// and the font of each lot of them is found once.
    #[test]
    fn styles_inside_one_another_are_looked_up_once() {
        let deep = |inner: &str| {
            let open: String = (0..150)
                .map(|n| format!(r#"<text:span text:style-name="S{n}">"#))
                .collect();
            format!("{open}{inner}{}", "</text:span>".repeat(150))
        };
        let words = read(&format!(
            "<text:p>{}</text:p>",
            (deep("a") + "b").repeat(50)
        ));
        assert_eq!(words.runs.len(), 100);
        let mut asked = Vec::new();
        let rich = words.rich(|styles| {
            asked.push(styles.len());
            asked.len()
        });
        assert_eq!(rich.runs.len(), 100);
        assert_eq!(asked, [MAX_STYLES, 0]);
    }

    #[test]
    fn a_link_is_the_first_of_the_text() {
        let words = read(
            r#"<text:p><text:a xlink:href="u">x</text:a><text:a xlink:href="v">y</text:a></text:p>"#,
        );
        assert_eq!(words.link.as_deref(), Some("u"));
        assert!(words.more_links);
        assert_eq!(words.text, "xy");
    }
}
