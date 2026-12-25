//! What the writers read the .xlsx package with that they make another
//! file of.

use std::collections::HashMap;
use std::str::FromStr;

use zcel_core::{CellRef, MAX_COLS, MAX_ROWS};

use super::xml::{Child, Node, Pull};
use crate::Error;
use crate::archive::Archive;

/// A workbook as a file of another format.
pub(crate) struct Written {
    pub bytes: Vec<u8>,
    /// What of the workbook the file does not hold.
    pub lost: Vec<&'static str>,
}

/// What could not be read or is not written, each thing once.
#[derive(Debug, Default)]
pub(super) struct Lost(pub Vec<&'static str>);

impl Lost {
    pub(super) fn add(&mut self, what: &'static str) {
        if !self.0.contains(&what) {
            self.0.push(what);
        }
    }
}

/// What of the values in cells that are more than a number or text is
/// lost: a cell has one for a picture or a data type, and for each error
/// newer than the format.
pub(super) fn rich_values(archive: &Archive, lost: &mut Lost) {
    let names = archive.names();
    if !names.iter().any(|n| n.starts_with("xl/richData/")) {
        return;
    }
    // The kinds are all declared, whether or not a value is of one.
    let read = |name: &str| {
        let name = names.iter().find(|n| n.eq_ignore_ascii_case(name))?;
        part(archive, name)
    };
    let declared = read("xl/richData/rdrichvaluestructure.xml").unwrap_or_default();
    let declared: Vec<_> = declared
        .all("s")
        .map(|kind| kind.get("t") == Some("_error"))
        .collect();
    let values = read("xl/richData/rdrichvalue.xml").unwrap_or_default();
    let kinds: Vec<_> = values
        .all("rv")
        .map(|value| {
            let kind = value.get("s").and_then(|s| s.parse::<usize>().ok());
            kind.and_then(|kind| declared.get(kind)) == Some(&true)
        })
        .collect();
    if kinds.contains(&true) {
        lost.add("errors such as #SPILL! and #CALC!, which become #VALUE!");
    }
    if kinds.is_empty() || kinds.contains(&false) {
        lost.add("pictures and data types in cells, which become errors");
    }
}

pub(super) fn failed(e: zip::result::ZipError) -> Error {
    Error::from(std::io::Error::other(e))
}

/// A part's relationship: what kind it is and where it leads.
pub(super) struct Link {
    /// The last word of its type.
    pub kind: String,
    /// Its type, whole.
    pub whole: String,
    pub target: String,
    pub external: bool,
}

/// The relationships of the part `name`, by their ids; of the package for
/// no name.
pub(super) fn links(archive: &Archive, name: &str) -> HashMap<String, Link> {
    let (folder, file) = name.rsplit_once('/').unwrap_or(("", name));
    let list = format!("{folder}/_rels/{file}.rels");
    let whole = part(archive, list.trim_start_matches('/')).unwrap_or_default();
    let mut out = HashMap::new();
    for node in whole.all("Relationship") {
        let (Some(id), Some(target)) = (node.get("Id"), node.get("Target")) else {
            continue;
        };
        let external = node.get("TargetMode") == Some("External");
        let target = if external {
            target.to_owned()
        } else if let Some(whole) = target.strip_prefix('/') {
            whole.to_owned()
        } else {
            let mut path: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
            for step in target.split('/') {
                match step {
                    ".." => drop(path.pop()),
                    "." => {}
                    step => path.push(step),
                }
            }
            path.join("/")
        };
        let kind = node.get("Type").unwrap_or_default();
        out.insert(
            id.to_owned(),
            Link {
                kind: kind.rsplit('/').next().unwrap_or_default().to_owned(),
                whole: kind.to_owned(),
                target,
                external,
            },
        );
    }
    out
}

pub(super) fn root(whole: Node) -> Option<Node> {
    whole.children.into_iter().find_map(|c| match c {
        Child::Node(node) => Some(node),
        Child::Text(_) => None,
    })
}

/// A part that is read whole: its root element.
pub(super) fn part(archive: &Archive, name: &str) -> Option<Node> {
    root(archive.stream(name, |r| Pull::new(r).all())?)
}

/// Whether an attribute that is `usual` when it is not there is set.
pub(super) fn is_set(node: &Node, name: &str, usual: bool) -> bool {
    match node.get(name) {
        Some(value) => !matches!(value, "0" | "false" | "off"),
        None => usual,
    }
}

pub(super) fn number(node: &Node, name: &str) -> Option<f64> {
    node.get(name)?.parse().ok().filter(|n: &f64| n.is_finite())
}

/// The ranges of an `sqref`: first and last row, first and last column.
pub(super) fn rects(sqref: &str) -> Vec<[u32; 4]> {
    sqref.split_ascii_whitespace().filter_map(rect).collect()
}

/// The cells `A1:B2`, `A:B` or `1:2` names.
pub(super) fn rect(text: &str) -> Option<[u32; 4]> {
    let text = text.replace('$', "");
    if let Ok(cell) = text.parse::<CellRef>() {
        return Some([cell.row, cell.row, cell.col, cell.col]);
    }
    let (from, to) = text.split_once(':')?;
    if let (Ok(from), Ok(to)) = (from.parse::<CellRef>(), to.parse::<CellRef>()) {
        return Some([from.row, to.row, from.col, to.col]);
    }
    if let (Ok(from), Ok(to)) = (from.parse::<u32>(), to.parse::<u32>()) {
        return Some([from.checked_sub(1)?, to.checked_sub(1)?, 0, MAX_COLS - 1]);
    }
    let column = |name: &str| format!("{name}1").parse::<CellRef>().ok().map(|c| c.col);
    Some([0, MAX_ROWS - 1, column(from)?, column(to)?])
}

/// A whole number that fits its place.
pub(super) fn whole<T: FromStr>(node: &Node, name: &str) -> Option<T> {
    node.get(name)?.trim().parse().ok()
}
