//! What the XML of a package holds, counted, so that what a save drops can
//! be found by machine.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// Each element and attribute of a package, by the kind of its part and
/// its place in it (`xl/worksheets/sheet#.xml worksheet/cols/col@width`),
/// and how many there are.
pub type Facts = BTreeMap<String, usize>;

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// A part's name with its numbers left out: parts are numbered anew.
fn kind(part: &str) -> String {
    let mut out = String::new();
    for c in part.trim_start_matches('/').chars() {
        if !c.is_ascii_digit() {
            out.push(c);
        } else if !out.ends_with('#') {
            out.push('#');
        }
    }
    out
}

fn step(e: &BytesStart, attrs: &[(String, String)]) -> String {
    let name = local(e.name().as_ref()).to_owned();
    let uri = attrs.iter().find(|(k, _)| k == "uri");
    match uri {
        Some((_, uri)) if name == "ext" => format!("ext[{}]", uri.to_uppercase()),
        _ => name,
    }
}

/// What an attribute is set to when that is one of a few things: yes, no
/// or a word of the format's own, as `=1` or `=frozen`. Nothing for others,
/// numbers of things and names among them.
fn word(key: &str, value: &str) -> String {
    const OTHERS: [&str; 17] = [
        "count", "size", "idx", "i", "r", "s", "si", "cm", "vm", "v", "x", "min", "max", "data",
        "field", "name", "display",
    ];
    if key.ends_with("Id") || key.ends_with("ID") || OTHERS.contains(&key) {
        return String::new();
    }
    match value {
        "1" | "true" => "=1".to_owned(),
        "0" | "false" => "=0".to_owned(),
        v if v.starts_with(|c: char| c.is_ascii_lowercase())
            && v.chars().all(|c| c.is_ascii_alphabetic()) =>
        {
            format!("={v}")
        }
        _ => String::new(),
    }
}

/// The facts of one part.
fn part_facts(kind: &str, xml: &str, facts: &mut Facts) {
    let mut reader = Reader::from_str(xml);
    let mut path: Vec<String> = Vec::new();
    loop {
        let event = reader.read_event();
        let empty = matches!(event, Ok(Event::Empty(_)));
        match event {
            Ok(Event::Start(e) | Event::Empty(e)) => {
                let attrs: Vec<(String, String)> = e
                    .attributes()
                    .flatten()
                    .map(|a| {
                        let key = a.key.as_ref().to_owned();
                        let value = a.value.to_string();
                        (key, value)
                    })
                    .collect();
                path.push(step(&e, &attrs));
                let at = format!("{kind} {}", path.join("/"));
                for (key, value) in &attrs {
                    if !key.starts_with("xmlns") {
                        let key = local(key);
                        let fact = format!("{at}@{key}{}", word(key, value));
                        *facts.entry(fact).or_default() += 1;
                    }
                }
                *facts.entry(at).or_default() += 1;
                if empty {
                    path.pop();
                }
            }
            Ok(Event::End(_)) => {
                path.pop();
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

/// Everything the package in `bytes` holds; parts that are not XML count
/// as one fact each.
pub fn facts(bytes: &[u8]) -> Facts {
    let mut facts = Facts::new();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().into_owned();
        if name.ends_with('/') || name.ends_with(".rels") || name == "[Content_Types].xml" {
            continue;
        }
        let kind = kind(&name);
        *facts.entry(kind.clone()).or_default() += 1;
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if name.ends_with(".xml") || name.ends_with(".vml") {
            part_facts(&kind, &String::from_utf8_lossy(&content), &mut facts);
        }
    }
    facts
}
