//! Copied drawings. A copy lands on another sheet, or in another book,
//! whose drawing part has none of what the drawing's element names, so it
//! takes that along: [`carry`] reads it from the file when the drawing is
//! copied, and [`Carrier::bind`] writes it when the book is saved.

use std::sync::Arc;

use super::*;

/// The copy of `drawing`, on `sheet` of `book`, that can be pasted
/// anywhere. `package` is the file the book was read from: without it, or
/// when it no longer has what the drawing names, a picture or a chart is
/// written from what the book holds of it, and there is no copy of
/// anything else.
pub(crate) fn copied(
    book: &Book,
    sheet: zcel_core::SheetId,
    drawing: &Drawing,
    package: Option<&[u8]>,
) -> Option<Drawing> {
    let mut copy = drawing.clone();
    let Some((xml, _)) = &drawing.source else {
        return is_whole(drawing).then_some(copy);
    };
    if copy.carried.is_some() {
        return Some(copy);
    }
    if let (DrawingKind::Diagram(diagram), Some(parts)) = (&drawing.kind, diagrams::parts(drawing))
    {
        copy.source = Some((
            diagrams::declared(xml, &diagram.names).into(),
            drawing.source.as_ref()?.1,
        ));
        copy.carried = Some(Arc::clone(parts));
        return Some(copy);
    }
    let carried = book
        .drawings_file_sheet(sheet)
        .and_then(|id| carry(package?, id, drawing))
        // One that names nothing needs no file.
        .or_else(|| {
            let root = Doc::empty_drawing().root;
            let alone = relationship_ids(xml).is_empty() && xml.starts_with("<xdr:");
            alone.then(|| (with_namespaces(xml, &root).into(), Carried::default()))
        });
    match carried {
        Some((xml, carried)) => {
            copy.source = Some((xml, drawing.source.as_ref().map_or(drawing.anchor, |s| s.1)));
            copy.carried = Some(Arc::new(carried));
        }
        None if is_whole(drawing) => copy.source = None,
        None => return None,
    }
    Some(copy)
}

/// The element of `drawing` as it can stand in any drawing part, and what
/// it names, from the part of the sheet the file gave `sheet_id`.
fn carry(package: &[u8], sheet_id: u32, drawing: &Drawing) -> Option<(Arc<str>, Carried)> {
    let (xml, _) = drawing.source.as_ref()?;
    let mut sources = Sources::open(package).ok()?;
    let from = sources.drawing_part(sheet_id)?;
    let mut carried = Carried::default();
    let mut done = HashMap::new();
    let mut ids = relationship_ids(xml);
    // The element of a diagram does not name its drawing: its data does.
    let drawing_of = diagram_data(xml).and_then(|id| {
        let data = from.rels.by_id(&id).filter(|r| !r.external)?;
        diagram_drawing(&text(&mut sources.zip, &data.part(dir_of(&from.part)))?)
    });
    ids.extend(drawing_of.filter(|id| from.rels.by_id(id).is_some()));
    for id in ids {
        if id.is_empty() || carried.rels.iter().any(|r| r.id == id) {
            continue;
        }
        let rel = from.rels.by_id(&id)?;
        let rel = carry_rel(
            &mut sources,
            &rel,
            &from.part,
            &mut carried.parts,
            &mut done,
            super::MOST_LINKS,
        )?;
        carried.rels.push(rel);
    }
    Some((Arc::from(with_namespaces(xml, &from.doc.root)), carried))
}

/// A relationship of `owner` with the part it names, and what that names
/// in turn, added to `parts`. `done` has the parts added, by name; a chain
/// of more than `links` of them is not carried.
pub(super) fn carry_rel(
    sources: &mut Sources<'_>,
    rel: &super::super::Rel,
    owner: &str,
    parts: &mut Vec<CarriedPart>,
    done: &mut HashMap<String, usize>,
    links: usize,
) -> Option<CarriedRel> {
    let links = links.checked_sub(1)?;
    // A place in the workbook is no part either.
    let target = if rel.external || rel.target.starts_with('#') {
        CarriedTarget::External(rel.target.clone())
    } else {
        let name = rel.part(dir_of(owner));
        CarriedTarget::Part(match done.get(&name) {
            Some(at) => *at,
            None => {
                let bytes = bytes_of(&mut sources.zip, &name).ok()?;
                let at = parts.len();
                done.insert(name.clone(), at);
                parts.push(CarriedPart {
                    content_type: sources.types.type_of(&name),
                    bytes: bytes.into(),
                    rels: Vec::new(),
                    name: name.clone(),
                });
                let rels = text(&mut sources.zip, &rels_part(&name))
                    .as_deref()
                    .and_then(Rels::parse)
                    .map_or_else(Vec::new, |r| r.all());
                for rel in rels {
                    let rel = carry_rel(sources, &rel, &name, parts, done, links)?;
                    parts[at].rels.push(rel);
                }
                at
            }
        })
    };
    Some(CarriedRel {
        id: rel.id.clone(),
        kind: rel.kind.clone(),
        target,
    })
}

/// How large a part is; 0 for one that is not there.
fn size_of(zip: &mut Zip<'_>, name: &str) -> usize {
    zip.by_name(name).map_or(0, |entry| entry.size() as usize)
}

/// Whether the part `rel` names can be carried; for the tests.
#[cfg(test)]
pub(super) fn carried(
    sources: &mut Sources<'_>,
    rel: &super::super::Rel,
    owner: &str,
    parts: &mut Vec<CarriedPart>,
) -> bool {
    let mut done = HashMap::new();
    carry_rel(sources, rel, owner, parts, &mut done, super::MOST_LINKS).is_some()
}

/// `xml` declaring the namespaces that `root`, which it was in, declares.
pub(super) fn with_namespaces(xml: &str, root: &Tag) -> String {
    let Some((mut tag, inner)) = split_element(xml) else {
        return xml.to_owned();
    };
    for (key, value) in &root.attrs {
        if (key == "xmlns" || key.starts_with("xmlns:")) && !tag.has(key) {
            tag.attrs.push((key.clone(), value.clone()));
        }
    }
    tag.to_xml(inner)
}

/// Whether a copy's element shows a chart of the sort `drawing` has now,
/// if it is a chart: one made a chart of the other sort needs an element of
/// another kind.
pub(super) fn of_its_sort(drawing: &Drawing, carried: &Carried) -> bool {
    let DrawingKind::Chart(chart) = &drawing.kind else {
        return true;
    };
    let mut charts = carried.rels.iter().filter(|r| is_chart(&r.kind));
    charts.all(|r| is_chart_ex(&r.kind) == is_extended(chart))
}

/// `xml` with its shapes linked to no cells.
pub(super) fn without_links(xml: &str) -> String {
    let unlinked = |mut tag: Tag| {
        if tag.has("textlink") {
            tag.set("textlink", "");
        }
        Some(tag)
    };
    each_tag(xml, "sp", unlinked)
}

/// `xml` with its objects numbered from `next` on. A connector stays
/// joined to the objects in `xml`, and to no other.
pub(super) fn renumbered(xml: &str, next: &mut u32) -> String {
    let mut numbers: HashMap<String, u32> = HashMap::new();
    // Zero is the number of the box that stands for a chart in readers
    // that do not know it.
    let xml = each_tag(xml, "cNvPr", |mut tag| {
        if let Some(id) = tag.get("id").filter(|id| id != "0") {
            let number = *numbers.entry(id).or_insert_with(|| {
                *next += 1;
                *next - 1
            });
            tag.set("id", number.to_string());
        }
        Some(tag)
    });
    let join = |mut tag: Tag| {
        let number = tag.get("id").and_then(|id| numbers.get(&id).copied())?;
        tag.set("id", number.to_string());
        Some(tag)
    };
    each_tag(&each_tag(&xml, "stCxn", join), "endCxn", join)
}

/// `xml` with the start tag of every element called `name`, whatever its
/// prefix, as `change` has it. An empty element it gives nothing for is
/// left out.
pub(in crate::package) fn each_tag(
    xml: &str,
    name: &str,
    mut change: impl FnMut(Tag) -> Option<Tag>,
) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find('<') {
        let Some(end) = tag_end(&rest[start..]).map(|e| start + e) else {
            break;
        };
        let source = &rest[start..end];
        let called = source[1..]
            .split([' ', '/', '>', '\t', '\r', '\n'])
            .next()
            .unwrap_or_default();
        out.push_str(&rest[..start]);
        match (local(called) == name)
            .then(|| Tag::parse(source))
            .flatten()
        {
            Some(tag) => {
                let empty = source.ends_with("/>");
                if let Some(tag) = change(tag) {
                    let whole = tag.to_xml("");
                    out.push_str(whole.trim_end_matches("/>"));
                    out.push_str(if empty { "/>" } else { ">" });
                } else if !empty {
                    out.push_str(source);
                }
            }
            None => out.push_str(source),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Where the tag `xml` starts with ends: past its `>`, one in an attribute
/// not counting.
pub(in crate::package) fn tag_end(xml: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in xml.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(at + 1),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
    }
    None
}

/// Where the parts copies carry are written.
pub(in crate::package) struct Carrier<'a, 'z, 'b> {
    pub zip: &'z mut Zip<'b>,
    pub out: Out<'a>,
    /// Image parts written in this save.
    pub media: &'a mut Vec<(Arc<Picture>, String)>,
    /// The drawing part the copies go in.
    pub part: &'a str,
    pub rels: &'a mut Rels,
    /// Relationships of the part that are some drawing's already.
    pub claimed: &'a mut HashSet<String>,
}

impl Carrier<'_, '_, '_> {
    /// `xml`, the element of `drawing`, naming what it carries by the ids
    /// that has in the drawing part, where it is written unless an earlier
    /// save did.
    pub fn bind(
        &mut self,
        xml: &str,
        drawing: &Drawing,
        carried: &Carried,
        (book, sheet): (&Book, zcel_core::SheetId),
        names: &crate::chart_ex::Names,
    ) -> String {
        let mut ids: HashMap<&str, String> = HashMap::new();
        // The data of a diagram names its drawing, whose id comes first.
        let data = diagram_data(xml);
        let (last, first): (Vec<_>, Vec<_>) = carried
            .rels
            .iter()
            .partition(|r| Some(&r.id) == data.as_ref());
        for rel in first.into_iter().chain(last) {
            let id = match &rel.target {
                CarriedTarget::External(target) => {
                    let is_place = target.starts_with('#');
                    let held = self.rels.all().into_iter().find(|r| {
                        r.external != is_place && r.kind == rel.kind && r.target == *target
                    });
                    held.map_or_else(
                        || {
                            let id = self.rels.fresh_id();
                            match is_place {
                                true => self.rels.add(&id, &rel.kind, target),
                                false => self.rels.add_external(&id, &rel.kind, target),
                            }
                            id
                        },
                        |r| r.id,
                    )
                }
                CarriedTarget::Part(at) => {
                    let mut parts = carried.parts.clone();
                    if Some(&rel.id) == data.as_ref() {
                        let xml = String::from_utf8_lossy(&parts[*at].bytes).into_owned();
                        let named = diagram_drawing(&xml);
                        let now = named.as_deref().and_then(|old| ids.get(old));
                        if let Some(now) = now {
                            let renamed = each_tag(&xml, "dataModelExt", |mut tag| {
                                tag.set("relId", now.clone());
                                Some(tag)
                            });
                            parts[*at].bytes = renamed.into_bytes().into();
                        }
                    }
                    let chart = match &drawing.kind {
                        DrawingKind::Chart(chart) if is_chart(&rel.kind) => Some(&**chart),
                        _ => None,
                    };
                    if let Some(chart) = chart {
                        restyle(&mut parts, *at, chart, book, sheet, names);
                    }
                    self.part_id(rel, &parts, *at, chart)
                }
            };
            ids.insert(&rel.id, id);
        }
        with_ids(xml, &ids)
    }

    /// The id the drawing part has for part `at` of `parts`.
    fn part_id(
        &mut self,
        rel: &CarriedRel,
        parts: &[CarriedPart],
        at: usize,
        chart: Option<&Chart>,
    ) -> String {
        let part = &parts[at];
        let image = matches!(&*rel.kind, IMAGE_REL | HD_PHOTO_REL);
        let held = self.rels.all().into_iter().find(|r| {
            r.kind == rel.kind
                && !r.external
                && (image || !self.claimed.contains(&r.id))
                // An image of another size is another, without unpacking it.
                && (!image || size_of(self.zip, &r.part(dir_of(self.part))) == part.bytes.len())
                && bytes_of(self.zip, &r.part(dir_of(self.part))).is_ok_and(|bytes| {
                    bytes[..] == part.bytes[..]
                        || chart.is_some() && {
                            let old = String::from_utf8_lossy(&bytes);
                            let new = String::from_utf8_lossy(&part.bytes);
                            without_caches(&old) == without_caches(&new)
                        }
                })
        });
        let id = match held {
            Some(held) => {
                let name = held.part(dir_of(self.part));
                if let Some(chart) = chart {
                    let was = text(self.zip, &name);
                    self.out.replaced.insert(name.clone(), part.bytes.to_vec());
                    write_styles(self.zip, &name, chart, was.as_deref(), &mut self.out);
                }
                held.id
            }
            None => {
                let name = self.write(parts, at, &mut HashMap::new());
                let target = relative(dir_of(self.part), &name);
                // An image another copy brought is named once.
                let named = self
                    .rels
                    .all()
                    .into_iter()
                    .find(|r| image && !r.external && r.kind == rel.kind && r.target == target);
                named.map_or_else(
                    || {
                        let id = self.rels.fresh_id();
                        self.rels.add(&id, &rel.kind, &target);
                        id
                    },
                    |r| r.id,
                )
            }
        };
        self.claimed.insert(id.clone());
        id
    }

    /// Writes part `at` of `parts` with what it names, and gives the name
    /// it got. An image the package has already is not written again.
    fn write(
        &mut self,
        parts: &[CarriedPart],
        at: usize,
        done: &mut HashMap<usize, String>,
    ) -> String {
        if let Some(name) = done.get(&at) {
            return name.clone();
        }
        let part = &parts[at];
        let is_image = part.name.starts_with("xl/media/");
        if is_image {
            if let Some((_, name)) = self.media.iter().find(|(p, _)| p.bytes == part.bytes) {
                return name.clone();
            }
            if bytes_of(self.zip, &part.name).is_ok_and(|b| b[..] == part.bytes[..]) {
                return part.name.clone();
            }
        }
        let name = fresh_part(&part.name, self.out.taken);
        self.out.taken.insert(name.clone());
        done.insert(at, name.clone());
        if let Some(content_type) = &part.content_type
            && self.out.types.type_of(&name).as_ref() != Some(content_type)
        {
            match name.rsplit_once('.') {
                Some((_, extension)) if is_image && self.out.types.type_of(&name).is_none() => {
                    self.out.types.add_default(extension, content_type);
                }
                _ => self.out.types.add_override(&name, content_type),
            }
        }
        if !part.rels.is_empty() {
            let mut rels = Rels::empty();
            for rel in &part.rels {
                match &rel.target {
                    CarriedTarget::External(target) if target.starts_with('#') => {
                        rels.add(&rel.id, &rel.kind, target);
                    }
                    CarriedTarget::External(target) => {
                        rels.add_external(&rel.id, &rel.kind, target);
                    }
                    CarriedTarget::Part(to) => {
                        let to = self.write(parts, *to, done);
                        rels.add(&rel.id, &rel.kind, &relative(dir_of(&name), &to));
                    }
                }
            }
            let rels_name = rels_part(&name);
            self.out.taken.insert(rels_name.clone());
            self.out.added.push((rels_name, rels.to_xml().into_bytes()));
        }
        if is_image
            && let Some(picture) = Picture::from_bytes(part.bytes.to_vec(), name.rsplit('.').next())
        {
            self.media.push((Arc::new(picture), name.clone()));
        }
        self.out.added.push((name.clone(), part.bytes.to_vec()));
        name
    }
}

/// Makes a carried chart's part, and the colours and style beside it, say
/// what `chart` is now.
fn restyle(
    parts: &mut [CarriedPart],
    at: usize,
    chart: &Chart,
    book: &Book,
    sheet: zcel_core::SheetId,
    names: &crate::chart_ex::Names,
) {
    use zcel_core::chart::palette as p;
    let beside = |kind: &str| {
        parts[at].rels.iter().find_map(|r| match r.target {
            CarriedTarget::Part(to) if r.kind == kind => Some(to),
            _ => None,
        })
    };
    let (colors, style) = (beside(COLORS_REL), beside(STYLE_REL));
    let read = |at: usize| String::from_utf8_lossy(&parts[at].bytes).into_owned();
    let palette = colors
        .and_then(|c| p::read_colors_part(&read(c)))
        .unwrap_or(p::DEFAULT_PALETTE);
    let styled = style.and_then(|s| styles::style_id(&read(s)));
    let xml = read(at);
    let new = if is_extended(chart) {
        crate::chart_ex::patched(&xml, chart, book, sheet, names)
    } else {
        super::super::chart_parts::saved(&xml, chart, book, sheet, (palette, styled))
    };
    if let Some(new) = new {
        parts[at].bytes = new.into_bytes().into();
    }
    if let Some(colors) = colors.filter(|_| palette != chart.palette) {
        parts[colors].bytes = p::colors_part(chart.palette).into_bytes().into();
    }
    if let Some((style, id)) = style.zip(chart.style.filter(|id| Some(*id) != styled))
        && styles::has_style(chart, id)
        && let Some(part) = styles::style_part(id)
    {
        parts[style].bytes = part.as_bytes().to_vec().into();
    }
}

/// `xml` with the relationship ids it names changed as `ids` says.
pub(super) fn with_ids(xml: &str, ids: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(at) = rest.find("=\"") {
        let value = &rest[at + 2..];
        let Some(end) = value.find('"') else {
            break;
        };
        let key = super::key_before(rest, at);
        out.push_str(&rest[..at + 2]);
        match ids.get(&value[..end]).filter(|_| names_relationship(key)) {
            Some(id) => out.push_str(id),
            None => out.push_str(&value[..end]),
        }
        rest = &value[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_is_numbered_afresh_with_its_connectors() {
        let xml = r#"<g><xdr:cNvPr id="4" name="a>b"/><xdr:cNvPr id="0" name=""/><xdr:cNvPr id="9" name="c"><x/></xdr:cNvPr><a:stCxn id="4" idx="1"/><a:endCxn id="7" idx="2"/></g>"#;
        let mut next = 20;
        assert_eq!(
            renumbered(xml, &mut next),
            r#"<g><xdr:cNvPr id="20" name="a>b"/><xdr:cNvPr id="0" name=""/><xdr:cNvPr id="21" name="c"><x/></xdr:cNvPr><a:stCxn id="20" idx="1"/></g>"#
        );
        assert_eq!(next, 22);
    }

    #[test]
    fn ids_are_changed_only_where_they_are_named() {
        let ids = HashMap::from([("rId1", "rId7".to_owned())]);
        assert_eq!(
            with_ids(r#"<b r:embed="rId1" n="rId1"/><c r:id="rId2"/>"#, &ids),
            r#"<b r:embed="rId7" n="rId1"/><c r:id="rId2"/>"#
        );
    }
}
