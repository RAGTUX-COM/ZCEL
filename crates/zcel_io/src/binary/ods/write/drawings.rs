//! The drawings of a sheet, each in the cell its corner is in: the other
//! way round from `ods/drawings.rs`.

use std::collections::{BTreeMap, HashMap};

use zcel_core::shape::color::Rgba;

use super::super::super::model::attr;
use super::super::super::source::{is_set, links, part};
use super::super::super::xml::{Item, Node, Pull};
use super::super::drawings::picture_type;
use super::rules::{address, local, part as child};
use super::shapes::{self, Around};
use super::{Sheet, Writer, inches, xml_text};

/// What goes into the file beside the sheets.
#[derive(Default)]
pub(super) struct Objects {
    /// The `content.xml` and the `styles.xml` of each chart.
    pub charts: Vec<(String, String)>,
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

    /// Adds a chart with the pictures it has in its own folder, and says
    /// its number.
    pub(super) fn add_chart(&mut self, content: String, styles: String, own: Self) -> usize {
        self.charts.push((content, styles));
        let number = self.charts.len();
        let inside = |name: String| format!("Object {number}/{name}");
        let pictures = own.pictures.into_iter();
        self.pictures
            .extend(pictures.map(|(source, name)| (source, inside(name))));
        let made = own.made.into_iter();
        self.made
            .extend(made.map(|(name, data)| (inside(name), data)));
        self.sizes.extend(own.sizes);
        number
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

/// The drawings of a sheet as they are written.
#[derive(Default)]
pub(super) struct Drawn {
    /// By the cells they are in.
    pub in_cells: Vec<((u32, u32), String)>,
    /// Those that stay where they are whatever the cells do.
    pub on_sheet: String,
}

/// Where columns or rows start, in inches.
struct Edges {
    /// The first of each run of one size, where it starts and that size.
    runs: Vec<(u32, f64, f64)>,
}

impl Edges {
    /// `known` has the first and last of each run and its size, in their
    /// order; what is in none has the size `usual`.
    fn new(known: impl Iterator<Item = (u32, u32, f64)>, usual: f64) -> Self {
        let mut runs = vec![(0, 0., usual)];
        let (mut next, mut start) = (0, 0.);
        for (first, last, size) in known {
            if first < next || last < first {
                continue;
            }
            if first == next {
                runs.pop();
            }
            start += f64::from(first - next) * usual;
            runs.push((first, start, size));
            next = last + 1;
            start += f64::from(next - first) * size;
            runs.push((next, start, usual));
        }
        Self { runs }
    }

    fn start(&self, at: u32) -> f64 {
        let run = self.runs.partition_point(|(first, ..)| *first <= at);
        let (first, start, size) = self.runs[run.saturating_sub(1)];
        start + f64::from(at - first) * size
    }

    /// Which one is at `place`, and how far into it that is.
    fn find(&self, place: f64, count: u32) -> (u32, f64) {
        let run = self.runs.partition_point(|(_, start, _)| *start <= place);
        let (first, start, size) = self.runs[run.saturating_sub(1)];
        let past = if size > 0. {
            (place - start) / size
        } else {
            0.
        };
        // What is not a whole one only by how numbers are kept is one.
        let at = first + (past + 1e-9).floor().clamp(0., f64::from(count)) as u32;
        let at = at.min(count - 1);
        (at, (place - self.start(at)).max(0.))
    }
}

/// How wide columns and how high rows are.
struct Sizes {
    columns: Edges,
    rows: Edges,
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
        let mut rows = BTreeMap::new();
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
        let columns = columns
            .into_iter()
            .map(|(at, (last, size))| (at, last, size));
        let rows = rows.into_iter().map(|(at, size)| (at, at, size));
        let base = number(&format, "baseColWidth").map(|digits| digits as u32);
        let width = number(&format, "defaultColWidth").map_or_else(
            || f64::from(zcel_core::print::base_col_px(base.unwrap_or(8), 7.)) / 96.,
            wide,
        );
        let height = number(&format, "defaultRowHeight").unwrap_or(15.) / 72.;
        Self {
            columns: Edges::new(columns, width),
            rows: Edges::new(rows, height),
        }
    }

    /// Where a corner is on the sheet.
    fn place(&self, (row, col, x, y): Corner) -> [f64; 2] {
        [self.columns.start(col) + x, self.rows.start(row) + y]
    }
}

/// The row and column something is in, and how far into them.
type Corner = (u32, u32, f64, f64);

/// How many a sheet has.
const ROWS: u32 = zcel_core::MAX_ROWS;
const COLS: u32 = zcel_core::MAX_COLS;

/// A corner: the row and column it is in and how far into them.
fn corner(node: &Node) -> Option<Corner> {
    let number = |name: &str| child(node, name)?.text().trim().parse::<f64>().ok();
    Some((
        number("row")? as u32,
        number("col")? as u32,
        number("colOff").unwrap_or(0.) / 914_400.,
        number("rowOff").unwrap_or(0.) / 914_400.,
    ))
}

impl Drawn {
    fn put(&mut self, cell: Option<Corner>, drawing: String) {
        match cell {
            Some((row, col, ..)) => self.in_cells.push(((row, col), drawing)),
            None => self.on_sheet += &drawing,
        }
    }
}

/// The attributes of something that sizes with the cells up to `last`.
/// Excel does not read them.
fn ends(sheet: &str, last: Option<Corner>) -> String {
    let Some((row, col, x, y)) = last else {
        return String::new();
    };
    attr(
        "table:end-cell-address",
        address(sheet, [row, row, col, col]),
    ) + &attr("table:end-x", inches(x))
        + &attr("table:end-y", inches(y))
}

/// The attribute of a drawing that is not printed, unless it is not shown
/// either.
fn shown(only: bool, drawing: &str) -> &'static str {
    let start = drawing.split('>').next().unwrap_or_default();
    if only && !start.contains(" draw:display=") {
        r#" draw:display="screen""#
    } else {
        ""
    }
}

impl Writer<'_> {
    /// The drawings of a sheet.
    pub(super) fn drawings(&mut self, sheet: &Sheet) -> Drawn {
        let mut out = Drawn::default();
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
            let from = child(anchor, "from").and_then(corner);
            if from.is_some_and(|(row, col, ..)| row >= ROWS || col >= COLS) {
                continue;
            }
            let start = from.map_or_else(
                || {
                    let place = child(anchor, "pos");
                    [length(place, "x"), length(place, "y")]
                },
                |from| sizes.place(from),
            );
            let last = child(anchor, "to").and_then(corner);
            let last = last.map(|(row, col, x, y)| (row.min(ROWS - 1), col.min(COLS - 1), x, y));
            let (width, height) = match last {
                Some(last) => {
                    let end = sizes.place(last);
                    ((end[0] - start[0]).max(0.), (end[1] - start[1]).max(0.))
                }
                None => {
                    let ext = child(anchor, "ext");
                    (length(ext, "cx"), length(ext, "cy"))
                }
            };
            // One that does not move with the cells is in none.
            let cell = from.filter(|_| anchor.get("editAs") != Some("absolute"));
            let [x, y] = cell.map_or(start, |(_, _, x, y)| [x, y]);
            let sizing = matches!(anchor.get("editAs"), None | Some("twoCell"));
            let last = last.filter(|_| sizing && cell.is_some());
            let client = child(anchor, "clientData");
            let says = |name: &str| client.is_none_or(|c| is_set(c, name, true));
            if !says("fLocksWithSheet") {
                self.lost.add(shapes::LOCKS);
            }
            let object = shapes::chosen(object).unwrap_or(object);
            let hidden = shapes::about(object).is_some_and(|a| is_set(a, "hidden", false));
            if hidden && !says("fPrintsWithSheet") {
                self.lost
                    .add("that some hidden shapes are not printed when shown");
            }
            if matches!(local(object), "sp" | "cxnSp" | "pic" | "grpSp") {
                let shape = self.shape(object, [x, y, width, height], &around);
                let Some((mut shape, sideways)) = shape else {
                    continue;
                };
                // The end is that of the shape before it is turned.
                let last = last.filter(|_| !sideways).or_else(|| {
                    last?;
                    let middle = [start[0] + width / 2., start[1] + height / 2.];
                    let end = [middle[0] + height / 2., middle[1] + width / 2.];
                    let (col, x) = sizes.columns.find(end[0].max(0.), COLS);
                    let (row, y) = sizes.rows.find(end[1].max(0.), ROWS);
                    Some((row, col, x, y))
                });
                let more = ends(&sheet.name, last) + shown(!says("fPrintsWithSheet"), &shape);
                if let Some(at) = shape.find(' ') {
                    shape.insert_str(at, &more);
                }
                out.put(cell, shape);
                continue;
            }
            let Some(inside) = self.object(object, &targets, (width, height)) else {
                continue;
            };
            let node = shapes::about(object);
            let decorative = node.map_or("", shapes::decorative);
            let about = |name: &str| node.and_then(|a| a.get(name)).unwrap_or_default();
            let style = self.styles.other(
                "gr",
                "graphic",
                "",
                &format!(
                    r#"<style:graphic-properties draw:stroke="none" draw:fill="none"{decorative}/>"#
                ),
            );
            self.shown += 1;
            let hidden = if hidden {
                r#" draw:display="none""#
            } else {
                ""
            };
            let frame = format!(
                "<draw:frame{}{hidden}{}{}{}{}{}{}{}{}>{inside}<svg:title>{}</svg:title><svg:desc>{}</svg:desc></draw:frame>",
                ends(&sheet.name, last),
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
            let more = shown(!says("fPrintsWithSheet"), &frame);
            out.put(cell, frame.replacen(' ', &format!("{more} "), 1));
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
                let Some(number) = target.and_then(|l| self.chart(&l.target, size)) else {
                    self.lost.add("some charts and diagrams");
                    return None;
                };
                Some(format!(
                    "<draw:object{}{SHOWN}",
                    attr("xlink:href", format!("Object {number}/"))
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
