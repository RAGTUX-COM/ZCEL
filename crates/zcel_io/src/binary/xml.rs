//! The XML of an .ods file's parts, read as a stream: a sheet can hold
//! more than there is room for at once. Small pieces of it, a style or a
//! note, are gathered whole. Nothing here fails: a part that breaks off is
//! read as far as it goes.

use std::io::BufRead;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// Elements inside one another past this many mean a file made to
/// overflow something, not a workbook.
const MAX_DEPTH: usize = 200;
/// The most elements gathered whole at once.
const MAX_NODES: usize = 4_000_000;

/// The namespaces zcel looks for and what it calls them. A file may call
/// them something else.
const SPACES: &[(&str, &str)] = &[
    ("urn:oasis:names:tc:opendocument:xmlns:office:1.0", "office"),
    ("urn:oasis:names:tc:opendocument:xmlns:table:1.0", "table"),
    ("urn:oasis:names:tc:opendocument:xmlns:text:1.0", "text"),
    ("urn:oasis:names:tc:opendocument:xmlns:style:1.0", "style"),
    ("urn:oasis:names:tc:opendocument:xmlns:drawing:1.0", "draw"),
    ("urn:oasis:names:tc:opendocument:xmlns:chart:1.0", "chart"),
    (
        "urn:oasis:names:tc:opendocument:xmlns:datastyle:1.0",
        "number",
    ),
    (
        "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0",
        "fo",
    ),
    (
        "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0",
        "svg",
    ),
    ("urn:oasis:names:tc:opendocument:xmlns:config:1.0", "config"),
    (
        "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0",
        "manifest",
    ),
    ("urn:oasis:names:tc:opendocument:xmlns:meta:1.0", "meta"),
    ("http://purl.org/dc/elements/1.1/", "dc"),
    ("http://www.w3.org/1999/xlink", "xlink"),
    ("urn:oasis:names:tc:opendocument:xmlns:dr3d:1.0", "dr3d"),
    ("http://openoffice.org/2010/chart", "chartooo"),
    ("http://openoffice.org/2004/office", "ooo"),
    ("http://openoffice.org/2010/draw", "drawooo"),
    ("http://openoffice.org/2009/table", "tableooo"),
    (
        "urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0",
        "calcext",
    ),
    (
        "urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0",
        "loext",
    ),
    ("http://openoffice.org/2010/css3-text", "css3t"),
    ("http://www.w3.org/TR/css3-text/", "css3t"),
];

/// An element's name and attributes, each as `prefix:name`.
#[derive(Debug, Clone, Default)]
pub(super) struct Tag {
    pub name: String,
    pub attrs: Vec<(String, String)>,
}

impl Tag {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    pub(super) fn is(&self, name: &str, value: &str) -> bool {
        self.get(name) == Some(value)
    }

    /// How often the element stands there, as `name` says. Excel takes
    /// none for 0 and one for a number that makes no sense.
    pub(super) fn count(&self, name: &str) -> u32 {
        match self.get(name) {
            None => 1,
            Some(text) => match text.trim().parse::<i64>() {
                Ok(n) if n >= 0 => u32::try_from(n).unwrap_or(u32::MAX),
                Ok(_) => 1,
                // More digits than any number has.
                Err(_) if text.trim().bytes().all(|b| b.is_ascii_digit()) && !text.is_empty() => {
                    u32::MAX
                }
                Err(_) => 1,
            },
        }
    }
}

/// What comes next in a part.
#[derive(Debug)]
pub(super) enum Item {
    Open(Tag),
    Close,
    Text(String),
    /// The part is at its end, or at what cannot be read.
    Over,
}

#[derive(Debug, Clone)]
pub(super) enum Child {
    Node(Node),
    Text(String),
}

/// An element with all it holds.
#[derive(Debug, Clone, Default)]
pub(super) struct Node {
    pub tag: Tag,
    pub children: Vec<Child>,
}

impl Node {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.tag.get(name)
    }

    pub(super) fn is(&self, name: &str) -> bool {
        self.tag.name == name
    }

    pub(super) fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|c| match c {
            Child::Node(node) => Some(node),
            Child::Text(_) => None,
        })
    }

    pub(super) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.nodes().filter(move |n| n.is(name))
    }

    pub(super) fn child(&self, name: &str) -> Option<&Node> {
        self.nodes().find(|n| n.is(name))
    }

    /// The text inside, that of its elements included.
    pub(super) fn text(&self) -> String {
        let mut out = String::new();
        self.add_text(&mut out);
        out
    }

    fn add_text(&self, out: &mut String) {
        for child in &self.children {
            match child {
                Child::Text(text) => out.push_str(text),
                Child::Node(node) => node.add_text(out),
            }
        }
    }
}

pub(super) struct Pull<R> {
    reader: Reader<R>,
    buffer: Vec<u8>,
    /// The last element was empty, so its end comes next.
    empty: bool,
    depth: usize,
    /// The names of the elements that are open, one after another, and
    /// where each starts.
    names: Vec<u8>,
    starts: Vec<usize>,
    /// How many elements more may be gathered now.
    nodes: usize,
    /// How many more of those that are kept.
    kept: usize,
    /// Prefixes the file has for namespaces zcel calls something else.
    renamed: Vec<(String, &'static str)>,
    /// The part broke off, or held what no workbook does.
    pub damaged: bool,
    over: bool,
    /// It has an element at all.
    any: bool,
}

impl<R: BufRead> Pull<R> {
    pub(super) fn new(source: R) -> Self {
        let mut reader = Reader::from_reader(source);
        let config = reader.config_mut();
        config.check_end_names = false;
        config.check_comments = false;
        config.trim_text(false);
        Self {
            reader,
            buffer: Vec::new(),
            empty: false,
            depth: 0,
            names: Vec::new(),
            starts: Vec::new(),
            nodes: MAX_NODES,
            kept: MAX_NODES,
            renamed: Vec::new(),
            damaged: false,
            over: false,
            any: false,
        }
    }

    pub(super) fn next(&mut self) -> Item {
        if self.empty {
            self.empty = false;
            self.depth -= 1;
            return Item::Close;
        }
        while !self.over {
            self.buffer.clear();
            let (tag, empty) = match self.reader.read_event_into(&mut self.buffer) {
                Ok(Event::Start(e)) => {
                    self.starts.push(self.names.len());
                    self.names.extend_from_slice(e.name().as_ref().as_bytes());
                    (tag(&e, &mut self.renamed), false)
                }
                Ok(Event::Empty(e)) => (tag(&e, &mut self.renamed), true),
                Ok(Event::End(e)) => {
                    // An end that is another element's ends this one.
                    let start = self.starts.pop();
                    let open = start.map(|start| &self.names[start..]);
                    self.damaged |= open != Some(e.name().as_ref().as_bytes());
                    self.names.truncate(start.unwrap_or_default());
                    if self.depth == 0 {
                        continue;
                    }
                    self.depth -= 1;
                    return Item::Close;
                }
                Ok(Event::Text(t)) => return Item::Text(t.xml10_content().into_owned()),
                Ok(Event::CData(t)) => return Item::Text(t.xml10_content().into_owned()),
                // Only the five names XML has and characters by number:
                // what a file declares itself is not looked at.
                Ok(Event::GeneralRef(r)) => {
                    let mut text = String::new();
                    crate::cells::push_reference(&mut text, &r);
                    return Item::Text(text);
                }
                Ok(Event::Eof) => {
                    self.damaged |= self.depth > 0 || !self.any;
                    self.over = true;
                    continue;
                }
                Err(_) => {
                    self.damaged = true;
                    self.over = true;
                    continue;
                }
                _ => continue,
            };
            self.any = true;
            self.depth += 1;
            if self.depth > MAX_DEPTH {
                self.damaged = true;
                self.over = true;
                continue;
            }
            self.empty = empty;
            return Item::Open(tag);
        }
        Item::Over
    }

    /// What was gathered so far is not kept, so as much again may be.
    pub(super) fn refill(&mut self) {
        self.nodes = MAX_NODES;
    }

    /// All of the element that `tag` opened, for one who keeps it until
    /// the part is read: the elements of all those are counted together.
    pub(super) fn node_kept(&mut self, tag: Tag) -> Node {
        self.nodes = self.kept;
        let node = self.node(tag);
        self.kept = self.nodes;
        self.refill();
        node
    }

    /// All of the element that `tag` opened.
    pub(super) fn node(&mut self, tag: Tag) -> Node {
        let mut node = Node {
            tag,
            children: Vec::new(),
        };
        loop {
            match self.next() {
                Item::Open(tag) => {
                    if self.nodes == 0 {
                        self.damaged = true;
                        self.over = true;
                        return node;
                    }
                    self.nodes -= 1;
                    let child = self.node(tag);
                    node.children.push(Child::Node(child));
                }
                Item::Text(text) => match node.children.last_mut() {
                    Some(Child::Text(before)) => before.push_str(&text),
                    _ => node.children.push(Child::Text(text)),
                },
                Item::Close | Item::Over => return node,
            }
        }
    }

    /// Goes past the end of the element just opened.
    pub(super) fn skip(&mut self) {
        let mut depth = 1;
        while depth > 0 {
            match self.next() {
                Item::Open(_) => depth += 1,
                Item::Close => depth -= 1,
                Item::Text(_) => {}
                Item::Over => return,
            }
        }
    }

    /// The whole part: a node without a name that holds its root.
    pub(super) fn all(&mut self) -> Node {
        let mut whole = Node::default();
        loop {
            match self.next() {
                Item::Open(tag) => {
                    let node = self.node(tag);
                    whole.children.push(Child::Node(node));
                }
                Item::Over => return whole,
                Item::Close | Item::Text(_) => {}
            }
        }
    }
}

fn tag(e: &BytesStart<'_>, renamed: &mut Vec<(String, &'static str)>) -> Tag {
    let mut attrs = Vec::new();
    for a in e.attributes().with_checks(false).flatten() {
        let Ok(value) = a.normalized_value(quick_xml::XmlVersion::default()) else {
            continue;
        };
        let key: &str = a.key.as_ref();
        if let Some(prefix) = key.strip_prefix("xmlns:") {
            let known = SPACES.iter().find(|(space, _)| *space == value);
            renamed.retain(|(p, _)| p != prefix);
            // A handful in any file: many more are no use to it.
            if let Some((_, name)) = known.filter(|(_, name)| *name != prefix)
                && renamed.len() < SPACES.len() * 2
            {
                renamed.push((prefix.to_owned(), name));
            }
            continue;
        }
        attrs.push((key.to_owned(), value.into_owned()));
    }
    let mut name = e.name().as_ref().to_owned();
    if !renamed.is_empty() {
        for text in attrs
            .iter_mut()
            .map(|(n, _)| n)
            .chain(std::iter::once(&mut name))
        {
            let Some((prefix, rest)) = text.split_once(':') else {
                continue;
            };
            if let Some((_, known)) = renamed.iter().find(|(p, _)| p == prefix) {
                *text = format!("{known}:{rest}");
            }
        }
    }
    Tag { name, attrs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_own_prefixes_are_taken_for_the_usual_ones() {
        let xml = r#"<t:table xmlns:t="urn:oasis:names:tc:opendocument:xmlns:table:1.0" t:name="a &amp; b"/>"#;
        let whole = Pull::new(xml.as_bytes()).all();
        let table = whole.child("table:table").unwrap();
        assert_eq!(table.get("table:name"), Some("a & b"));
    }

    #[test]
    fn elements_that_are_kept_are_counted_together() {
        let xml = format!("<a>{}</a>", "<b><c/><c/></b>".repeat(5));
        let mut pull = Pull::new(xml.as_bytes());
        pull.kept = 6;
        let mut gathered = 0;
        loop {
            match pull.next() {
                Item::Over => break,
                Item::Open(tag) if tag.name == "b" => {
                    pull.refill();
                    gathered += pull.node_kept(tag).children.len();
                }
                _ => {}
            }
        }
        assert!(pull.damaged && gathered <= 6, "{gathered}");
    }

    #[test]
    fn what_goes_too_deep_ends_the_part() {
        let xml = "<a>".repeat(1_000_000);
        let mut pull = Pull::new(xml.as_bytes());
        let _ = pull.all();
        assert!(pull.damaged);
    }

    #[test]
    fn entities_a_file_declares_are_not_expanded() {
        let xml =
            r#"<!DOCTYPE a [<!ENTITY b "bbbb"><!ENTITY c "&b;&b;">]><a x="&c;">1&c;2&lt;&#65;</a>"#;
        let whole = Pull::new(xml.as_bytes()).all();
        let a = whole.child("a").unwrap();
        assert_eq!(a.text(), "12<A");
        assert_eq!(a.get("x"), None);
    }

    #[test]
    fn counts_out_of_all_proportion_are_the_largest_there_is() {
        let tag = |value: &str| Tag {
            name: String::new(),
            attrs: vec![("n".into(), value.into())],
        };
        for (text, count) in [
            ("0", 0),
            ("7", 7),
            ("-3", 1),
            ("x", 1),
            ("", 1),
            ("4000000000", 4_000_000_000),
            ("99999999999", u32::MAX),
            ("99999999999999999999999", u32::MAX),
        ] {
            assert_eq!(tag(text).count("n"), count, "{text}");
        }
        assert_eq!(tag("7").count("m"), 1);
    }
}
