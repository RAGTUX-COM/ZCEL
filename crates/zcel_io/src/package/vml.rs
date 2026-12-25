//! The VML drawing a sheet's notes are drawn in, which can also hold form
//! controls, buttons and other shapes zcel does not model. When a sheet's
//! notes are written afresh, the shapes that are not notes' are kept: put
//! into the drawing the writer made, with that drawing's note shapes
//! renumbered after them, so the ids the sheet's controls refer to still
//! hold.
//!
//! VML is read the way Excel reads it, as loosely as HTML: older Excel
//! writes a line break in a control's text as `<br>`, never closed, and
//! opens what it wrote. A drawing like that is not well-formed XML, but its
//! shapes are still found, and the ones kept are kept as written.

use std::collections::{BTreeSet, HashMap};

use quick_xml::Reader;
use quick_xml::events::Event;
use zcel_core::{CellRef, NoteBox};

use super::{Child, Doc, Tag, add_namespaces, inner_text, local, split_element};

/// What a sheet's original VML drawing holds besides notes.
pub(crate) enum Others {
    /// Only note shapes, or nothing.
    None,
    /// Other shapes, which are kept; the drawing as read.
    Kept(Doc),
    /// The drawing cannot be read even loosely, so what it holds is not
    /// known: writing the notes afresh could lose it.
    Unreadable,
}

/// Elements inside one another past this many are no drawing.
const MOST_OPEN: usize = 256;

/// `xml` split as [`Doc::parse`] splits a part, but read loosely: an end
/// tag closes the elements opened since the one it names, as
/// `</x:ClientData>` closes an unclosed `<br>` before it, and an end tag
/// that names no open element is passed over. Each child is the text the
/// drawing has for it, byte for byte. `None` if there is no root element,
/// or a child of it is never closed, so that where it ends is not known.
pub(crate) fn read(xml: &str) -> Option<Doc> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.check_end_names = false;
    config.allow_unmatched_ends = true;
    let mut open: Vec<String> = Vec::new();
    let mut prolog_end = 0;
    let mut root = None;
    let mut children = Vec::new();
    let mut child_start = 0;
    loop {
        let start = usize::try_from(reader.buffer_position()).ok()?;
        let event = reader.read_event().ok()?;
        let end = usize::try_from(reader.buffer_position()).ok()?;
        match event {
            Event::Eof => break,
            Event::Start(e) if open.is_empty() => {
                prolog_end = start;
                root = Some(Tag::from_start(&e)?);
                open.push(e.name().as_ref().to_owned());
            }
            Event::Empty(e) if open.is_empty() => {
                prolog_end = start;
                root = Some(Tag::from_start(&e)?);
                break;
            }
            Event::Start(e) => {
                if open.len() == 1 {
                    child_start = start;
                }
                // Each end tag is looked for among the open elements, so
                // a file may not have them without end.
                if open.len() >= MOST_OPEN {
                    return None;
                }
                open.push(e.name().as_ref().to_owned());
            }
            Event::Empty(e) if open.len() == 1 => children.push(Child {
                name: e.name().as_ref().to_owned(),
                xml: xml[start..end].to_owned(),
            }),
            Event::End(e) => {
                let name = e.name();
                let Some(at) = open.iter().rposition(|n| n == name.as_ref()) else {
                    continue;
                };
                // The root closing a child that was never closed: where the
                // child was meant to end is not known.
                if at == 0 && open.len() > 1 {
                    return None;
                }
                if at == 1 {
                    children.push(Child {
                        name: open[1].clone(),
                        xml: xml[child_start..end].to_owned(),
                    });
                }
                open.truncate(at);
                if open.is_empty() {
                    // Whatever follows the root is not the drawing's.
                    break;
                }
            }
            _ => {}
        }
    }
    // A drawing whose root is never closed still has its children; one
    // that ends inside a child has lost the end of it.
    if open.len() > 1 {
        return None;
    }
    Some(Doc {
        prolog: xml[..prolog_end].to_owned(),
        root: root?,
        children,
    })
}

/// The children of the element `xml` holds, read loosely as [`read`] does.
pub(super) fn children(xml: &str) -> Vec<Child> {
    read(xml).map(|d| d.children).unwrap_or_default()
}

/// Whether a VML element is a note's shape.
fn is_note(xml: &str) -> bool {
    xml.contains(r#"ObjectType="Note""#)
}

/// Whether a VML element is a shape, not the layout or a shape type.
fn is_shape(child: &Child) -> bool {
    !matches!(local(&child.name), "shapelayout" | "shapetype")
}

/// What `vml` holds besides note shapes, read loosely. An empty drawing
/// holds nothing.
pub(crate) fn others(vml: &str) -> Others {
    if vml.trim().is_empty() {
        return Others::None;
    }
    match read(vml) {
        Some(doc) if doc.children.iter().any(|c| is_shape(c) && !is_note(&c.xml)) => {
            Others::Kept(doc)
        }
        Some(_) => Others::None,
        None => Others::Unreadable,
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
    let Some(doc) = read(vml) else {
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
        // Past this there is no room for more.
        .filter(|n| *n < u32::MAX / 2)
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
pub(super) fn with_blocks(layout: &str, blocks: &BTreeSet<u32>) -> String {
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

    /// A million elements never closed and a million end tags that close
    /// none of them: not a million times a million comparisons.
    #[test]
    fn elements_open_without_end_are_no_drawing() {
        let started = std::time::Instant::now();
        let xml = format!(
            "<xml>{}{}",
            "<a>".repeat(1_000_000),
            "</z>".repeat(1_000_000)
        );
        assert!(read(&xml).is_none());
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
        let deep = format!("<xml>{}{}</xml>", "<a>".repeat(200), "</a>".repeat(200));
        assert_eq!(read(&deep).unwrap().children.len(), 1);
    }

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
            others(r#"<xml><x:ClientData ObjectType="Note"/></xml>"#),
            Others::None
        ));
    }

    #[test]
    fn a_drawing_whose_shapes_cannot_be_told_apart_is_unreadable() {
        for vml in [
            r#"<xml><x:ClientData ObjectType="Checkbox"></xml>"#,
            r#"<xml><v:shape><x:ClientData ObjectType="Checkbox">"#,
            "not a drawing",
        ] {
            assert!(matches!(others(vml), Others::Unreadable), "{vml}");
        }
    }

    /// Excel 2007 and 2010 write a line break in a control's text as an
    /// unclosed `<br>`; Excel 365 writes `<br />`, but opens either.
    const LOOSE: &str = r##"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel">
 <o:shapelayout v:ext="edit">
  <o:idmap v:ext="edit" data="1"/>
 </o:shapelayout><v:shape id="_x0000_s1025" type="#_x0000_t202"><v:textbox><div style='text-align:left'></div></v:textbox><x:ClientData ObjectType="Note"><x:Anchor>
    2, 10, 0, 12, 4, 20, 4, 17</x:Anchor><x:Row>1</x:Row><x:Column>1</x:Column></x:ClientData>
 </v:shape><v:shape id="_x0000_s1027" type="#_x0000_t201"><v:textbox style='mso-direction-alt:auto' o:singleclick="f">
   <div style='text-align:center'><font face="Calibri" size="220" color="#000000">Line one<br>
      Line two</font></div>
  </v:textbox>
  <x:ClientData ObjectType="Button"><x:FmlaMacro>[0]!Run</x:FmlaMacro></x:ClientData>
 </v:shape></xml>"##;

    #[test]
    fn a_drawing_excel_writes_loosely_keeps_its_shapes_as_written() {
        assert!(Doc::parse(LOOSE).is_none(), "not well-formed");
        let Others::Kept(orig) = others(LOOSE) else {
            panic!("a button");
        };
        let button = &orig.children[2];
        assert!(LOOSE.contains(&button.xml), "byte for byte");
        assert!(button.xml.starts_with(r#"<v:shape id="_x0000_s1027""#));
        assert!(button.xml.ends_with("</v:shape>"));
        let merged = merge(&orig, GENERATED).unwrap();
        assert!(merged.contains(&button.xml), "{merged}");
        assert!(merged.contains(r##"<v:shape id="_x0000_s1028" type="#_x0000_t202"><x:ClientData ObjectType="Note"><x:Row>4</x:Row>"##), "{merged}");
        assert!(!merged.contains("<x:Row>1</x:Row>"), "{merged}");
        assert!(without_notes(&orig).contains(&button.xml));
        // The notes' boxes are read from it too.
        assert_eq!(note_boxes(LOOSE).len(), 1);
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
