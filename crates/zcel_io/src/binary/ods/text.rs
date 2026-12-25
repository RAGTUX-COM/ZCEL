//! The text of a cell, a note or a header: paragraphs, with the spaces
//! OpenDocument spells out and the runs that look another way.

use super::super::model::Rich;
use super::super::xml::{Child, Node};

/// Excel's longest text in a cell. A file can ask for any number of
/// spaces in a few bytes.
const MAX_TEXT: usize = 32_767;

/// Text as it is gathered.
#[derive(Debug, Default)]
pub(super) struct Words {
    pub text: String,
    /// Where each run starts, in UTF-16 units, and the styles it has, the
    /// innermost last.
    pub runs: Vec<(usize, Vec<String>)>,
    units: usize,
    /// White space here adds nothing: a paragraph starts, or the last
    /// character was white space too.
    spaced: bool,
    paragraphs: usize,
    /// Ends of paragraphs before what comes next, which look like it.
    ends: usize,
    styles: Vec<String>,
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
        let styles = self.runs.last().map_or(&[][..], |(_, s)| s.as_slice());
        if styles != self.styles {
            self.runs.push((self.units, self.styles.clone()));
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
                    let style = node.get("text:style-name");
                    self.styles.extend(style.map(str::to_owned));
                    self.inside(node);
                    if style.is_some() {
                        self.styles.pop();
                    }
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

    /// The text with the font of each run, which `font` finds by its
    /// styles.
    pub(super) fn rich(self, mut font: impl FnMut(&[String]) -> usize) -> Rich {
        let runs = self
            .runs
            .iter()
            // Text that looks like the cell says so where it is not first.
            .map(|(at, styles)| (*at, (*at > 0 || !styles.is_empty()).then(|| font(styles))))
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
        assert_eq!(
            words.runs,
            [
                (6, styles(&["T1"])),
                (7, styles(&["T1", "T2"])),
                (10, styles(&["T1"])),
                (12, styles(&[])),
            ]
        );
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
