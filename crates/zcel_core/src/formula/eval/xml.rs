//! A reader of XML text for FILTERXML: the tree XPath walks.
//!
//! It takes what Excel's parser (MSXML) takes of XML 1.0: one root
//! element, attributes, text with the five named entities and character
//! references, CDATA sections, comments, processing instructions and
//! namespace declarations. A document type declaration is refused, as
//! Excel refuses it, and so is anything not well formed.
//!
//! White space follows MSXML with its default of not preserving it: text
//! that is only white space between two pieces of markup is not a node,
//! though it is still part of the text of the elements around it; and
//! what FILTERXML shows of an element's text has the ends of each piece
//! trimmed. `xml:space="preserve"` turns both off.

use crate::format::{date_serial, is_date_of};

/// What a node is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Kind {
    Root,
    Element,
    Attribute,
    Namespace,
    Text,
    Comment,
    Instruction,
}

pub(super) struct Node {
    pub kind: Kind,
    /// An element's or attribute's name as written, prefix included; a
    /// processing instruction's target; a namespace node's prefix.
    pub name: String,
    /// An attribute's value, the characters of text, a comment's or an
    /// instruction's content, a namespace's URI.
    pub value: String,
    /// Text: what Excel shows of it as part of its element's value.
    pub shown: String,
    /// Text: how many nodes MSXML has it as (a CDATA section and the text
    /// beside it are one node to XPath and two when returned).
    pub pieces: usize,
    /// Text that is white space between markup: no node to XPath, but
    /// part of the string value of what holds it.
    pub hidden: bool,
    /// The namespace URI of an element or attribute.
    pub uri: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub attributes: Vec<usize>,
    pub namespaces: Vec<usize>,
    /// The last node of this one's subtree; nodes are numbered in
    /// document order.
    pub end: usize,
}

impl Node {
    fn new(kind: Kind, name: &str, value: &str, parent: Option<usize>) -> Node {
        Node {
            kind,
            name: name.to_owned(),
            value: value.to_owned(),
            shown: String::new(),
            pieces: 1,
            hidden: false,
            uri: String::new(),
            parent,
            children: Vec::new(),
            attributes: Vec::new(),
            namespaces: Vec::new(),
            end: 0,
        }
    }
}

pub(super) struct Document {
    pub nodes: Vec<Node>,
}

const XML_URI: &str = "http://www.w3.org/XML/1998/namespace";

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

pub(super) fn is_name_start(c: char) -> bool {
    c == '_' || c == ':' || c.is_ascii_alphabetic() || (!c.is_ascii() && c.is_alphabetic())
}

pub(super) fn is_name_char(c: char) -> bool {
    is_name_start(c)
        || c.is_ascii_digit()
        || matches!(c, '-' | '.' | '\u{B7}' | '\u{300}'..='\u{36F}')
        || (!c.is_ascii() && c.is_alphanumeric())
}

/// A character XML 1.0 allows in a document.
fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | ' '..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..)
}

/// A name with at most one colon, which is at neither end.
fn is_qualified(name: &str) -> bool {
    let mut parts = name.split(':');
    let ok = |part: Option<&str>| part.is_some_and(|p| !p.is_empty());
    match (parts.next(), parts.next(), parts.next()) {
        (first, None, _) => ok(first),
        (first, second, None) => ok(first) && ok(second),
        _ => false,
    }
}

/// The text a run of character data builds up, until markup ends it.
#[derive(Default)]
struct Run {
    value: String,
    shown: String,
    pieces: usize,
    visible: bool,
    any: bool,
}

/// The namespace bindings in scope, and whether white space is kept.
#[derive(Clone)]
struct Scope {
    bindings: Vec<(String, String)>,
    preserve: bool,
}

struct Reader<'a> {
    rest: &'a str,
    nodes: Vec<Node>,
    /// The open elements, innermost last, each with its scope.
    open: Vec<(usize, Scope)>,
    run: Run,
}

impl<'a> Reader<'a> {
    fn eat(&mut self, token: &str) -> bool {
        match self.rest.strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, token: &str) -> Option<()> {
        self.eat(token).then_some(())
    }

    fn spaces(&mut self) -> bool {
        let trimmed = self.rest.trim_start_matches(is_space);
        let any = trimmed.len() != self.rest.len();
        self.rest = trimmed;
        any
    }

    /// Everything up to `end`, which is consumed too.
    fn until(&mut self, end: &str) -> Option<&'a str> {
        let at = self.rest.find(end)?;
        let found = &self.rest[..at];
        self.rest = &self.rest[at + end.len()..];
        found.chars().all(is_char).then_some(found)
    }

    fn name(&mut self) -> Option<&'a str> {
        let first = self.rest.chars().next().filter(|c| is_name_start(*c))?;
        let len = self.rest[first.len_utf8()..]
            .find(|c| !is_name_char(c))
            .map_or(self.rest.len(), |i| i + first.len_utf8());
        let name = &self.rest[..len];
        self.rest = &self.rest[len..];
        Some(name)
    }

    /// The character an entity or character reference stands for; the
    /// `&` is already read.
    fn reference(&mut self) -> Option<char> {
        let body = self.until(";")?;
        let code = if let Some(hex) = body.strip_prefix("#x") {
            (!hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()))
                .then(|| u32::from_str_radix(hex, 16).ok())??
        } else if let Some(decimal) = body.strip_prefix('#') {
            (!decimal.is_empty() && decimal.chars().all(|c| c.is_ascii_digit()))
                .then(|| decimal.parse::<u32>().ok())??
        } else {
            return match body {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => None,
            };
        };
        char::from_u32(code).filter(|c| is_char(*c))
    }

    fn top(&self) -> Option<usize> {
        self.open.last().map(|(i, _)| *i)
    }

    /// Adds a node under the innermost open element, or under the root.
    fn push(&mut self, mut node: Node) -> usize {
        let parent = self.top().unwrap_or(0);
        node.parent = Some(parent);
        let index = self.nodes.len();
        node.end = index;
        self.nodes.push(node);
        self.nodes[parent].children.push(index);
        index
    }

    /// Ends the run of character data, making its text node.
    fn flush(&mut self) {
        let run = std::mem::take(&mut self.run);
        if !run.any {
            return;
        }
        let mut node = Node::new(Kind::Text, "", &run.value, None);
        node.shown = run.shown;
        node.pieces = run.pieces.max(1);
        node.hidden = !run.visible;
        self.push(node);
    }

    /// Character data up to the next `<`.
    fn text(&mut self) -> Option<()> {
        let preserve = self.open.last().is_some_and(|(_, scope)| scope.preserve);
        let mut piece = String::new();
        let mut only_space = true;
        while let Some(c) = self.rest.chars().next() {
            if c == '<' {
                break;
            }
            self.rest = &self.rest[c.len_utf8()..];
            if c == '&' {
                piece.push(self.reference()?);
                only_space = false;
            } else {
                if !is_char(c) || (c == '>' && piece.ends_with("]]")) {
                    return None;
                }
                only_space &= is_space(c);
                piece.push(c);
            }
        }
        if self.open.is_empty() {
            // Outside the root element only white space may stand.
            return only_space.then_some(());
        }
        self.run.any = true;
        self.run.value.push_str(&piece);
        if preserve {
            self.run.shown.push_str(&piece);
        } else {
            self.run.shown.push_str(piece.trim_matches(is_space));
        }
        if preserve || !only_space {
            self.run.visible = true;
            self.run.pieces += 1;
        }
        Some(())
    }

    /// `<?target content?>`, the `<?` already read.
    fn instruction(&mut self) -> Option<()> {
        let target = self.name()?;
        if target.eq_ignore_ascii_case("xml") || target.contains(':') {
            return None;
        }
        let content = if self.eat("?>") {
            ""
        } else {
            self.spaces().then_some(())?;
            self.until("?>")?
        };
        self.flush();
        self.push(Node::new(Kind::Instruction, target, content, None));
        Some(())
    }

    /// `<!--content-->`, the `<!--` already read.
    fn comment(&mut self) -> Option<()> {
        let content = self.until("-->")?;
        if content.contains("--") || content.ends_with('-') {
            return None;
        }
        self.flush();
        self.push(Node::new(Kind::Comment, "", content, None));
        Some(())
    }

    /// The declaration a document may start with.
    fn declaration(&mut self) -> Option<()> {
        let Some(rest) = self.rest.strip_prefix("<?xml") else {
            return Some(());
        };
        if !rest.starts_with(is_space) {
            // Some other instruction whose target starts with "xml".
            return Some(());
        }
        self.rest = rest;
        let content = self.until("?>")?;
        let mut inner = Reader {
            rest: content,
            nodes: Vec::new(),
            open: Vec::new(),
            run: Run::default(),
        };
        let mut expected = ["version", "encoding", "standalone"].iter();
        let mut seen_version = false;
        loop {
            let spaced = inner.spaces();
            if inner.rest.is_empty() {
                break;
            }
            spaced.then_some(())?;
            let name = inner.name()?;
            expected.find(|e| **e == name)?;
            let value = inner.attribute_value()?;
            if name == "version" {
                (value == "1.0").then_some(())?;
                seen_version = true;
            }
        }
        seen_version.then_some(())
    }

    /// `= "value"` after an attribute's name, references resolved.
    fn attribute_value(&mut self) -> Option<String> {
        self.spaces();
        self.expect("=")?;
        self.spaces();
        let quote = self
            .rest
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))?;
        self.rest = &self.rest[1..];
        let mut value = String::new();
        loop {
            let c = self.rest.chars().next()?;
            self.rest = &self.rest[c.len_utf8()..];
            match c {
                c if c == quote => return Some(value),
                '<' => return None,
                '&' => value.push(self.reference()?),
                // A literal tab or line break in a value is a space.
                '\t' | '\n' | '\r' => value.push(' '),
                c if is_char(c) => value.push(c),
                _ => return None,
            }
        }
    }

    /// A start tag, the `<` already read: the element, its namespace
    /// nodes and its attributes.
    fn start_tag(&mut self) -> Option<()> {
        let name = self.name()?;
        is_qualified(name).then_some(())?;
        let mut attributes: Vec<(&str, String)> = Vec::new();
        let empty = loop {
            let spaced = self.spaces();
            if self.eat("/>") {
                break true;
            }
            if self.eat(">") {
                break false;
            }
            spaced.then_some(())?;
            let attribute = self.name()?;
            let value = self.attribute_value()?;
            if attributes.iter().any(|(n, _)| *n == attribute) {
                return None;
            }
            attributes.push((attribute, value));
        };
        if self.open.is_empty()
            && self.nodes[0]
                .children
                .iter()
                .any(|&c| self.nodes[c].kind == Kind::Element)
        {
            // A second root element.
            return None;
        }
        let mut scope = self.open.last().map_or_else(
            || Scope {
                bindings: vec![("xml".to_owned(), XML_URI.to_owned())],
                preserve: false,
            },
            |(_, scope)| scope.clone(),
        );
        for (attribute, value) in &attributes {
            let prefix = match attribute.strip_prefix("xmlns") {
                Some("") => "",
                Some(rest) => match rest.strip_prefix(':') {
                    Some(prefix) => prefix,
                    None => continue,
                },
                None => continue,
            };
            if prefix == "xml" || prefix == "xmlns" || (value.is_empty() && !prefix.is_empty()) {
                return None;
            }
            scope.bindings.retain(|(p, _)| p != prefix);
            if !value.is_empty() {
                scope.bindings.push((prefix.to_owned(), value.clone()));
            }
        }
        let lookup = |prefix: &str| -> Option<String> {
            scope
                .bindings
                .iter()
                .find(|(p, _)| p == prefix)
                .map(|(_, uri)| uri.clone())
        };
        self.flush();
        let mut element = Node::new(Kind::Element, name, "", None);
        element.uri = match name.split_once(':') {
            Some((prefix, _)) => lookup(prefix)?,
            None => lookup("").unwrap_or_default(),
        };
        let index = self.push(element);
        for (prefix, uri) in &scope.bindings {
            let at = self.nodes.len();
            let mut node = Node::new(Kind::Namespace, prefix, uri, Some(index));
            node.end = at;
            self.nodes.push(node);
            self.nodes[index].namespaces.push(at);
        }
        for (attribute, value) in attributes {
            if attribute == "xmlns" || attribute.starts_with("xmlns:") {
                continue;
            }
            is_qualified(attribute).then_some(())?;
            let at = self.nodes.len();
            let mut node = Node::new(Kind::Attribute, attribute, &value, Some(index));
            node.end = at;
            if let Some((prefix, _)) = attribute.split_once(':') {
                node.uri = lookup(prefix)?;
            }
            if attribute == "xml:space" {
                scope.preserve = value == "preserve";
            }
            self.nodes.push(node);
            self.nodes[index].attributes.push(at);
        }
        self.open.push((index, scope));
        if empty {
            self.close();
        }
        Some(())
    }

    fn close(&mut self) {
        self.flush();
        if let Some((index, _)) = self.open.pop() {
            self.nodes[index].end = self.nodes.len() - 1;
        }
    }

    fn document(mut self) -> Option<Document> {
        self.declaration()?;
        while !self.rest.is_empty() {
            if !self.rest.starts_with('<') {
                self.text()?;
            } else if self.eat("<!--") {
                self.comment()?;
            } else if self.eat("<![CDATA[") {
                self.top()?;
                let content = self.until("]]>")?;
                self.run.any = true;
                self.run.visible = true;
                self.run.pieces += 1;
                self.run.value.push_str(content);
                self.run.shown.push_str(content);
            } else if self.eat("<?") {
                self.instruction()?;
            } else if self.eat("</") {
                let name = self.name()?;
                self.spaces();
                self.expect(">")?;
                let open = self.top()?;
                (self.nodes[open].name == name).then_some(())?;
                self.close();
            } else if self.eat("<") {
                self.start_tag()?;
            }
        }
        let rooted = self.nodes[0]
            .children
            .iter()
            .any(|&c| self.nodes[c].kind == Kind::Element);
        if !self.open.is_empty() || !rooted {
            return None;
        }
        self.nodes[0].end = self.nodes.len() - 1;
        Some(Document { nodes: self.nodes })
    }
}

impl Document {
    /// The tree of `text`, or `None` where it is not XML that Excel takes.
    pub(super) fn parse(text: &str) -> Option<Document> {
        let normal;
        let text = if text.contains('\r') {
            normal = text.replace("\r\n", "\n").replace('\r', "\n");
            &normal
        } else {
            text
        };
        Reader {
            rest: text,
            nodes: vec![Node::new(Kind::Root, "", "", None)],
            open: Vec::new(),
            run: Run::default(),
        }
        .document()
    }

    /// The string value XPath gives a node.
    pub(super) fn string_value(&self, index: usize) -> String {
        let node = &self.nodes[index];
        match node.kind {
            Kind::Root | Kind::Element => self.nodes[index..=node.end]
                .iter()
                .filter(|n| n.kind == Kind::Text)
                .map(|n| n.value.as_str())
                .collect(),
            _ => node.value.clone(),
        }
    }

    /// What FILTERXML shows for a node, each `None` a `#VALUE!`: an
    /// element's own text, an attribute's value, a namespace's URI, and
    /// nothing for the other kinds or where the text is empty.
    pub(super) fn shown(&self, index: usize, out: &mut Vec<Option<String>>) {
        let node = &self.nodes[index];
        let text = match node.kind {
            Kind::Element => node
                .children
                .iter()
                .map(|&c| &self.nodes[c])
                .filter(|c| c.kind == Kind::Text)
                .map(|c| c.shown.as_str())
                .collect(),
            Kind::Attribute => node.value.trim_matches(is_space).to_owned(),
            Kind::Namespace => node.value.clone(),
            Kind::Text => {
                out.extend(std::iter::repeat_n(None, node.pieces));
                return;
            }
            Kind::Root | Kind::Comment | Kind::Instruction => String::new(),
        };
        out.push((!text.is_empty()).then_some(text));
    }
}

/// The 1900-system serial of a date and time as XML writes one,
/// `2024-01-15T10:30:00Z`, which Excel reads in a node though not in a
/// cell. The time may stop after any of its parts, and with the `T` or
/// the `Z` the date does alone; another time zone keeps it text. (Excel
/// makes something odd of more than three decimals of a second, 0.945
/// seconds of `.9996`; here they are what they say.)
fn iso_date_time(text: &str) -> Option<f64> {
    let text = text.strip_suffix('Z').unwrap_or(text);
    let (date, time) = text.split_once('T').unwrap_or((text, ""));
    let digits = |s: &str, len: usize| -> Option<i64> {
        (s.len() == len && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let mut parts = date.splitn(3, '-');
    let (y, m, d) = (
        digits(parts.next()?, 4)?,
        digits(parts.next()?, 2)?,
        digits(parts.next()?, 2)?,
    );
    if !is_date_of(y, m, d) {
        return None;
    }
    let (clock, fraction) = match time.split_once('.') {
        Some((clock, f)) if clock.len() == 8 && digits(f, f.len()).is_some() => {
            (clock, format!("0.{f}").parse().ok()?)
        }
        Some(_) => return None,
        None => (time, 0.),
    };
    let mut units = [0; 3];
    if !clock.is_empty() {
        let mut parts = clock.split(':');
        for unit in &mut units {
            *unit = match parts.next() {
                Some(part) => digits(part, 2)?,
                None => break,
            };
        }
        if parts.next().is_some() {
            return None;
        }
    }
    let [hour, minute, second] = units;
    let seconds = (hour * 3600 + minute * 60 + second) as f64 + fraction;
    // Midnight may be written as the end of the day.
    (minute < 60 && second < 60 && seconds <= 86_400.)
        .then(|| date_serial(y, m, d) + seconds / 86_400.)
}

impl super::Eval<'_> {
    /// FILTERXML: the nodes an XPath expression selects from XML text,
    /// down a column. Each node gives what Excel shows for it, read as a
    /// cell reads what is typed into it (a number, a date, TRUE), except
    /// that text which looks like a formula or an error stays text.
    /// Anything else is `#VALUE!`: text that is not XML, an expression
    /// that is not XPath or does not select nodes, and no nodes found.
    pub(super) fn filter_xml(&self, args: &[super::Arg]) -> super::Result<super::Value> {
        use super::Value;
        use crate::{CellError, CellValue};
        let xml = self.arg_scalar(&args[0]).to_text()?;
        let xpath = self.arg_scalar(&args[1]).to_text()?;
        let shown = Document::parse(&xml)
            .and_then(|doc| {
                let mut shown = Vec::new();
                for node in super::xpath::select(&doc, &xpath)? {
                    doc.shown(node, &mut shown);
                }
                Some(shown)
            })
            .filter(|shown| !shown.is_empty())
            .ok_or(CellError::Value)?;
        let system = self.cells.date_system();
        let value = |text: &Option<String>| -> Value {
            let Some(text) = text else {
                return Value::Error(CellError::Value);
            };
            // Only the white space XML knows is set aside around a
            // number: a no-break space keeps the text as text.
            let core = text.trim_matches(is_space);
            if text.starts_with(['\'', '=']) || core.trim() != core {
                return Value::Text(text.clone());
            }
            match CellValue::parse_input_in(text, system) {
                Some((CellValue::Number(n), _)) => Value::Number(n),
                Some((CellValue::Bool(b), _)) => Value::Bool(b),
                _ => match iso_date_time(core) {
                    Some(n) => Value::Number(system.from_1900(n)),
                    None => Value::Text(text.clone()),
                },
            }
        };
        if let [one] = &shown[..] {
            return Ok(value(one));
        }
        let rows = u32::try_from(shown.len()).map_err(|_| CellError::Value)?;
        Ok(super::array::Array::build(rows, 1, |r, _| value(&shown[r as usize]))?.into_value())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Excel reads these in a node.
    #[test]
    fn dates_and_times_as_xml_writes_them() {
        for (text, want) in [
            ("2024-01-15T10:30:00", Some(45306.4375)),
            ("2024-01-15T10:30", Some(45306.4375)),
            ("2024-01-15T10:30:00Z", Some(45306.4375)),
            ("2024-01-15T10", Some(45306. + 10. / 24.)),
            ("2024-01-15T", Some(45306.)),
            ("2024-01-15Z", Some(45306.)),
            ("2024-01-15T24:00:00", Some(45307.)),
            ("1900-02-29T00:00:00", Some(60.)),
            ("2024-01-15T10:30:00.5", Some(45306.437505787037)),
            ("2024-01-15T10:30:00+02:00", None),
            ("2024-1-15T10:30:00", None),
            ("2024-01-15t10:30:00", None),
            ("2024-01-15T1:30:00", None),
            ("2024-01-15T25:00:00", None),
            ("2024-01-15T10:30:60", None),
            ("2024-02-30T10:00:00", None),
            ("1899-12-31T00:00:00", None),
            ("T10:30:00", None),
        ] {
            let got = iso_date_time(text);
            let same = match (got, want) {
                (Some(a), Some(b)) => (a - b).abs() < 1e-9,
                (a, b) => a == b,
            };
            assert!(same, "{text}: {got:?}, Excel {want:?}");
        }
    }
}
