//! Pictures, charts and notes: where they stand on the sheet and the
//! parts that hold them.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::super::model::{DECLARATION, Font, MAIN, Rich, attr, range_text, text_value};
use super::super::source::Lost;
use super::shapes::Ids;
use super::{OFFICE, chart};
use crate::archive::Archive;

/// Something drawn on a sheet.
#[derive(Debug)]
pub(super) struct Frame {
    /// The cell it is in; without one it is placed on the sheet.
    pub cell: Option<(u32, u32)>,
    /// The left, top, width and height of its anchor, in inches from the
    /// corner of the cell.
    pub rect: [f64; 4],
    /// What is higher stands before what is lower.
    pub order: Option<u32>,
    /// It sizes with the cells it is over.
    pub end: Option<End>,
    pub prints: bool,
    pub content: Content,
}

/// Where the cells end that something sizes with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum End {
    /// In this row and column, so many inches from its left and top.
    Cell(u32, u32, [f64; 2]),
    /// Where its box ends, which is not the one the file says that of.
    Box,
}

#[derive(Debug)]
pub(super) enum Content {
    Chart {
        href: String,
        id: usize,
        /// Its `cNvPr`.
        about: String,
    },
    /// Its element, with a mark for each of the holes in it.
    Object(String, Vec<Hole>),
}

/// What is cut off a picture at the left, top, right and bottom, in inches
/// of its own size.
pub(super) type Crop = [f64; 4];

/// What an object's XML lacks until the whole file is read.
#[derive(Debug)]
pub(super) enum Hole {
    /// The number of an image goes between `before` and `after`.
    Image {
        /// Where it may be: the first that is there is it.
        hrefs: Vec<String>,
        before: String,
        after: String,
        crop: Option<Crop>,
        /// What stands here without an image; none for a picture, which is
        /// nothing without it. That one's id is `id`.
        instead: Option<&'static str>,
        id: usize,
    },
    /// What the end of a connector is joined to: a shape by its name in
    /// the file, and which of its points.
    Join {
        end: &'static str,
        shape: String,
        point: usize,
    },
}

impl Hole {
    /// Stands in the XML for each. No text there has it.
    pub(super) const MARK: char = '\u{1}';
}

/// What the parts of one sheet's drawing have in common.
struct Sheet<'a> {
    archive: &'a Archive,
    links: String,
    /// The number each image has among `links`.
    images: HashMap<String, usize>,
    link_count: usize,
    /// The joins of connectors, in the order of the marks left for them.
    joins: Vec<(&'static str, String, usize)>,
    /// The ids of what is not there after all.
    gone: HashSet<usize>,
}

impl Sheet<'_> {
    fn link(&mut self, relation: &str, target: &str) -> usize {
        self.link_count += 1;
        let id = self.link_count;
        let _ = write!(
            self.links,
            r#"<Relationship Id="rId{id}" Type="{OFFICE}{relation}" Target="{target}"/>"#
        );
        id
    }
}

/// A chart's part and its pictures: their ids and their names.
type Part = (String, Vec<(String, String)>);

/// The parts of all sheets' drawings.
#[derive(Default)]
pub(super) struct Drawings {
    /// Name, content type and what is in it.
    pub parts: Vec<(String, &'static str, String)>,
    pub files: Vec<(String, Vec<u8>)>,
    /// The kinds of pictures there are, by the ends of their names.
    pub kinds: HashSet<&'static str>,
    /// By where they are in the file, which may name one in many cases.
    images: HashMap<usize, Option<String>>,
    /// By their names among the media.
    sizes: HashMap<String, Option<(f64, f64)>>,
    /// Columns and rows gone over to find where shapes are.
    steps: usize,
    charts: HashMap<usize, Option<Part>>,
    /// Which program wrote the file, once that is known.
    by: Option<chart::By>,
    chart_count: usize,
    chart_bytes: usize,
    drawing_count: usize,
}

/// Charts written, all together: one can stand in a file once and be shown
/// any number of times.
const MAX_CHARTS: usize = 64 << 20;

/// The most columns and rows gone over to find the cells shapes are in.
const MAX_STEPS: usize = 4_000_000;

const PICTURES: [(&str, &str); 9] = [
    ("png", "image/png"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("emf", "image/x-emf"),
    ("wmf", "image/x-wmf"),
];

pub(super) fn picture_type(end: &str) -> &'static str {
    PICTURES
        .iter()
        .find(|(e, _)| *e == end)
        .map_or("", |(_, kind)| kind)
}

impl Drawings {
    /// The drawing part of a sheet, by its number; `None` without one.
    pub(super) fn sheet(
        &mut self,
        archive: &Archive,
        frames: &mut [Frame],
        ids: &Ids,
        sizes: (Size<'_>, Size<'_>),
        lost: &mut Lost,
    ) -> Option<usize> {
        let mut anchors = String::new();
        let mut sheet = Sheet {
            archive,
            links: String::new(),
            images: HashMap::new(),
            link_count: 0,
            joins: Vec::new(),
            gone: HashSet::new(),
        };
        frames.sort_by_key(|f| f.order.unwrap_or(u32::MAX));
        for frame in frames {
            let content = match &mut frame.content {
                Content::Chart { href, id, about } => {
                    let Some(n) = self.chart(archive, href, lost) else {
                        lost.add("some charts and embedded objects");
                        sheet.gone.insert(*id);
                        continue;
                    };
                    let link = sheet.link("chart", &format!("../charts/chart{n}.xml"));
                    format!(
                        r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr>{about}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId{link}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#
                    )
                }
                Content::Object(xml, holes) => {
                    self.filled(xml, std::mem::take(holes), &mut sheet, lost)
                }
            };
            if !content.is_empty() {
                self.settle(frame, sizes);
                anchors += &frame.anchor(&content, sizes);
            }
        }
        let links = sheet.links;
        // Every shape has its id now, those after its connector too.
        if !sheet.joins.is_empty() {
            let mut pieces = anchors.split(Hole::MARK);
            let mut out = String::with_capacity(anchors.len());
            out += pieces.next().unwrap_or_default();
            for (piece, (end, shape, point)) in pieces.zip(&sheet.joins) {
                let to = ids.known.get(shape);
                let to = to.filter(|(id, _)| !sheet.gone.contains(id));
                if let Some((id, site)) = to.and_then(|(id, n)| Some((id, site(*point, *n)?))) {
                    let _ = write!(out, r#"<a:{end} id="{id}" idx="{site}"/>"#);
                } else if to.is_some() {
                    lost.add("what some connectors are joined to");
                }
                out += piece;
            }
            anchors = out;
        }
        if anchors.is_empty() {
            return None;
        }
        self.drawing_count += 1;
        let n = self.drawing_count;
        self.parts.push((
            format!("xl/drawings/drawing{n}.xml"),
            "drawing",
            format!(
                r#"{DECLARATION}<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
            ),
        ));
        self.files.push((
            format!("xl/drawings/_rels/drawing{n}.xml.rels"),
            super::relationships(&links).into_bytes(),
        ));
        Some(n)
    }

    /// `xml` with what goes into its holes, but for the ends of
    /// connectors; empty where it is a picture whose image is not there.
    fn filled(
        &mut self,
        xml: &str,
        holes: Vec<Hole>,
        sheet: &mut Sheet<'_>,
        lost: &mut Lost,
    ) -> String {
        const END: &str = "</xdr:pic>";
        let mut pieces = xml.split(Hole::MARK);
        let mut out = pieces.next().unwrap_or_default().to_owned();
        // In a picture that is not there.
        let mut dropping = false;
        for (piece, hole) in pieces.zip(holes) {
            match hole {
                _ if dropping => {}
                Hole::Join { end, shape, point } => {
                    sheet.joins.push((end, shape, point));
                    out.push(Hole::MARK);
                }
                Hole::Image {
                    hrefs,
                    before,
                    after,
                    crop,
                    instead,
                    id,
                } => {
                    let found = hrefs
                        .iter()
                        .find_map(|href| self.image(sheet.archive, href));
                    let Some(name) = found else {
                        lost.add("some pictures");
                        out += instead.unwrap_or_default();
                        if instead.is_none() {
                            dropping = true;
                            sheet.gone.insert(id);
                        }
                        if !dropping {
                            out += piece;
                        } else if let Some((_, rest)) = piece.split_once(END) {
                            dropping = false;
                            out += rest;
                        }
                        continue;
                    };
                    let link = match sheet.images.get(&name) {
                        Some(link) => *link,
                        None => {
                            let link = sheet.link("image", &format!("../media/{name}"));
                            sheet.images.insert(name.clone(), link);
                            link
                        }
                    };
                    let _ = write!(out, "{before}rId{link}{after}");
                    if let Some(crop) = crop {
                        match self.size(&name) {
                            Some(size) => out += &source_rect(crop, size),
                            None => lost.add("how some pictures are cropped"),
                        }
                    }
                }
            }
            if !dropping {
                out += piece;
            } else if let Some((_, rest)) = piece.split_once(END) {
                dropping = false;
                out += rest;
            }
        }
        out
    }

    /// How large the picture `name` of the media is itself, in inches.
    fn size(&mut self, name: &str) -> Option<(f64, f64)> {
        if let Some(size) = self.sizes.get(name) {
            return *size;
        }
        let place = format!("xl/media/{name}");
        let size = self
            .files
            .iter()
            .find(|(n, _)| *n == place)
            .and_then(|(_, data)| {
                let end = name.rsplit_once('.').map(|(_, end)| end);
                zcel_core::Picture::from_bytes(data.clone(), end)
            })
            .filter(|p| p.pixel_size().is_some_and(|(w, h)| w > 0 && h > 0))
            .map(|p| super::write::natural_size(&p));
        self.sizes.insert(name.to_owned(), size);
        size
    }

    /// Puts what is off its cell into the one it is over: a shape that is
    /// turned has the box around it before it was, which can start left of
    /// its cell or above it.
    fn settle(&mut self, frame: &mut Frame, (column, row): (Size<'_>, Size<'_>)) {
        let Some((at_row, at_col)) = &mut frame.cell else {
            return;
        };
        let [x, y, ..] = &mut frame.rect;
        for (at, offset, size) in [(at_col, x, column), (at_row, y, row)] {
            while *offset < 0. && *at > 0 && self.steps < MAX_STEPS {
                self.steps += 1;
                *at -= 1;
                *offset += size(*at) / 96.;
            }
        }
    }

    /// The number of the chart part for the object at `href`.
    fn chart(&mut self, archive: &Archive, href: &str, lost: &mut Lost) -> Option<usize> {
        let folder = inside(href)?.trim_end_matches('/').to_owned();
        let name = format!("{folder}/content.xml");
        let entry = archive.index_of(&name)?;
        if !self.charts.contains_key(&entry) {
            let read = self.read_chart(archive, &folder, lost);
            self.charts.insert(entry, read);
        }
        let (xml, images) = self.charts.get(&entry)?.clone()?;
        self.chart_bytes += xml.len();
        if self.chart_bytes > MAX_CHARTS {
            lost.add("some charts");
            return None;
        }
        self.chart_count += 1;
        let n = self.chart_count;
        if !images.is_empty() {
            let relations = chart::relations(&images);
            self.files.push((
                format!("xl/charts/_rels/chart{n}.xml.rels"),
                relations.into_bytes(),
            ));
        }
        self.parts
            .push((format!("xl/charts/chart{n}.xml"), "drawingml.chart", xml));
        Some(n)
    }

    /// The part of the chart whose document is in `folder`.
    fn read_chart(&mut self, archive: &Archive, folder: &str, lost: &mut Lost) -> Option<Part> {
        let by = *self.by.get_or_insert_with(|| {
            let meta = super::pulled(archive, "meta.xml", |pull| pull.all());
            let name = meta
                .as_ref()
                .and_then(|m| m.child("office:document-meta"))
                .and_then(|m| m.child("office:meta"))
                .and_then(|m| m.child("meta:generator"))
                .map(|g| g.text());
            match name.as_deref().map(str::trim) {
                Some("zcel") => chart::By::Zcel,
                Some(name) if name.starts_with("MicrosoftOffice/") => chart::By::Excel,
                _ => chart::By::Other,
            }
        });
        let whole = super::pulled(archive, &format!("{folder}/content.xml"), |p| p.all())?;
        let named = super::pulled(archive, &format!("{folder}/styles.xml"), |p| p.all());
        let mut images: Vec<(String, String)> = Vec::new();
        let xml = chart::part(
            &whole,
            named.as_ref(),
            by,
            &mut |href| {
                let name = self.image(archive, &format!("{folder}/{href}"))?;
                let known = images.iter().find(|(_, n)| *n == name);
                if let Some((id, _)) = known {
                    return Some(id.clone());
                }
                let id = format!("rId{}", images.len() + 1);
                images.push((id.clone(), name));
                Some(id)
            },
            lost,
        )?;
        Some((xml, images))
    }

    /// The name among the media of the picture at `href`.
    pub(super) fn image(&mut self, archive: &Archive, href: &str) -> Option<String> {
        let place = inside(href)?;
        let entry = archive.index_of(&place)?;
        if let Some(known) = self.images.get(&entry) {
            return known.clone();
        }
        let data = archive
            .stream(&place, |r| {
                let mut data = Vec::new();
                r.read_to_end(&mut data).ok().map(|_| data)
            })
            .flatten()
            .filter(|d| !d.is_empty());
        let end = place
            .rsplit_once('.')
            .map(|(_, end)| end.to_ascii_lowercase())
            .and_then(|end| PICTURES.iter().find(|(e, _)| *e == end))
            .map(|(e, _)| *e)
            .or_else(|| data.as_deref().and_then(kind));
        let name = data.zip(end).map(|(data, end)| {
            let name = format!("image{}.{end}", self.images.len() + 1);
            self.kinds.insert(end);
            self.files.push((format!("xl/media/{name}"), data));
            name
        });
        self.images.insert(entry, name.clone());
        name
    }
}

/// What a picture `w` by `h` is cut to.
fn source_rect([l, t, r, b]: Crop, (w, h): (f64, f64)) -> String {
    let mut out = String::from("<a:srcRect");
    for (name, cut, all) in [("l", l, w), ("t", t, h), ("r", r, w), ("b", b, h)] {
        let share = (cut / all * 1e5).round().clamp(-1e8, 1e8) as i64;
        if share != 0 {
            out += &attr(name, share);
        }
    }
    out + "/>"
}

/// Which of the `count` points of a shape is what OpenDocument calls
/// `point`: the first four there are the middles of its sides, clockwise
/// from the top, and after them come the shape's own. Excel counts the
/// other way round.
fn site(point: usize, count: usize) -> Option<usize> {
    if point < 4 {
        return (count > 0).then(|| (4 - point) % 4 * count / 4);
    }
    (point - 4 < count).then_some(point - 4)
}

/// The end of the name a picture would have, by its first bytes.
fn kind(data: &[u8]) -> Option<&'static str> {
    [
        (&b"\x89PNG"[..], "png"),
        (b"\xFF\xD8", "jpeg"),
        (b"GIF8", "gif"),
        (b"BM", "bmp"),
    ]
    .iter()
    .find(|(start, _)| data.starts_with(start))
    .map(|(_, end)| *end)
}

/// The name of a part of the file; `None` for something outside it.
fn inside(href: &str) -> Option<String> {
    let name = href.strip_prefix("./").unwrap_or(href);
    let outside = name.is_empty() || name.starts_with(['/', '#', '.']) || name.contains(':');
    (!outside).then(|| name.to_owned())
}

/// Lengths in a drawing are in these.
fn emu(inches: f64) -> i64 {
    // The most a drawing may have is not much more than this.
    (inches * 914_400.).floor().clamp(0., 2e10) as i64
}

impl Frame {
    fn anchor(&self, content: &str, (column, row): (Size<'_>, Size<'_>)) -> String {
        let [x, y, w, h] = self.rect.map(emu);
        let size = format!(r#"<xdr:ext cx="{w}" cy="{h}"/>"#);
        let rules = if self.prints {
            "<xdr:clientData/>"
        } else {
            r#"<xdr:clientData fPrintsWithSheet="0"/>"#
        };
        let Some(from) = self.cell else {
            return format!(
                r#"<xdr:absoluteAnchor><xdr:pos x="{x}" y="{y}"/>{size}{content}{rules}</xdr:absoluteAnchor>"#
            );
        };
        let corner = |name: &str, (row, col): (u32, u32), (x, y): (i64, i64)| {
            format!(
                "<xdr:{name}><xdr:col>{col}</xdr:col><xdr:colOff>{x}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{y}</xdr:rowOff></xdr:{name}>"
            )
        };
        let to = self.end.map(|end| match end {
            End::Cell(row, col, [x, y]) => ((row, col), (emu(x), emu(y))),
            End::Box => {
                let [x, y, w, h] = self.rect.map(|v| v * 96.);
                let (last_col, right) = end_of(column, from.1, x, w, zcel_core::MAX_COLS - 1);
                let (last_row, bottom) = end_of(row, from.0, y, h, zcel_core::MAX_ROWS - 1);
                ((last_row, last_col), (emu(right / 96.), emu(bottom / 96.)))
            }
        });
        let start = corner("from", from, (x, y));
        // One that ends before it starts has no cells to size with.
        let ends = to.filter(|((r, c), (right, bottom))| {
            (*c, *right) >= (from.1, x) && (*r, *bottom) >= (from.0, y)
        });
        match ends {
            Some((cell, at)) => format!(
                "<xdr:twoCellAnchor>{start}{}{content}{rules}</xdr:twoCellAnchor>",
                corner("to", cell, at)
            ),
            None => format!("<xdr:oneCellAnchor>{start}{size}{content}{rules}</xdr:oneCellAnchor>"),
        }
    }
}

/// A note.
#[derive(Debug)]
pub(super) struct Note {
    pub row: u32,
    pub col: u32,
    pub author: String,
    pub text: Rich,
    pub shown: bool,
    pub width: f64,
    pub height: f64,
}

/// How wide a column or how high a row is, in pixels.
type Size<'a> = &'a dyn Fn(u32) -> f64;

/// Where something `length` pixels long ends that starts `offset` into the
/// column or row `at`.
fn end_of(size: Size<'_>, mut at: u32, offset: f64, length: f64, last: u32) -> (u32, f64) {
    let mut left = offset + length;
    // No box goes over more columns than this unless they are hidden.
    for _ in 0..2000 {
        let own = size(at);
        if left < own || at >= last {
            return (at, left.min(own).max(0.));
        }
        left -= own;
        at += 1;
    }
    (at, 0.)
}

/// The notes' part and the drawing of their boxes, as Excel's are.
pub(super) fn notes(
    notes: &mut [Note],
    fonts: &[Font],
    column: Size<'_>,
    row_size: Size<'_>,
) -> Option<(String, String)> {
    if notes.is_empty() {
        return None;
    }
    notes.sort_by_key(|n| (n.row, n.col));
    let mut authors: Vec<&str> = Vec::new();
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut list = String::new();
    let mut shapes = String::new();
    for (i, note) in notes.iter().enumerate() {
        let author = *places.entry(&note.author).or_insert_with(|| {
            authors.push(&note.author);
            authors.len() - 1
        });
        let (row, col) = (note.row, note.col);
        let _ = write!(
            list,
            r#"<comment ref="{}"{}><text>{}</text></comment>"#,
            range_text(row, row, col, col),
            attr("authorId", author),
            note.text.xml(fonts)
        );
        let top = row.saturating_sub(1);
        let (right, right_at) = end_of(
            column,
            (col + 1).min(zcel_core::MAX_COLS - 1),
            15.,
            note.width * 96.,
            zcel_core::MAX_COLS - 1,
        );
        let (bottom, bottom_at) = end_of(
            row_size,
            top,
            10.,
            note.height * 96.,
            zcel_core::MAX_ROWS - 1,
        );
        let _ = write!(
            shapes,
            r##"<v:shape id="_x0000_s{}" type="#_x0000_t202" style="position:absolute;visibility:{}" fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><v:shadow color="black" obscured="t"/><v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto"/><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {top}, 10, {right}, {}, {bottom}, {}</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{col}</x:Column>{}</x:ClientData></v:shape>"##,
            1025 + i,
            if note.shown { "visible" } else { "hidden" },
            col + 1,
            right_at.round(),
            bottom_at.round(),
            if note.shown { "<x:Visible/>" } else { "" },
        );
    }
    let authors: String = authors
        .iter()
        .map(|a| format!("<author>{}</author>", text_value(a)))
        .collect();
    Some((
        format!(
            "{DECLARATION}<comments {MAIN}><authors>{authors}</authors><commentList>{list}</commentList></comments>"
        ),
        format!(
            r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit"><o:idmap v:ext="edit" data="1"/></o:shapelayout><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/></v:shapetype>{shapes}</xml>"#
        ),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_in_the_file_is_read() {
        for (href, name) in [
            ("Pictures/a.png", Some("Pictures/a.png")),
            ("./Object 1", Some("Object 1")),
            ("Object 1/", Some("Object 1/")),
            ("../a.png", None),
            ("/etc/a.png", None),
            ("file:///c:/a.png", None),
            ("http://a.b/c.png", None),
            ("", None),
        ] {
            assert_eq!(inside(href).as_deref(), name, "{href}");
        }
    }

    #[test]
    fn points_to_join_at_are_counted_the_other_way() {
        let four: Vec<_> = (0..4).map(|p| site(p, 4)).collect();
        assert_eq!(four, [Some(0), Some(3), Some(2), Some(1)]);
        assert_eq!(
            (site(4, 8), site(11, 8), site(12, 8)),
            (Some(0), Some(7), None)
        );
        assert_eq!((site(0, 0), site(1, 8)), (None, Some(6)));
    }

    #[test]
    fn a_box_ends_so_many_pixels_on() {
        let size = |i: u32| if i == 2 { 0. } else { 64. };
        assert_eq!(end_of(&size, 1, 15., 100., 99), (3, 51.));
        assert_eq!(end_of(&size, 98, 0., 1000., 99), (99, 64.));
        assert_eq!(end_of(&|_| 0., 0, 0., 1000., 1 << 20), (2000, 0.));
    }
}
