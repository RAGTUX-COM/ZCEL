//! XML taken apart to be changed: every element with its attributes as
//! written, and what is between elements kept as it is.

use quick_xml::Reader;
use quick_xml::events::Event;

use super::super::{Tag, local};

#[derive(Debug, Clone)]
pub(super) struct Element {
    pub tag: Tag,
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub(super) enum Item {
    Element(Element),
    /// Text, a comment or the like, as written.
    Raw(String),
}

impl Item {
    pub fn element(&self) -> Option<&Element> {
        match self {
            Self::Element(e) => Some(e),
            Self::Raw(_) => None,
        }
    }

    pub fn element_mut(&mut self) -> Option<&mut Element> {
        match self {
            Self::Element(e) => Some(e),
            Self::Raw(_) => None,
        }
    }
}

impl Element {
    pub fn new(name: &str) -> Self {
        Self {
            tag: Tag {
                name: name.to_owned(),
                attrs: Vec::new(),
            },
            items: Vec::new(),
        }
    }

    /// With an attribute, its value as written.
    pub fn with(mut self, key: &str, value: impl Into<String>) -> Self {
        self.tag.set(key, value);
        self
    }

    pub fn holding(mut self, child: Self) -> Self {
        self.items.push(Item::Element(child));
        self
    }

    /// The element `xml` holds, if it is whole and not nested deeper than
    /// any is.
    pub fn parse(xml: &str) -> Option<Self> {
        let mut reader = Reader::from_str(xml);
        let mut open: Vec<Self> = Vec::new();
        loop {
            let before = reader.buffer_position() as usize;
            let mut done = None;
            match reader.read_event().ok()? {
                Event::Start(_) if open.len() >= super::super::MAX_NESTING => return None,
                Event::Start(e) => {
                    let tag = Tag::from_start(&e)?;
                    open.push(Self {
                        tag,
                        items: Vec::new(),
                    });
                }
                Event::Empty(e) => {
                    done = Some(Self {
                        tag: Tag::from_start(&e)?,
                        items: Vec::new(),
                    });
                }
                Event::End(_) => done = Some(open.pop()?),
                Event::Eof => return None,
                _ => {
                    let raw = xml.get(before..reader.buffer_position() as usize)?;
                    if let Some(parent) = open.last_mut() {
                        parent.items.push(Item::Raw(raw.to_owned()));
                    }
                }
            }
            if let Some(element) = done {
                match open.last_mut() {
                    Some(parent) => parent.items.push(Item::Element(element)),
                    None => return Some(element),
                }
            }
        }
    }

    pub fn to_xml(&self) -> String {
        let inner: String = self
            .items
            .iter()
            .map(|item| match item {
                Item::Element(e) => e.to_xml(),
                Item::Raw(raw) => raw.clone(),
            })
            .collect();
        self.tag.to_xml(&inner)
    }

    /// Its name without the prefix.
    pub fn name(&self) -> &str {
        local(&self.tag.name)
    }

    pub fn child(&self, name: &str) -> Option<&Self> {
        self.items
            .iter()
            .filter_map(Item::element)
            .find(|e| e.name() == name)
    }

    pub fn child_mut(&mut self, name: &str) -> Option<&mut Self> {
        self.items
            .iter_mut()
            .filter_map(Item::element_mut)
            .find(|e| e.name() == name)
    }

    /// Puts `child` in where `order` has it, in the place of what says the
    /// same thing. Its prefix is the file's own where that is another.
    pub fn put(&mut self, child: Self, order: &[&[&str]]) {
        let slot = |name: &str| order.iter().position(|s| s.contains(&name));
        let place = slot(child.name());
        self.items
            .retain(|i| i.element().is_none_or(|e| slot(e.name()) != place));
        let at = self
            .items
            .iter()
            .position(|i| i.element().is_some_and(|e| slot(e.name()) > place))
            .unwrap_or(self.items.len());
        self.items.insert(at, Item::Element(child));
    }

    /// The child called as `name` is, put in where `order` has it when
    /// there is none.
    pub fn child_or(&mut self, name: &str, order: &[&[&str]]) -> &mut Self {
        let own = local(name);
        if self.child_mut(own).is_none() {
            self.put(Self::new(name), order);
        }
        self.child_mut(own).expect("it was just put in")
    }

    pub fn remove(&mut self, names: &[&str]) {
        self.items
            .retain(|i| i.element().is_none_or(|e| !names.contains(&e.name())));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::MAX_NESTING;
    use super::*;

    #[test]
    fn elements_nested_without_end_are_not_read() {
        let nested = |depth: usize| "<a>".repeat(depth) + &"</a>".repeat(depth);
        assert!(Element::parse(&nested(1_000_000)).is_none());
        assert!(Element::parse(&nested(MAX_NESTING + 1)).is_none());
        let deepest = nested(MAX_NESTING);
        assert_eq!(
            Element::parse(&deepest).unwrap().to_xml(),
            deepest.replace("<a></a>", "<a/>")
        );
    }
}
