//! A sheet's `<scenarios>`: named sets of values for some of its cells.

use std::collections::HashMap;

use zcel_core::{CellRange, Scenario, Scenarios};

use crate::cells::unescape_excel;
use crate::package::{Tag, escape};
use crate::rich::escape_excel;

fn read(attrs: &HashMap<String, String>, key: &str) -> String {
    attrs
        .get(key)
        .map_or_else(String::new, |v| unescape_excel(v).into_owned())
}

fn on(attrs: &HashMap<String, String>, key: &str) -> bool {
    matches!(attrs.get(key).map(String::as_str), Some("1" | "true"))
}

/// What `<scenarios>` says of the list as a whole.
pub(crate) fn list(attrs: &HashMap<String, String>) -> Scenarios {
    let place = |key: &str| attrs.get(key)?.parse().ok();
    Scenarios {
        list: Vec::new(),
        current: place("current"),
        shown: place("show"),
        results: attrs
            .get("sqref")
            .into_iter()
            .flat_map(|s| s.split_whitespace())
            .filter_map(crate::layout::parse_range)
            .collect(),
    }
}

/// A `<scenario>`, without its cells.
pub(crate) fn scenario(attrs: &HashMap<String, String>) -> Scenario {
    Scenario {
        name: read(attrs, "name"),
        cells: Vec::new(),
        comment: read(attrs, "comment"),
        user: read(attrs, "user"),
        locked: on(attrs, "locked"),
        hidden: on(attrs, "hidden"),
    }
}

/// An `<inputCells>`, unless its cell was deleted.
pub(crate) fn cell(attrs: &HashMap<String, String>) -> Option<(zcel_core::CellRef, String)> {
    if on(attrs, "deleted") {
        return None;
    }
    let at = attrs.get("r")?.parse().ok()?;
    Some((at, read(attrs, "val")))
}

/// `<scenarios>` for a sheet, `None` when it has none. Those all of whose
/// cells were deleted are left out, as Excel leaves them.
pub(crate) fn element(scenarios: &Scenarios) -> Option<String> {
    let kept = |s: &&Scenario| !s.cells.is_empty();
    let list: String = scenarios.list.iter().filter(kept).map(one).collect();
    if list.is_empty() {
        return None;
    }
    let mut tag = Tag {
        name: "scenarios".to_owned(),
        attrs: Vec::new(),
    };
    for (key, place) in [("current", scenarios.current), ("show", scenarios.shown)] {
        let named = place.and_then(|p| scenarios.list.get(p)).filter(kept);
        if let (Some(place), Some(_)) = (place, named) {
            let before = scenarios.list[..place].iter().filter(kept).count();
            tag.set(key, before.to_string());
        }
    }
    if !scenarios.results.is_empty() {
        let ranges: Vec<String> = scenarios.results.iter().map(CellRange::to_string).collect();
        tag.set("sqref", ranges.join(" "));
    }
    Some(tag.to_xml(&list))
}

/// `s` as an attribute's value, its new lines as Excel writes them.
fn text(s: &str) -> String {
    escape(&escape_excel(s, &[]))
}

fn one(scenario: &Scenario) -> String {
    let mut tag = Tag {
        name: "scenario".to_owned(),
        attrs: Vec::new(),
    };
    tag.set("name", text(&scenario.name));
    for (key, on) in [("locked", scenario.locked), ("hidden", scenario.hidden)] {
        if on {
            tag.set(key, "1");
        }
    }
    tag.set("count", scenario.cells.len().to_string());
    for (key, said) in [("user", &scenario.user), ("comment", &scenario.comment)] {
        if !said.is_empty() {
            tag.set(key, text(said));
        }
    }
    let cells: String = scenario
        .cells
        .iter()
        .map(|(at, value)| format!(r#"<inputCells r="{at}" val="{}"/>"#, text(value)))
        .collect();
    tag.to_xml(&cells)
}
