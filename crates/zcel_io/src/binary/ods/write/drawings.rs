//! The drawings of a sheet, each in the cell its corner is in: the other
//! way round from `ods/drawings.rs`.

use std::collections::{BTreeMap, HashMap};

use zcel_core::shape::color::Rgba;

use super::super::super::model::attr;
use super::super::super::source::{is_set, links, part};
use super::super::super::xml::{Item, Node, Pull};
use super::super::drawings::picture_type;
use super::rules::{local, part as child};
use super::shapes::{self, Around};
use super::{Sheet, Writer, chart, inches, xml_text};

/// What goes into the file beside the sheets.
#[derive(Default)]
pub(super) struct Objects {
    /// The `content.xml` of each chart.
    pub charts: Vec<String>,
    /// Pictures: the part they are and the name they get.
    pub pictures: Vec<(String, String)>,
    /// Pictures that are no part, as patterns become: the name and what is
    /// in it.
    pub made: Vec<(String, Vec<u8>)>,
    /// How large pictures are of themselves, by their parts.
    pub sizes: HashMap<String, Option<(f64, f64)>>,
    known: HashMap<String, usize>,
    patterns: HashMap<(String, u32, u32), String>,
    /// How many sheets had drawings.
    count: usize,
}

impl Objects {
    /// Names and kinds of all of it, for the list of what is in the file.
    pub(super) fn listed(&self) -> Vec<(String, &'static str)> {
        let mut out = Vec::new();
        for i in 1..=self.charts.len() {
            out.push((
                format!("Object {i}/"),
                "application/vnd.oasis.opendocument.chart",
            ));
            out.push((format!("Object {i}/content.xml"), "text/xml"));
            out.push((format!("Object {i}/styles.xml"), "text/xml"));
        }
        let made = self.made.iter().map(|(name, _)| name);
        for name in self.pictures.iter().map(|(_, name)| name).chain(made) {
            let end = name.rsplit_once('.').map_or("", |(_, end)| end);
            out.push((name.clone(), picture_type(end)));
        }
        out
    }

    /// The tile of the pattern `name`, in its two colours.
    pub(super) fn pattern(&mut self, name: &str, ink: Rgba, ground: Rgba) -> Option<String> {
        let key = (name.to_owned(), bits(ink), bits(ground));
        if let Some(file) = self.patterns.get(&key) {
            return Some(file.clone());
        }
        let rows = zcel_core::shape::pattern::tile(name);
        let dots = (0..64).map(|i| rows[i / 8] & (0x80 >> (i % 8)) != 0);
        let raster = crate::raster::Raster {
            width: 8,
            height: 8,
            rect: [0., 0., 8., 8.],
            rgba: dots
                .flat_map(|set| bits(if set { ink } else { ground }).to_be_bytes())
                .collect(),
        };
        let file = format!("media/pattern{}.png", self.made.len() + 1);
        self.made.push((file.clone(), raster.png()?));
        self.patterns.insert(key, file.clone());
        Some(file)
    }

    pub(super) fn picture(&mut self, source: &str) -> Option<String> {
        let place = match self.known.get(source) {
            Some(place) => *place,
            None => {
                let end = source.rsplit_once('.')?.1.to_ascii_lowercase();
                if picture_type(&end).is_empty() {
                    return None;
                }
                let name = format!("media/image{}.{end}", self.pictures.len() + 1);
                self.pictures.push((source.to_owned(), name));
                self.known
                    .insert(source.to_owned(), self.pictures.len() - 1);
                self.pictures.len() - 1
            }
        };
        Some(self.pictures[place].1.clone())
    }
}

/// Red, green, blue and opacity in one number.
fn bits(color: Rgba) -> u32 {
    color.rgb << 8 | (color.alpha * 255.).round() as u32
}

/// How wide columns and how high rows are, in inches.
struct Sizes {
    columns: BTreeMap<u32, (u32, f64)>,
    rows: HashMap<u32, f64>,
    width: f64,
    height: f64,
}

impl Sizes {
    fn read(writer: &Writer<'_>, sheet: &Sheet) -> Self {
        let format = sheet
            .root
            .child("sheetFormatPr")
            .cloned()
            .unwrap_or_default();
        let number = |node: &Node, name: &str| node.get(name)?.parse::<f64>().ok();
        // Seven pixels for a digit.
        let wide = |chars: f64| (chars * 7.).round() / 96.;
        let mut columns = BTreeMap::new();
        for node in sheet
            .root
            .child("cols")
            .into_iter()
            .flat_map(|c| c.all("col"))
        {
            let end = |name| number(node, name).map(|n| (n as u32).saturating_sub(1));
            let (Some(first), Some(last)) = (end("min"), end("max")) else {
                continue;
            };
            let width = if is_set(node, "hidden", false) {
                Some(0.)
            } else {
                number(node, "width").map(wide)
            };
            if let Some(width) = width {
                columns.insert(first, (last, width));
            }
        }
        let mut rows = HashMap::new();
        writer.archive.stream(&sheet.part, |r| {
            let mut pull = Pull::new(r);
            loop {
                pull.refill();
                match pull.next() {
                    Item::Open(tag) if tag.name == "worksheet" || tag.name == "sheetData" => {}
                    Item::Open(tag) if tag.name == "row" => {
                        let at = tag.get("r").and_then(|r| r.parse::<u32>().ok());
                        let hidden = matches!(tag.get("hidden"), Some("1" | "true"));
                        let height = tag.get("ht").and_then(|h| h.parse::<f64>().ok());
                        let height = if hidden { Some(0.) } else { height };
                        if let (Some(at), Some(height)) = (at, height) {
                            rows.insert(at.saturating_sub(1), height / 72.);
                        }
                        pull.skip();
                    }
                    Item::Open(_) => pull.skip(),
                    Item::Close | Item::Over => return,
                    Item::Text(_) => {}
                }
            }
        });
        Self {
            columns,
            rows,
            width: number(&format, "defaultColWidth").map_or(64. / 96., wide),
            height: number(&format, "defaultRowHeight").unwrap_or(15.) / 72.,
        }
    }

    fn column(&self, at: u32) -> f64 {
        self.columns
            .range(..=at)
            .next_back()
            .filter(|(_, (last, _))| *last >= at)
            .map_or(self.width, |(_, (_, width))| *width)
    }

    fn row(&self, at: u32) -> f64 {
        self.rows.get(&at).copied().unwrap_or(self.height)
    }
}

/// A corner: the row and column it is in and how far into them.
fn corner(node: &Node) -> Option<(u32, u32, f64, f64)> {
    let number = |name: &str| child(node, name)?.text().trim().parse::<f64>().ok();
    Some((
        number("row")? as u32,
        number("col")? as u32,
        number("colOff").unwrap_or(0.) / 914_400.,
        number("rowOff").unwrap_or(0.) / 914_400.,
    ))
}

impl Writer<'_> {
    /// The drawings of a sheet, by their cells.
    pub(super) fn drawings(&mut self, sheet: &Sheet) -> Vec<((u32, u32), String)> {
        let mut out = Vec::new();
        let Some(link) = sheet
            .root
            .child("drawing")
            .and_then(|d| sheet.links.get(d.get("r:id")?))
        else {
            return out;
        };
        let Some(drawing) = part(self.archive, &link.target) else {
            return out;
        };
        let targets = links(self.archive, &link.target);
        let sizes = Sizes::read(self, sheet);
        self.objects.count += 1;
        let around = Around::new(&drawing, &targets, self.objects.count);
        for anchor in drawing.nodes() {
            let Some(object) = anchor.nodes().find(|n| {
                !matches!(
                    local(n),
                    "from" | "to" | "pos" | "ext" | "clientData" | "extLst"
                )
            }) else {
                continue;
            };
            let length = |node: Option<&Node>, name: &str| {
                let text = node.and_then(|n| n.get(name));
                text.and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.) / 914_400.
            };
            let from = match child(anchor, "from").and_then(corner) {
                Some(from) => from,
                None => {
                    // Placed on the sheet: the cell that place is in.
                    let place = child(anchor, "pos");
                    let (mut x, mut y) = (length(place, "x"), length(place, "y"));
                    let (mut row, mut col) = (0, 0);
                    while col < 16_383 && x >= sizes.column(col) {
                        x -= sizes.column(col);
                        col += 1;
                    }
                    while row < 1_048_575 && y >= sizes.row(row) {
                        y -= sizes.row(row);
                        row += 1;
                    }
                    (row, col, x, y)
                }
            };
            let (row, col, x, y) = from;
            if row >= 1_048_576 || col >= 16_384 {
                continue;
            }
            let (width, height) = match child(anchor, "to").and_then(corner) {
                Some((last_row, last_col, right, bottom)) => {
                    let across: f64 = (col..last_col.min(16_384)).map(|c| sizes.column(c)).sum();
                    let down: f64 = (row..last_row.min(1_048_576)).map(|r| sizes.row(r)).sum();
                    ((across + right - x).max(0.), (down + bottom - y).max(0.))
                }
                None => {
                    let ext = child(anchor, "ext");
                    (length(ext, "cx"), length(ext, "cy"))
                }
            };
            let object = shapes::chosen(object).unwrap_or(object);
            if matches!(local(object), "sp" | "cxnSp" | "pic" | "grpSp") {
                let shape = self.shape(object, [x, y, width, height], &around);
                out.extend(shape.map(|shape| ((row, col), shape)));
                continue;
            }
            let Some(inside) = self.object(object, &targets, (width, height)) else {
                continue;
            };
            let about = shapes::about(object);
            let about = |name: &str| about.and_then(|a| a.get(name)).unwrap_or_default();
            let style = self.styles.other(
                "gr",
                "graphic",
                "",
                r#"<style:graphic-properties draw:stroke="none" draw:fill="none"/>"#,
            );
            self.shown += 1;
            let frame = format!(
                "<draw:frame{}{}{}{}{}{}{}{}>{inside}<svg:title>{}</svg:title><svg:desc>{}</svg:desc></draw:frame>",
                attr("draw:z-index", self.shown),
                attr("draw:id", around.id(about("id"))),
                attr("draw:style-name", style),
                attr("draw:name", about("name")),
                attr("svg:x", inches(x)),
                attr("svg:y", inches(y)),
                attr("svg:width", inches(width)),
                attr("svg:height", inches(height)),
                xml_text(about("title")),
                xml_text(about("descr")),
            );
            out.push(((row, col), frame));
        }
        out
    }

    /// The chart in a frame; `None` for what has no form here, which is
    /// noted.
    fn object(
        &mut self,
        object: &Node,
        targets: &HashMap<String, super::Link>,
        size: (f64, f64),
    ) -> Option<String> {
        const SHOWN: &str = r#" xlink:type="simple" xlink:show="embed" xlink:actuate="onLoad"/>"#;
        match local(object) {
            "graphicFrame" => {
                let target = child(object, "graphic")
                    .and_then(|g| child(g, "graphicData"))
                    .and_then(|d| child(d, "chart"))
                    .and_then(|c| targets.get(c.get("r:id")?))
                    .filter(|l| l.kind == "chart");
                let chart = target
                    .and_then(|l| part(self.archive, &l.target))
                    .and_then(|c| {
                        chart::document(&c, &self.styles.theme(), size, &|f| self.named(f))
                    });
                let Some((xml, less)) = chart else {
                    self.lost.add("some charts and diagrams");
                    return None;
                };
                if less {
                    self.lost.add("some of what charts show");
                }
                self.objects.charts.push(xml);
                Some(format!(
                    "<draw:object{}{SHOWN}",
                    attr(
                        "xlink:href",
                        format!("Object {}/", self.objects.charts.len())
                    )
                ))
            }
            // The newest charts and slicers, the last said by their parts.
            _ => {
                self.lost.add("some charts, shapes and slicers");
                None
            }
        }
    }
}
