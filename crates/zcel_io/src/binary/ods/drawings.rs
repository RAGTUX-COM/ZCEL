//! Pictures, charts and notes: where they stand on the sheet and the
//! parts that hold them.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::super::model::{DECLARATION, Font, MAIN, Rich, attr, range_text, text_value};
use super::super::source::Lost;
use super::super::xml::{Node, Pull};
use super::looks::inches;
use super::{OFFICE, chart};
use crate::archive::Archive;

/// A picture or chart, as the sheet has it.
#[derive(Debug)]
pub(super) struct Frame {
    /// The cell it is in; without one it is placed on the sheet.
    cell: Option<(u32, u32)>,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    name: String,
    description: String,
    chart: Option<String>,
    images: Vec<String>,
}

impl Frame {
    /// What `node`, a drawing, shows; `None` for one that zcel has no
    /// form for, which goes to `lost`.
    pub(super) fn read(node: &Node, cell: Option<(u32, u32)>, lost: &mut Lost) -> Option<Self> {
        if node.is("draw:control") {
            lost.add("form controls");
            return None;
        }
        if !node.is("draw:frame") || node.child("draw:text-box").is_some() {
            lost.add("shapes and text boxes");
            return None;
        }
        let href = |n: &Node| n.get("xlink:href").map(str::to_owned);
        let length = |name: &str| node.get(name).and_then(inches).unwrap_or(0.);
        let text = |name: &str| node.child(name).map(Node::text).unwrap_or_default();
        Some(Self {
            cell,
            x: length("svg:x").max(0.),
            y: length("svg:y").max(0.),
            width: length("svg:width").max(0.),
            height: length("svg:height").max(0.),
            name: node.get("draw:name").unwrap_or_default().to_owned(),
            description: [text("svg:title"), text("svg:desc")]
                .into_iter()
                .find(|t| !t.is_empty())
                .unwrap_or_default(),
            chart: node.child("draw:object").and_then(href),
            images: node.all("draw:image").filter_map(href).collect(),
        })
    }
}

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
    charts: HashMap<usize, Option<String>>,
    chart_count: usize,
    chart_bytes: usize,
    drawing_count: usize,
}

/// Charts written, all together: one can stand in a file once and be shown
/// any number of times.
const MAX_CHARTS: usize = 64 << 20;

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
        frames: &[Frame],
        lost: &mut Lost,
    ) -> Option<usize> {
        let mut anchors = String::new();
        let mut links = String::new();
        for (i, frame) in frames.iter().enumerate() {
            let id = i + 2;
            let what = match &frame.chart {
                Some(href) => self.chart(archive, href, lost),
                None => None,
            };
            let (content, target, relation) = if let Some(n) = what {
                (
                    format!(
                        r#"<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr>{}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId{id}"/></a:graphicData></a:graphic></xdr:graphicFrame>"#,
                        frame.properties(id)
                    ),
                    format!("../charts/chart{n}.xml"),
                    "chart",
                )
            } else if let Some(name) = frame
                .images
                .iter()
                // A picture of the object, which nothing here can draw.
                .filter(|_| frame.chart.is_none())
                .find_map(|href| self.image(archive, href))
            {
                (
                    format!(
                        r#"<xdr:pic><xdr:nvPicPr>{}<xdr:cNvPicPr><a:picLocks noChangeAspect="1"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed="rId{id}"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>"#,
                        frame.properties(id)
                    ),
                    format!("../media/{name}"),
                    "image",
                )
            } else {
                lost.add(match frame.chart {
                    Some(_) => "some charts and embedded objects",
                    None => "some pictures",
                });
                continue;
            };
            let _ = write!(
                links,
                r#"<Relationship Id="rId{id}" Type="{OFFICE}{relation}" Target="{target}"/>"#
            );
            anchors += &frame.anchor(&content);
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

    /// The number of the chart part for the object at `href`.
    fn chart(&mut self, archive: &Archive, href: &str, lost: &mut Lost) -> Option<usize> {
        let name = format!("{}/content.xml", inside(href)?.trim_end_matches('/'));
        let xml = self
            .charts
            .entry(archive.index_of(&name)?)
            .or_insert_with(|| {
                let whole = archive.stream(&name, |r| Pull::new(r).all())?;
                chart::part(&whole)
            })
            .clone()?;
        self.chart_bytes += xml.len();
        if self.chart_bytes > MAX_CHARTS {
            lost.add("some charts");
            return None;
        }
        self.chart_count += 1;
        let n = self.chart_count;
        self.parts
            .push((format!("xl/charts/chart{n}.xml"), "drawingml.chart", xml));
        Some(n)
    }

    /// The name among the media of the picture at `href`.
    fn image(&mut self, archive: &Archive, href: &str) -> Option<String> {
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
    fn properties(&self, id: usize) -> String {
        let name = if self.name.is_empty() {
            format!("Object {id}")
        } else {
            self.name.clone()
        };
        let mut out = format!(r#"<xdr:cNvPr id="{id}" name="{}""#, text_value(&name));
        if !self.description.is_empty() {
            let _ = write!(out, r#" descr="{}""#, text_value(&self.description));
        }
        out + "/>"
    }

    fn anchor(&self, content: &str) -> String {
        let (x, y) = (emu(self.x), emu(self.y));
        let size = format!(
            r#"<xdr:ext cx="{}" cy="{}"/>"#,
            emu(self.width),
            emu(self.height)
        );
        match self.cell {
            Some((row, col)) => format!(
                "<xdr:oneCellAnchor><xdr:from><xdr:col>{col}</xdr:col><xdr:colOff>{x}</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>{y}</xdr:rowOff></xdr:from>{size}{content}<xdr:clientData/></xdr:oneCellAnchor>"
            ),
            None => format!(
                r#"<xdr:absoluteAnchor><xdr:pos x="{x}" y="{y}"/>{size}{content}<xdr:clientData/></xdr:absoluteAnchor>"#
            ),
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
fn end(size: Size<'_>, mut at: u32, offset: f64, length: f64, last: u32) -> (u32, f64) {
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
        let (right, right_at) = end(
            column,
            (col + 1).min(zcel_core::MAX_COLS - 1),
            15.,
            note.width * 96.,
            zcel_core::MAX_COLS - 1,
        );
        let (bottom, bottom_at) = end(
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
    fn a_box_ends_so_many_pixels_on() {
        let size = |i: u32| if i == 2 { 0. } else { 64. };
        assert_eq!(end(&size, 1, 15., 100., 99), (3, 51.));
        assert_eq!(end(&size, 98, 0., 1000., 99), (99, 64.));
        assert_eq!(end(&|_| 0., 0, 0., 1000., 1 << 20), (2000, 0.));
    }
}
