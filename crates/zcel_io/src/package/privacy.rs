//! What a save must not leave behind: the names of people, in a workbook
//! that is to hold none (`filterPrivacy`, which Inspect Document's Remove
//! All sets), and the parts of things that are gone. Both are done to the
//! finished package, so that every way of saving goes through them.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use zcel_core::NO_ONE;
use zip::ZipArchive;

use super::{
    Child, Doc, Rels, Tag, Types, Zip, children, entry_names, inner_text, local, rels_part,
    split_element, text,
};

const PACKAGE_RELS: &str = "_rels/.rels";
/// The person Excel gives the comments of threads that are by no one.
pub(super) const NOBODY: &str = "{00000000-0000-0000-0000-000000000000}";

/// The part `xml` of the kind `content_type` says with no one named in
/// it, as Excel writes it: notes, scenarios and the refreshing of a
/// PivotTable are by "Author", the comments of threads by a person the
/// list, now empty, does not have. `None` for a part that names nobody.
pub(super) fn without_people(content_type: &str, xml: &str) -> Option<String> {
    let kind = content_type.strip_suffix("+xml")?;
    let is = |end: &str| kind.ends_with(end);
    let mut doc;
    if is(".comments") {
        doc = Doc::parse(xml)?;
        // Excel refuses a list that has a name twice, so all who are now
        // no one are the first of them.
        let mut kept = Vec::new();
        let mut places: HashMap<String, usize> = HashMap::new();
        let Some(list) = doc
            .children
            .iter_mut()
            .find(|c| local(&c.name) == "authors")
        else {
            return Some(doc.to_xml());
        };
        let tag = Tag::parse(&list.xml)?;
        for (i, author) in children(&list.xml).into_iter().enumerate() {
            let (author, inner) = split_element(&author.xml)?;
            // A thread's note is by the thread's id.
            let by = inner_text(&author.to_xml(inner));
            let by = if by.starts_with("tc=") { inner } else { NO_ONE };
            let author = author.to_xml(by);
            let place = kept.iter().position(|a| *a == author);
            places.insert(i.to_string(), place.unwrap_or(kept.len()));
            if place.is_none() {
                kept.push(author);
            }
        }
        list.xml = tag.to_xml(&kept.concat());
        each(&mut doc, "commentList", |comment, inner| {
            let place = places.get(&comment.get("authorId")?)?;
            comment.set("authorId", place.to_string());
            Some(comment.to_xml(inner))
        });
    } else if is(".threadedcomments") {
        doc = Doc::parse(xml)?;
        for comment in &mut doc.children {
            let Some((mut tag, inner)) = split_element(&comment.xml) else {
                continue;
            };
            tag.set("personId", NOBODY);
            let inner: String = children(&format!("<x>{inner}</x>"))
                .into_iter()
                .filter(|c| local(&c.name) != "mentions")
                .map(|c| c.xml)
                .collect();
            comment.xml = tag.to_xml(&inner);
        }
    } else if is(".person") {
        doc = Doc::parse(xml)?;
        doc.children.clear();
    } else if is(".pivotCacheDefinition") {
        doc = Doc::parse(xml)?;
        if !doc.root.has("refreshedBy") {
            return None;
        }
        doc.root.set("refreshedBy", NO_ONE);
    } else if is(".worksheet") {
        doc = Doc::parse(xml)?;
        each(&mut doc, "scenarios", |scenario, inner| {
            if scenario.has("user") {
                scenario.set("user", NO_ONE);
            }
            Some(scenario.to_xml(inner))
        });
    } else {
        return None;
    }
    Some(doc.to_xml())
}

/// Has each child of the elements of `doc` called `name` written again by
/// `write`, given its tag and what is in it.
fn each(doc: &mut Doc, name: &str, write: impl Fn(&mut Tag, &str) -> Option<String>) {
    for child in &mut doc.children {
        if local(&child.name) != name {
            continue;
        }
        let Some((tag, _)) = split_element(&child.xml) else {
            continue;
        };
        let inner: String = children(&child.xml)
            .into_iter()
            .map(|Child { xml, .. }| {
                split_element(&xml)
                    .and_then(|(mut tag, inner)| write(&mut tag, inner))
                    .unwrap_or(xml)
            })
            .collect();
        child.xml = tag.to_xml(&inner);
    }
}

/// The kinds of part [`without_people`] is for. Worksheets, which may be
/// large, only when they have scenarios.
pub(super) fn may_name_people(content_type: &str, scenarios: bool) -> bool {
    [
        ".comments+xml",
        ".threadedcomments+xml",
        ".person+xml",
        ".pivotCacheDefinition+xml",
    ]
    .iter()
    .any(|end| content_type.ends_with(end))
        || (scenarios && content_type.ends_with(".worksheet+xml"))
}

/// The parts that can be got to from the package's own relationships,
/// `read` giving the text of a relationships part.
fn reached(mut read: impl FnMut(&str) -> Option<String>) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut from = vec![String::new()];
    while let Some(part) = from.pop() {
        let rels = match part.as_str() {
            "" => PACKAGE_RELS.to_owned(),
            part => rels_part(part),
        };
        let Some(rels) = read(&rels).and_then(|xml| Rels::parse(&xml)) else {
            continue;
        };
        let dir = part.rsplit_once('/').map_or("", |(dir, _)| dir);
        for rel in rels.all().iter().filter(|r| r.target_mode_internal()) {
            let target = rel.part(dir);
            if found.insert(target.clone()) {
                from.push(target);
            }
        }
    }
    found
}

fn parts_reached(zip: &mut Zip<'_>) -> HashSet<String> {
    reached(|name| text(zip, name))
}

/// The parts of the package in `zip`, with the entries of `changed` as
/// they are there and those of `removed` gone, that nothing leads to any
/// more but something did in the file the workbook is `from`: what a
/// deleted sheet, picture or PivotTable had to itself. Excel leaves such
/// parts out; kept, they would hold what the user took out. A part the
/// file had already lost stays, as does all when `from` was none.
pub(super) fn left_behind(
    zip: &mut Zip<'_>,
    changed: &HashMap<&str, &[u8]>,
    removed: &HashSet<String>,
    from: Option<&[u8]>,
) -> Vec<String> {
    let Some(mut from) = from.and_then(|b| ZipArchive::new(Cursor::new(b)).ok()) else {
        return Vec::new();
    };
    let now = reached(|name| match changed.get(name) {
        Some(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        None if removed.contains(name) => None,
        None => text(zip, name),
    });
    let gone: HashSet<String> = parts_reached(&mut from).difference(&now).cloned().collect();
    let names = entry_names(zip).unwrap_or_default();
    names
        .into_iter()
        .filter(|name| gone.contains(name) || gone.iter().any(|part| rels_part(part) == *name))
        .filter(|name| !removed.contains(name))
        .collect()
}

/// Whether a package with these `types` still has comments in threads,
/// whose people its list of persons is for.
pub(super) fn has_threads(types: &Types, parts: impl Iterator<Item = String>) -> bool {
    let mut parts = parts;
    parts.any(|p| {
        types
            .type_of(&p)
            .is_some_and(|t| t.ends_with(".threadedcomments+xml"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_named() {
        let comments = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
        let out = without_people(
            comments,
            "<comments><authors><author>Ann</author><author>tc={1}</author></authors><commentList/></comments>",
        );
        assert_eq!(
            out.as_deref(),
            Some(
                "<comments><authors><author>Author</author><author>tc={1}</author></authors><commentList/></comments>"
            )
        );
        // Several people are the same no one, who is listed once.
        let out = without_people(
            comments,
            "<comments><authors><author>Author</author><author>tc={1}</author><author>Ann</author><author/></authors><commentList><comment ref=\"A1\" authorId=\"2\"><text/></comment><comment ref=\"A2\" authorId=\"1\"><text/></comment><comment ref=\"A3\" authorId=\"3\"><text/></comment></commentList></comments>",
        );
        assert_eq!(
            out.as_deref(),
            Some(
                "<comments><authors><author>Author</author><author>tc={1}</author></authors><commentList><comment ref=\"A1\" authorId=\"0\"><text/></comment><comment ref=\"A2\" authorId=\"1\"><text/></comment><comment ref=\"A3\" authorId=\"0\"><text/></comment></commentList></comments>"
            )
        );
        let threads = "application/vnd.ms-excel.threadedcomments+xml";
        let out = without_people(
            threads,
            "<ThreadedComments><threadedComment ref=\"A1\" personId=\"{9}\"><text>@Ann hi</text>\
             <mentions><mention mentionpersonId=\"{9}\"/></mentions></threadedComment></ThreadedComments>",
        );
        assert_eq!(
            out.unwrap(),
            format!(
                "<ThreadedComments><threadedComment ref=\"A1\" personId=\"{NOBODY}\"><text>@Ann hi</text></threadedComment></ThreadedComments>"
            )
        );
        let sheet = "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
        let out = without_people(
            sheet,
            "<worksheet><sheetData/><scenarios><scenario name=\"a\" user=\"Ann\"><inputCells r=\"A1\" val=\"5\"/></scenario></scenarios></worksheet>",
        );
        assert!(out.unwrap().contains("user=\"Author\"><inputCells"));
        assert_eq!(without_people("image/png", ""), None);
    }
}
