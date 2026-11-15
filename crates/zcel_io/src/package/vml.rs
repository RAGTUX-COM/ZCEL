//! The VML drawing a sheet's notes are drawn in, which can also hold form
//! controls, buttons and other shapes zcel does not model. When a sheet's
//! notes are written afresh, the shapes that are not notes' are kept: put
//! into the drawing the writer made, with that drawing's note shapes
//! renumbered after them, so the ids the sheet's controls refer to still
//! hold.

use std::collections::{BTreeSet, HashMap};

use zcel_core::{CellRef, NoteBox};

use super::{Child, Doc, Tag, add_namespaces, children, inner_text, local, split_element};

/// What a sheet's original VML drawing holds besides notes.
pub(crate) enum Others {
    /// Only note shapes, nothing, or nothing that can be kept.
    None,
    /// Other shapes, which are kept; the drawing as parsed.
    Kept(Doc),
}

/// Whether a VML element is a note's shape.
fn is_note(xml: &str) -> bool {
    xml.contains(r#"ObjectType="Note""#)
}

/// Whether a VML element is a shape, not the layout or a shape type.
fn is_shape(child: &Child) -> bool {
    !matches!(local(&child.name), "shapelayout" | "shapetype")
}

/// What `vml` holds besides note shapes. A drawing that cannot be parsed
/// has nothing that can be kept: the notes are written afresh in a drawing
/// of their own, as they always were, and whatever else it held is lost
/// rather than the save failing.
pub(crate) fn others(vml: &str) -> Others {
    match Doc::parse(vml) {
        Some(doc) if doc.children.iter().any(|c| is_shape(c) && !is_note(&c.xml)) => {
            Others::Kept(doc)
        }
        _ => Others::None,
    }
}

/// The original drawing with its note shapes taken out.
pub(crate) fn without_notes(orig: &Doc) -> String {
    let body: String = orig
        .children
        .iter()
        .filter(|c| !(is_shape(c) && is_note(&c.xml)))
        .map(|c| c.xml.as_str())
        .collect();
    format!("{}{}", orig.prolog, orig.root.to_xml(&body))
}

/// The `x:ClientData` of a note's shape, and the cell it is on.
fn note_data(shape: &Child) -> Option<(CellRef, Vec<Child>)> {
    let data = children(&shape.xml)
        .into_iter()
        .find(|c| local(&c.name) == "ClientData" && is_note(&c.xml))?;
    let fields = children(&data.xml);
    let number = |name: &str| {
        fields
            .iter()
            .find(|f| local(&f.name) == name)
            .and_then(|f| inner_text(&f.xml).trim().parse::<u32>().ok())
    };
    let at = CellRef::new(number("Row")?, number("Column")?);
    Some((at, fields))
}

/// Where the note shapes of a drawing put their boxes, by the cell each
/// note is on: the anchor, and whether the note is shown all the time.
pub(crate) fn note_boxes(vml: &str) -> Vec<(CellRef, NoteBox)> {
    let Some(doc) = Doc::parse(vml) else {
        return Vec::new();
    };
    doc.children
        .iter()
        .filter(|c| is_shape(c))
        .filter_map(|shape| {
            let (at, fields) = note_data(shape)?;
            let visible = fields.iter().any(|f| local(&f.name) == "Visible");
            let anchor = fields.iter().find(|f| local(&f.name) == "Anchor")?;
            Some((at, NoteBox::from_anchor(&inner_text(&anchor.xml), visible)?))
        })
        .collect()
}

/// The drawing the writer made, with the note shapes on the cells of
/// `boxes` anchored where those say. `None` if it cannot be parsed.
pub(crate) fn place_notes(generated: &str, boxes: &HashMap<CellRef, NoteBox>) -> Option<String> {
    let doc = Doc::parse(generated)?;
    let mut body = String::new();
    for child in &doc.children {
        let placed = is_shape(child)
            .then(|| note_data(child))
            .flatten()
            .and_then(|(at, _)| boxes.get(&at));
        let Some(placed) = placed else {
            body.push_str(&child.xml);
            continue;
        };
        let (shape, _) = split_element(&child.xml)?;
        let mut parts = String::new();
        for part in children(&child.xml) {
            if local(&part.name) != "ClientData" {
                parts.push_str(&part.xml);
                continue;
            }
            let (data, _) = split_element(&part.xml)?;
            let mut fields = String::new();
            for field in children(&part.xml) {
                if local(&field.name) == "Anchor" {
                    let (tag, _) = split_element(&field.xml)?;
                    fields.push_str(&tag.to_xml(&placed.anchor()));
                } else {
                    fields.push_str(&field.xml);
                }
            }
            parts.push_str(&data.to_xml(&fields));
        }
        // The writer puts only elements in a shape, so they are all kept.
        body.push_str(&shape.to_xml(&parts));
    }
    Some(format!("{}{}", doc.prolog, doc.root.to_xml(&body)))
}

/// The number of a shape id, `_x0000_s1025` or `1025`.
fn shape_number(id: &str) -> Option<u32> {
    id.trim_start_matches("_x0000_s").parse().ok()
}

/// The drawing the writer made, `generated`, with the original's shapes
/// that are not notes' kept as they were, and their shape types. The
/// generated note shapes are numbered after the kept ones, and the id
/// blocks the layout claims cover them. `None` if `generated` cannot be
/// parsed.
pub(crate) fn merge(orig: &Doc, generated: &str) -> Option<String> {
    let generated = Doc::parse(generated)?;
    let kept: Vec<&Child> = orig
        .children
        .iter()
        .filter(|c| is_shape(c) && !is_note(&c.xml))
        .collect();
    let mut next = kept
        .iter()
        .filter_map(|c| Tag::parse(&c.xml))
        .flat_map(|t| [t.get("id"), t.get("o:spid")])
        .flatten()
        .filter_map(|id| shape_number(&id))
        .max()
        .unwrap_or(1024)
        .max(1024);
    let mut blocks: BTreeSet<u32> = BTreeSet::new();
    let mut notes = String::new();
    for child in generated.children.iter().filter(|c| is_shape(c)) {
        let (mut tag, inner) = split_element(&child.xml)?;
        next += 1;
        blocks.insert(next / 1024);
        if tag.get("id").is_some() {
            tag.set("id", format!("_x0000_s{next}"));
        }
        if tag.get("o:spid").is_some() {
            tag.set("o:spid", format!("_x0000_s{next}"));
        }
        notes.push_str(&tag.to_xml(inner));
    }
    let layout = orig
        .child("shapelayout")
        .or_else(|| generated.child("shapelayout"))
        .map(|l| with_blocks(&l.xml, &blocks))
        .unwrap_or_default();
    let type_id = |c: &Child| Tag::parse(&c.xml).and_then(|t| t.get("id"));
    let orig_types: Vec<&Child> = orig.children_named("shapetype").collect();
    let mut body = layout;
    for t in &orig_types {
        body.push_str(&t.xml);
    }
    for t in generated.children_named("shapetype") {
        if !orig_types.iter().any(|o| type_id(o) == type_id(t)) {
            body.push_str(&t.xml);
        }
    }
    for c in kept {
        body.push_str(&c.xml);
    }
    body.push_str(&notes);
    let mut root = orig.root.clone();
    add_namespaces(&mut root, &generated.root);
    Some(format!("{}{}", orig.prolog, root.to_xml(&body)))
}

/// A shape layout whose id map claims `blocks` too.
fn with_blocks(layout: &str, blocks: &BTreeSet<u32>) -> String {
    let Some((tag, _)) = split_element(layout) else {
        return layout.to_owned();
    };
    let mut inner = String::new();
    for child in children(layout) {
        match split_element(&child.xml) {
            Some((mut map, map_inner)) if local(&child.name) == "idmap" => {
                let mut claimed: BTreeSet<u32> = map
                    .get("data")
                    .unwrap_or_default()
                    .split(',')
                    .filter_map(|b| b.trim().parse().ok())
                    .collect();
                claimed.extend(blocks);
                let data: Vec<String> = claimed.iter().map(u32::to_string).collect();
                map.set("data", data.join(","));
                inner.push_str(&map.to_xml(map_inner));
            }
            _ => inner.push_str(&child.xml),
        }
    }
    tag.to_xml(&inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIG: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t201" coordsize="21600,21600" o:spt="201" path="m,l,21600r21600,l21600,xe"/><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"/><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>1</x:Row></x:ClientData></v:shape><v:shape id="_x0000_s1030" o:spid="_x0000_s1030" type="#_x0000_t201"><x:ClientData ObjectType="Button"><x:FmlaMacro>Go</x:FmlaMacro></x:ClientData></v:shape></xml>"##;
    const GENERATED: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"/><v:shape id="_x0000_s1025" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>4</x:Row></x:ClientData></v:shape></xml>"##;

    #[test]
    fn shapes_other_than_notes_are_kept_and_notes_numbered_after_them() {
        let Others::Kept(orig) = others(ORIG) else {
            panic!("a button");
        };
        let merged = merge(&orig, GENERATED).unwrap();
        assert!(merged.contains(r#"ObjectType="Button""#), "{merged}");
        assert!(merged.contains(r#"id="_x0000_s1030" o:spid="_x0000_s1030""#));
        assert!(merged.contains(r##"<v:shape id="_x0000_s1031" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>4</x:Row>"##), "{merged}");
        assert!(!merged.contains("<x:Row>1</x:Row>"), "the old note goes");
        assert_eq!(merged.matches("<v:shapetype ").count(), 2);
        assert!(merged.contains(r#"data="1""#));

        let stripped = without_notes(&orig);
        assert!(stripped.contains("Button") && !stripped.contains("ObjectType=\"Note\""));
    }

    #[test]
    fn a_drawing_of_notes_only_has_nothing_to_keep() {
        assert!(matches!(others(GENERATED), Others::None));
        assert!(matches!(
            others(r#"<xml><x:ClientData ObjectType="Checkbox"></xml>"#),
            Others::None
        ));
        assert!(matches!(
            others(r#"<xml><x:ClientData ObjectType="Note"></xml>"#),
            Others::None
        ));
    }

    #[test]
    fn many_notes_claim_another_block() {
        let blocks = BTreeSet::from([1, 2]);
        assert_eq!(
            with_blocks(
                r#"<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout>"#,
                &blocks
            ),
            r#"<o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1,2"/></o:shapelayout>"#
        );
    }
}
