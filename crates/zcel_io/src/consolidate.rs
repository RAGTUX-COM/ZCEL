//! What a sheet remembers of Consolidate: `<dataConsolidate>`, its
//! function and labels, and the ranges as `<dataRef>`s.

use std::collections::HashMap;

use zcel_core::{Consolidation, SubtotalFunction, formula};

use crate::package::{self, Tag, escape};

const FUNCTIONS: [(&str, SubtotalFunction); 11] = [
    ("sum", SubtotalFunction::Sum),
    ("count", SubtotalFunction::Count),
    ("average", SubtotalFunction::Average),
    ("max", SubtotalFunction::Max),
    ("min", SubtotalFunction::Min),
    ("product", SubtotalFunction::Product),
    ("countNums", SubtotalFunction::CountNumbers),
    ("stdDev", SubtotalFunction::StdDev),
    ("stdDevp", SubtotalFunction::StdDevP),
    ("var", SubtotalFunction::Var),
    ("varp", SubtotalFunction::VarP),
];

/// The settings on `<dataConsolidate>`, without its sources.
pub(crate) fn settings(attrs: &HashMap<String, String>) -> Consolidation {
    let on = |key: &str| matches!(attrs.get(key).map(String::as_str), Some("1" | "true"));
    let function = attrs.get("function").and_then(|name| {
        let known = FUNCTIONS.iter().find(|(n, _)| n == name)?;
        Some(known.1)
    });
    Consolidation {
        function: function.unwrap_or(SubtotalFunction::Sum),
        top: on("topLabels"),
        left: on("leftLabels"),
        links: on("link"),
        sources: Vec::new(),
    }
}

/// A `<dataRef>` as the dialog lists it, unless it is in another file.
pub(crate) fn source(attrs: &HashMap<String, String>) -> Option<String> {
    if attrs.keys().any(|key| key.ends_with(":id")) {
        return None;
    }
    if let Some(name) = attrs.get("name") {
        return Some(name.clone());
    }
    let cells: Vec<String> = attrs
        .get("ref")?
        .split(':')
        .map(|cell| {
            let at: zcel_core::CellRef = cell.parse().ok()?;
            Some(format!(
                "${}${}",
                zcel_core::column_name(at.col),
                at.row + 1
            ))
        })
        .collect::<Option<_>>()?;
    let sheet = formula::quote_sheet_name(attrs.get("sheet")?);
    Some(format!("{sheet}!{}", cells.join(":")))
}

/// `<dataConsolidate>` for a sheet.
pub(crate) fn element(c: &Consolidation) -> String {
    let mut tag = Tag {
        name: "dataConsolidate".to_owned(),
        attrs: Vec::new(),
    };
    if c.function != SubtotalFunction::Sum
        && let Some((name, _)) = FUNCTIONS.iter().find(|(_, f)| *f == c.function)
    {
        tag.set("function", *name);
    }
    for (key, on) in [
        ("leftLabels", c.left),
        ("topLabels", c.top),
        ("link", c.links),
    ] {
        if on {
            tag.set(key, "1");
        }
    }
    if c.sources.is_empty() {
        return tag.to_xml("");
    }
    let refs: String = c
        .sources
        .iter()
        .map(|source| {
            let cells = source
                .rsplit_once('!')
                .and_then(|(sheet, _)| Some((sheet, package::name_range(source)?)));
            match cells {
                Some((sheet, range)) => {
                    let sheet = match sheet.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
                        Some(quoted) => quoted.replace("''", "'"),
                        None => sheet.to_owned(),
                    };
                    format!(r#"<dataRef ref="{range}" sheet="{}"/>"#, escape(&sheet))
                }
                None => format!(r#"<dataRef name="{}"/>"#, escape(source)),
            }
        })
        .collect();
    let count = c.sources.len();
    tag.to_xml(&format!(r#"<dataRefs count="{count}">{refs}</dataRefs>"#))
}
