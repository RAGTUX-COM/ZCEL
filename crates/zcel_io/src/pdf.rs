//! PDF export: a sheet's printed pages (see `zcel_core::print`) written as
//! a PDF 1.7 file, by hand. Each page is one content stream of filled
//! rectangles, stroked lines and text; text is set in the system's fonts
//! (see `fonts.rs`), each embedded as a subset with its glyph ids as the
//! character codes (`Identity-H`), and a `ToUnicode` map, so text in any
//! script prints, and can be searched and copied, wherever an installed
//! font covers it. Content and fonts are compressed.
//!
//! Writing the file here rather than through a PDF crate costs some 400
//! lines and keeps the dependencies to what the app already builds:
//! fontdb and ttf-parser for fonts, flate2 for compression.

pub(crate) mod fonts;
mod images;
mod line_tables;
mod shapes;
mod subset;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

pub use fonts::FontBook;
pub use line_tables::LineTables;
pub(crate) use shapes::{EFFECT_DOTS, dots_drawn};
use zcel_core::print::{
    HeaderContext, Item, PageLayout, PageSetup, PrintWhat, job_pages, layout_page, paginate,
    part_context, print_job,
};
use zcel_core::{Book, SheetId};

use crate::Error;
use shapes::Resources;

/// The pages `sheet` prints with `setup`, laid out in the system's fonts.
pub fn layout_pages(
    book: &Book,
    sheet: SheetId,
    setup: &PageSetup,
    context: &HeaderContext,
) -> Vec<PageLayout> {
    let fonts = FontBook::system();
    let pagination = paginate(book, sheet, setup);
    (0..pagination.pages.len())
        .map(|i| layout_page(book, sheet, setup, &pagination, i, fonts, context))
        .collect()
}

/// The pages printing `what` makes, with `sheet` in front, laid out in
/// the system's fonts: one sheet's, the selection's, or every visible
/// sheet's in tab order, numbered straight on.
pub fn layout_job(
    book: &Book,
    sheet: SheetId,
    what: PrintWhat,
    context: &HeaderContext,
) -> Vec<PageLayout> {
    let fonts = FontBook::system();
    let parts = print_job(book, sheet, what);
    parts
        .iter()
        .flat_map(|part| {
            let ctx = part_context(book, &parts, part, context);
            (0..part.pagination.pages.len())
                .map(move |i| {
                    layout_page(
                        book,
                        part.sheet,
                        &part.setup,
                        &part.pagination,
                        i,
                        fonts,
                        &ctx,
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The most pages zcel lays out for one PDF file or one printing. A sheet
/// used down to its last cells has millions, which nobody means to print
/// and no printer takes.
pub const MAX_PAGES: usize = 100_000;

/// What became of an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Exported {
    /// The file was written, with so many pages.
    Pages(usize),
    /// There is nothing to print, and no file.
    Nothing,
    /// It was told to stop, and wrote nothing.
    Stopped,
    /// It would have so many pages, more than [`MAX_PAGES`], and no file
    /// was written.
    TooMany(usize),
}

/// Writes the pages `sheet` prints to a PDF file at `path`. Returns how
/// many pages it has; with none, nothing is written.
pub fn export_pdf(
    book: &Book,
    sheet: SheetId,
    context: &HeaderContext,
    path: &Path,
) -> Result<usize, Error> {
    match export_job(book, sheet, PrintWhat::Sheet, context, path, &mut |_, _| {
        true
    })? {
        Exported::Pages(n) => Ok(n),
        Exported::Nothing | Exported::Stopped => Ok(0),
        Exported::TooMany(n) => Err(Error::Io(std::io::Error::other(format!(
            "the sheet has {n} pages, more than the {MAX_PAGES} a file may have"
        )))),
    }
}

/// Writes the pages printing `what` makes (see [`layout_job`]) to a PDF
/// file at `path`, laying them out one at a time. `going` hears how many
/// are done, of how many, before each, and says whether to go on.
pub fn export_job(
    book: &Book,
    sheet: SheetId,
    what: PrintWhat,
    context: &HeaderContext,
    path: &Path,
    going: &mut dyn FnMut(usize, usize) -> bool,
) -> Result<Exported, Error> {
    let title = match what {
        PrintWhat::Workbook | PrintWhat::Sheets(_) if !context.file.is_empty() => {
            context.file.clone()
        }
        _ => book.sheet_name(sheet).to_owned(),
    };
    let parts = print_job(book, sheet, what);
    let count = job_pages(&parts);
    if count == 0 {
        return Ok(Exported::Nothing);
    }
    if count > MAX_PAGES {
        return Ok(Exported::TooMany(count));
    }
    let fonts = FontBook::system();
    let mut stopped = false;
    let mut done = 0;
    let pages = parts.iter().flat_map(|part| {
        let context = part_context(book, &parts, part, context);
        (0..part.pagination.pages.len()).map(move |i| (part, i, context.clone()))
    });
    let pages = pages.map_while(|(part, i, context)| {
        stopped = !going(done, count);
        done += 1;
        let (setup, pagination) = (&part.setup, &part.pagination);
        (!stopped).then(|| layout_page(book, part.sheet, setup, pagination, i, fonts, &context))
    });
    let bytes = pdf_of(pages, fonts, &title);
    if stopped || !going(count, count) {
        return Ok(Exported::Stopped);
    }
    crate::replace_file(path, &bytes)?;
    Ok(Exported::Pages(count))
}

/// A number as PDF writes it: at most three decimals, no trailing zeros.
fn num(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0. };
    let mut s = format!("{v:.3}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    if s == "-0" { "0".to_owned() } else { s }
}

fn rgb(color: u32) -> String {
    let c = |shift: u32| num(((color >> shift) & 0xff) as f32 / 255.);
    format!("{} {} {}", c(16), c(8), c(0))
}

/// A string as a PDF text string: plain where it is printable ASCII,
/// else UTF-16 with a byte order mark.
fn text_string(s: &str) -> String {
    if s.chars().all(|c| (' '..='~').contains(&c)) {
        let escaped = s
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        return format!("({escaped})");
    }
    let mut hex = String::from("<FEFF");
    for unit in s.encode_utf16() {
        let _ = write!(hex, "{unit:04X}");
    }
    hex.push('>');
    hex
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = e.write_all(data);
    e.finish().unwrap_or_default()
}

/// The glyphs a document draws from one face, and the text each stands
/// for.
#[derive(Default)]
struct FaceUse {
    glyphs: BTreeSet<u16>,
    text: BTreeMap<u16, char>,
}

/// One page's content stream, noting the glyphs it draws.
fn content(
    page: &PageLayout,
    fonts: &FontBook,
    used: &mut BTreeMap<usize, FaceUse>,
    resources: &mut Resources,
) -> String {
    let h = page.height;
    let mut out = String::new();
    let clip_to = |out: &mut String, c: &zcel_core::print::Rect| {
        let _ = writeln!(
            out,
            "{} {} {} {} re W n",
            num(c.x),
            num(h - c.y - c.h),
            num(c.w),
            num(c.h)
        );
    };
    for item in &page.items {
        match item {
            Item::Shape {
                points,
                closed,
                fill,
                stroke,
                clip,
            } => {
                let Some((first, rest)) = points.split_first() else {
                    continue;
                };
                out.push_str("q\n");
                clip_to(&mut out, clip);
                if let Some(fill) = fill {
                    let _ = write!(out, "{} rg ", rgb(*fill));
                }
                if let Some((color, width)) = stroke {
                    let _ = write!(out, "{} RG {} w 1 j 1 J [] 0 d ", rgb(*color), num(*width));
                }
                let _ = write!(out, "{} {} m", num(first.0), num(h - first.1));
                for p in rest {
                    let _ = write!(out, " {} {} l", num(p.0), num(h - p.1));
                }
                let paint = match (fill.is_some() && *closed, stroke.is_some(), closed) {
                    (true, true, _) => " b",
                    (true, false, _) => " f",
                    (false, true, true) => " s",
                    (false, true, false) => " S",
                    (false, false, _) => " n",
                };
                let _ = writeln!(out, "{paint}\nQ");
            }
            Item::Image {
                rect,
                picture,
                clip,
            } => {
                let index = resources.picture(picture);
                out.push_str("q\n");
                clip_to(&mut out, clip);
                let _ = writeln!(
                    out,
                    "{} 0 0 {} {} {} cm /Im{index} Do\nQ",
                    num(rect.w),
                    num(rect.h),
                    num(rect.x),
                    num(h - rect.y - rect.h)
                );
            }
            Item::Drawn {
                marks,
                origin,
                scale,
                clip,
            } => shapes::draw(
                &mut out,
                marks,
                &shapes::At {
                    origin: *origin,
                    scale: *scale,
                    clip: *clip,
                    page: h,
                },
                fonts,
                used,
                resources,
            ),
            Item::Fill { rect, color } => {
                let _ = writeln!(
                    out,
                    "{} rg {} {} {} {} re f",
                    rgb(*color),
                    num(rect.x),
                    num(h - rect.y - rect.h),
                    num(rect.w),
                    num(rect.h)
                );
            }
            Item::Line {
                from,
                to,
                width,
                color,
                dash,
            } => {
                let pattern: Vec<String> = dash.pattern(*width).iter().map(|d| num(*d)).collect();
                let _ = writeln!(
                    out,
                    "{} w {} RG [{}] 0 d {} {} m {} {} l S",
                    num(*width),
                    rgb(*color),
                    pattern.join(" "),
                    num(from.0),
                    num(h - from.1),
                    num(to.0),
                    num(h - to.1)
                );
            }
            Item::Text {
                x,
                baseline,
                text,
                font,
                color,
                clip,
            } => set_text(
                &mut out,
                fonts,
                used,
                h,
                (*x, *baseline),
                (text, font, *color),
                clip.as_ref(),
                0.,
            ),
            Item::Turned {
                x,
                baseline,
                text,
                font,
                color,
                clip,
                degrees,
                ..
            } => set_text(
                &mut out,
                fonts,
                used,
                h,
                (*x, *baseline),
                (text, font, *color),
                Some(clip),
                *degrees,
            ),
        }
    }
    out
}

/// One line of text starting at `(x, baseline)` (from the page's top),
/// turned `degrees` counter-clockwise about its start, cut off outside
/// `clip`: a run of glyphs per face, each placed by a text matrix.
#[allow(clippy::too_many_arguments)]
fn set_text(
    out: &mut String,
    fonts: &FontBook,
    used: &mut BTreeMap<usize, FaceUse>,
    h: f32,
    (x, baseline): (f32, f32),
    (text, font, color): (&str, &zcel_core::print::Font, u32),
    clip: Option<&zcel_core::print::Rect>,
    degrees: f32,
) {
    let runs = fonts.runs(text, font);
    if runs.iter().all(|r| r.face.is_none()) {
        return;
    }
    out.push_str("q\n");
    if let Some(c) = clip {
        let _ = writeln!(
            out,
            "{} {} {} {} re W n",
            num(c.x),
            num(h - c.y - c.h),
            num(c.w),
            num(c.h)
        );
    }
    let _ = writeln!(out, "BT {} rg", rgb(color));
    let angle = degrees.to_radians();
    let (sin, cos) = (angle.sin(), angle.cos());
    let mut at = 0.;
    for run in &runs {
        let Some(face) = run.face else {
            at += run.width;
            continue;
        };
        let use_ = used.entry(face).or_default();
        let mut hex = String::with_capacity(run.glyphs.len() * 4);
        for &(gid, c) in &run.glyphs {
            use_.glyphs.insert(gid);
            use_.text.entry(gid).or_insert(c);
            let _ = write!(hex, "{gid:04X}");
        }
        if run.fake_bold {
            let _ = write!(out, "2 Tr {} w {} RG ", num(font.size * 0.035), rgb(color));
        } else {
            out.push_str("0 Tr ");
        }
        // A level line slants a face with no italic; a turned one does not.
        let skew = if run.fake_italic && degrees == 0. {
            0.2
        } else {
            0.
        };
        let _ = writeln!(
            out,
            "/F{face} {} Tf {} {} {} {} {} {} Tm <{hex}> Tj",
            num(font.size),
            num(cos),
            num(sin),
            num(skew * cos - sin),
            num(skew * sin + cos),
            num(x + at * cos),
            num(h - baseline + at * sin)
        );
        at += run.width;
    }
    out.push_str("ET\nQ\n");
}

/// A PDF document under construction: objects by number, from 1.
struct Objects {
    bodies: Vec<Vec<u8>>,
}

impl Objects {
    /// Sets aside a number for an object written later.
    fn reserve(&mut self) -> usize {
        self.bodies.push(Vec::new());
        self.bodies.len()
    }

    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.bodies[id - 1] = body.into();
    }

    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    /// A stream object, compressed, with `extra` entries in its dictionary.
    fn stream(&mut self, data: &[u8], extra: &str) -> usize {
        let packed = deflate(data);
        let mut body = format!(
            "<< /Length {} /Filter /FlateDecode{extra} >>\nstream\n",
            packed.len()
        )
        .into_bytes();
        body.extend_from_slice(&packed);
        body.extend_from_slice(b"\nendstream");
        self.add(body)
    }

    fn finish(self, root: usize, info: usize) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut offsets = Vec::with_capacity(self.bodies.len());
        for (i, body) in self.bodies.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(body);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", self.bodies.len() + 1);
        for offset in offsets {
            let _ = writeln!(table, "{offset:010} 00000 n ");
        }
        let _ = write!(
            table,
            "trailer\n<< /Size {} /Root {root} 0 R /Info {info} 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            self.bodies.len() + 1
        );
        out.extend_from_slice(table.as_bytes());
        out
    }
}

/// A name with only the characters PDF names may hold plainly.
fn pdf_name(s: &str) -> String {
    let name: String = s
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if name.is_empty() {
        "Font".to_owned()
    } else {
        name
    }
}

/// The six capital letters that mark a subset, from what it holds.
fn subset_tag(glyphs: &BTreeSet<u16>, face: usize) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ face as u64;
    for g in glyphs {
        h ^= u64::from(*g);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    (0..6)
        .map(|i| char::from(b'A' + ((h >> (i * 5)) % 26) as u8))
        .collect()
}

/// The `ToUnicode` map: which text each glyph stands for.
fn to_unicode(text: &BTreeMap<u16, char>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let pairs: Vec<(&u16, &char)> = text.iter().collect();
    for chunk in pairs.chunks(100) {
        let _ = writeln!(out, "{} beginbfchar", chunk.len());
        for (gid, c) in chunk {
            let mut units = [0u16; 2];
            let hex: String = c
                .encode_utf16(&mut units)
                .iter()
                .map(|u| format!("{u:04X}"))
                .collect();
            let _ = writeln!(out, "<{gid:04X}> <{hex}>");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    out
}

/// The pages as a PDF file, with `title` in its properties.
pub fn write_pdf(pages: &[PageLayout], fonts: &FontBook, title: &str) -> Vec<u8> {
    pdf_of(pages.iter().cloned(), fonts, title)
}

/// The same of pages laid out as they are asked for, of which only what is
/// written is kept.
fn pdf_of(pages: impl Iterator<Item = PageLayout>, fonts: &FontBook, title: &str) -> Vec<u8> {
    let mut objects = Objects { bodies: Vec::new() };
    let catalog = objects.reserve();
    let page_tree = objects.reserve();
    let mut used: BTreeMap<usize, FaceUse> = BTreeMap::new();
    let mut resources = Resources::default();
    // Each page's size and its contents.
    let streams: Vec<(f32, f32, usize)> = pages
        .map(|p| {
            let drawn = content(&p, fonts, &mut used, &mut resources);
            let contents = objects.stream(drawn.as_bytes(), "");
            (p.width, p.height, contents)
        })
        .collect();

    // The pictures, each once however often it is drawn. One of a kind
    // that cannot go in a PDF leaves its name bound to nothing drawn.
    let mut xobjects = String::from("<<");
    let pictures = resources.pictures.iter().map(|p| images::image(p));
    let painted = resources.painted.into_iter().map(Some);
    let all = pictures
        .enumerate()
        .map(|(i, image)| (format!("Im{i}"), image))
        .chain(
            painted
                .enumerate()
                .map(|(i, image)| (format!("Sh{i}"), image)),
        );
    for (name, image) in all {
        let Some(image) = image else {
            // An empty form, so that the page's `Do` has something to do.
            let empty = objects.stream(b"", " /Type /XObject /Subtype /Form /BBox [0 0 1 1]");
            let _ = write!(xobjects, " /{name} {empty} 0 R");
            continue;
        };
        let mask = image.alpha.as_ref().map(|alpha| {
            objects.stream(
                alpha,
                &format!(
                    " /Type /XObject /Subtype /Image /Width {} /Height {} \
                     /ColorSpace /DeviceGray /BitsPerComponent 8",
                    image.width, image.height
                ),
            )
        });
        let mut dict = format!(
            " /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} \
             /BitsPerComponent 8",
            image.width, image.height, image.space
        );
        if let Some(mask) = mask {
            let _ = write!(dict, " /SMask {mask} 0 R");
        }
        let id = match &image.data {
            images::Data::Jpeg(bytes) => {
                // Photoshop's CMYK JPEGs are stored inverted.
                if image.space == "/DeviceCMYK" {
                    dict.push_str(" /Decode [1 0 1 0 1 0 1 0]");
                }
                let mut body = format!(
                    "<< /Length {} /Filter /DCTDecode{dict} >>\nstream\n",
                    bytes.len()
                )
                .into_bytes();
                body.extend_from_slice(bytes);
                body.extend_from_slice(b"\nendstream");
                objects.add(body)
            }
            images::Data::Raw(samples) => objects.stream(samples, &dict),
        };
        let _ = write!(xobjects, " /{name} {id} 0 R");
    }
    xobjects.push_str(" >>");
    // The opacities things are drawn with.
    let mut states = String::new();
    if !resources.alphas.is_empty() {
        states.push_str("/ExtGState <<");
        for alpha in &resources.alphas {
            let share = num(*alpha as f32 / 1000.);
            let _ = write!(states, " /GS{alpha} << /ca {share} /CA {share} >>");
        }
        states.push_str(" >> ");
    }

    // The fonts, once every page has said which glyphs it needs.
    let mut font_refs: HashMap<usize, usize> = HashMap::new();
    for (&face, use_) in &used {
        let Some(info) = fonts.with_face(face, |f| {
            let widths: Vec<(u16, f32)> = use_
                .glyphs
                .iter()
                .map(|&g| (g, f32::from(f.advance(g)) * 1000. / f.units))
                .collect();
            let program = subset::subset(&f.data, f.index, &use_.glyphs);
            let k = 1000. / f.units;
            let flags = 32
                | if f.fixed_pitch { 1 } else { 0 }
                | if f.serif { 2 } else { 0 }
                | if f.italic { 64 } else { 0 };
            (
                widths,
                program,
                f.post_script_name.clone(),
                format!(
                    "/Flags {flags} /FontBBox [{} {} {} {}] /ItalicAngle {} /Ascent {} /Descent {} /CapHeight {} /StemV {}",
                    num(f32::from(f.bbox[0]) * k),
                    num(f32::from(f.bbox[1]) * k),
                    num(f32::from(f.bbox[2]) * k),
                    num(f32::from(f.bbox[3]) * k),
                    num(f.italic_angle),
                    num(f.ascender * k),
                    num(f.descender * k),
                    num(f.cap_height * k),
                    if f.bold { 120 } else { 80 }
                ),
            )
        }) else {
            continue;
        };
        let (widths, program, ps_name, metrics) = info;
        let Some(program) = program else {
            continue;
        };
        let name = format!("{}+{}", subset_tag(&use_.glyphs, face), pdf_name(&ps_name));
        let file = objects.stream(&program, &format!(" /Length1 {}", program.len()));
        let descriptor = objects.add(format!(
            "<< /Type /FontDescriptor /FontName /{name} {metrics} /FontFile2 {file} 0 R >>"
        ));
        let mut w = String::new();
        for (g, width) in &widths {
            let _ = write!(w, "{g} [{}] ", num(*width));
        }
        let cid = objects.add(format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {descriptor} 0 R /DW 1000 /W [{w}] /CIDToGIDMap /Identity >>"
        ));
        let cmap = objects.stream(to_unicode(&use_.text).as_bytes(), "");
        let type0 = objects.add(format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
             /DescendantFonts [{cid} 0 R] /ToUnicode {cmap} 0 R >>"
        ));
        font_refs.insert(face, type0);
    }
    let mut font_dict = String::from("<<");
    let mut faces: Vec<(&usize, &usize)> = font_refs.iter().collect();
    faces.sort();
    for (face, id) in faces {
        let _ = write!(font_dict, " /F{face} {id} 0 R");
    }
    font_dict.push_str(" >>");

    let mut kids = Vec::new();
    for (width, height, contents) in streams {
        let id = objects.add(format!(
            "<< /Type /Page /Parent {page_tree} 0 R /MediaBox [0 0 {} {}] \
             /Resources << /Font {font_dict} /XObject {xobjects} {states}\
             /ProcSet [/PDF /Text /ImageB /ImageC] >> /Contents {contents} 0 R >>",
            num(width),
            num(height)
        ));
        kids.push(format!("{id} 0 R"));
    }
    objects.set(
        page_tree,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            kids.len()
        ),
    );
    objects.set(
        catalog,
        format!("<< /Type /Catalog /Pages {page_tree} 0 R >>"),
    );
    let info = objects.add(format!(
        "<< /Title {} /Producer (zcel) /Creator (zcel) >>",
        text_string(title)
    ));
    objects.finish(catalog, info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use zcel_core::print::{Dash, Font, Rect};
    use zcel_core::{CellRef, Picture};

    #[test]
    fn a_job_stops_when_told_to_and_refuses_millions_of_pages() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for row in [0, 499] {
            book.set_input(sheet, CellRef::new(row, 0), "1").unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.pdf");
        let export = |book: &Book, going: &mut dyn FnMut(usize, usize) -> bool| {
            let context = HeaderContext::default();
            export_job(book, sheet, PrintWhat::Sheet, &context, &path, going).unwrap()
        };
        let mut heard = Vec::new();
        let stopped = export(&book, &mut |done, of| {
            heard.push((done, of));
            done < 3
        });
        assert_eq!(stopped, Exported::Stopped);
        assert_eq!(
            heard,
            [(0, 12), (1, 12), (2, 12), (3, 12), (3, 12)][..heard.len()]
        );
        assert!(!path.exists());
        assert_eq!(export(&book, &mut |_, _| true), Exported::Pages(12));
        std::fs::remove_file(&path).unwrap();

        let last = CellRef::new(zcel_core::MAX_ROWS - 1, zcel_core::MAX_COLS - 1);
        book.set_input(sheet, last, "1").unwrap();
        let refused = export(&book, &mut |_, _| panic!("no page is laid out"));
        assert!(matches!(refused, Exported::TooMany(n) if n > 30_000_000));
        assert!(!path.exists());
    }

    /// Checks the file's cross-reference table points at every object,
    /// and returns the objects' dictionaries (what comes before any
    /// stream) as text.
    fn check_structure(pdf: &[u8]) -> Vec<String> {
        assert!(pdf.starts_with(b"%PDF-1.7\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let find = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).position(|w| w == needle);
        let rfind =
            |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).rposition(|w| w == needle);
        let at = rfind(pdf, b"startxref\n").expect("startxref") + b"startxref\n".len();
        let tail = std::str::from_utf8(&pdf[at..]).unwrap();
        let start: usize = tail.lines().next().unwrap().parse().unwrap();
        let table = std::str::from_utf8(&pdf[start..]).expect("the table is text");
        assert!(table.starts_with("xref\n"));
        let mut lines = table.lines().skip(1);
        let count: usize = lines
            .next()
            .unwrap()
            .split(' ')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert!(lines.next().unwrap().starts_with("0000000000 65535 f"));
        let mut bodies = Vec::new();
        for i in 1..count {
            let entry = lines.next().unwrap();
            // Twenty bytes with the line end.
            assert_eq!(entry.len(), 19, "{entry:?}");
            let offset: usize = entry[..10].parse().unwrap();
            let head = format!("{i} 0 obj\n");
            assert!(
                pdf[offset..].starts_with(head.as_bytes()),
                "object {i} is not at {offset}"
            );
            let body = &pdf[offset + head.len()..];
            let end = find(body, b"\nendobj\n").expect("endobj");
            let body = &body[..end];
            let dict = match find(body, b"stream\n") {
                Some(s) => {
                    let length: usize = String::from_utf8_lossy(&body[..s])
                        .split("/Length ")
                        .nth(1)
                        .and_then(|t| t.split(' ').next())
                        .and_then(|n| n.parse().ok())
                        .expect("a stream has a length");
                    let data = &body[s + 7..];
                    assert!(data[length..].starts_with(b"\nendstream"));
                    // Every stream inflates.
                    let mut inflated = Vec::new();
                    std::io::Read::read_to_end(
                        &mut flate2::read::ZlibDecoder::new(&data[..length]),
                        &mut inflated,
                    )
                    .expect("the stream inflates");
                    String::from_utf8_lossy(&body[..s]).into_owned()
                }
                None => String::from_utf8_lossy(body).into_owned(),
            };
            bodies.push(dict);
        }
        assert!(table.contains(&format!("/Size {count}")));
        bodies
    }

    fn page(items: Vec<Item>) -> PageLayout {
        PageLayout {
            width: 612.,
            height: 792.,
            scale: 1.,
            items,
            regions: Vec::new(),
        }
    }

    #[test]
    fn shapes_and_pictures_are_drawn_and_a_picture_is_held_once() {
        let fonts = FontBook::system();
        let clip = Rect {
            x: 40.,
            y: 40.,
            w: 300.,
            h: 300.,
        };
        let dot = Arc::new(
            Picture::from_bytes(include_bytes!("../examples/data/dot.png").to_vec(), None).unwrap(),
        );
        let image = |x: f32| Item::Image {
            rect: Rect {
                x,
                y: 60.,
                w: 48.,
                h: 24.,
            },
            picture: Arc::clone(&dot),
            clip,
        };
        let items = vec![
            Item::Shape {
                points: vec![(50., 50.), (90., 50.), (70., 80.)],
                closed: true,
                fill: Some(0x4472C4),
                stroke: None,
                clip,
            },
            Item::Shape {
                points: vec![(50., 90.), (60., 95.), (70., 85.)],
                closed: false,
                fill: None,
                stroke: Some((0xFF0000, 1.5)),
                clip,
            },
            image(100.),
            image(200.),
        ];
        let pdf = write_pdf(&[page(items.clone()), page(items)], fonts, "Pictures");
        let objects = check_structure(&pdf);
        let all = objects.join("\n");
        assert_eq!(
            all.matches("/Subtype /Image").count(),
            1,
            "one image object"
        );
        assert!(all.contains("/XObject << /Im0 "));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("/Width 24 /Height 24") || all.contains("/Width"));
        // The streams are deflated; the first that reads as text with a
        // `Do` in it is a page's content.
        let content = pdf
            .windows(7)
            .enumerate()
            .filter(|(_, w)| *w == b"stream\n")
            .find_map(|(at, _)| {
                let mut bytes = Vec::new();
                let mut z = flate2::read::ZlibDecoder::new(&pdf[at + 7..]);
                std::io::Read::read_to_end(&mut z, &mut bytes).ok()?;
                String::from_utf8(bytes).ok().filter(|t| t.contains(" Do"))
            })
            .expect("a page's content");
        assert!(
            content.contains("50 742 m 90 742 l 70 712 l f"),
            "{content}"
        );
        assert!(content.contains("1 0 0 RG 1.5 w"), "{content}");
        assert!(content.contains(" S\n"), "an open line is stroked");
        assert_eq!(content.matches("/Im0 Do").count(), 2);
        assert!(content.contains("48 0 0 24 100 708 cm"), "{content}");
    }

    #[test]
    fn a_written_pdf_is_well_formed() {
        let fonts = FontBook::system();
        let font = Font {
            family: "Arial".into(),
            size: 11.,
            bold: false,
            italic: false,
        };
        let items = vec![
            Item::Fill {
                rect: Rect {
                    x: 50.,
                    y: 50.,
                    w: 100.,
                    h: 20.,
                },
                color: 0xFFFF00,
            },
            Item::Line {
                from: (50., 70.),
                to: (150., 70.),
                width: 0.5,
                color: 0,
                dash: Dash::Dashed,
            },
            Item::Text {
                x: 52.,
                baseline: 66.,
                text: "Total (€) 東京".into(),
                font,
                color: 0,
                clip: Some(Rect {
                    x: 50.,
                    y: 50.,
                    w: 100.,
                    h: 20.,
                }),
            },
        ];
        let pdf = write_pdf(&[page(items), page(Vec::new())], fonts, "Budget (2026)");
        let objects = check_structure(&pdf);
        let all = objects.join("\n");
        assert!(all.contains("/Type /Catalog"));
        assert!(all.contains("/Count 2"));
        assert!(all.contains("/Title (Budget \\(2026\\))"));
        assert_eq!(all.matches("/Type /Page ").count(), 2);
        if !fonts.is_empty() {
            assert!(all.contains("/Subtype /Type0"));
            assert!(all.contains("/FontFile2"));
            assert!(all.contains("/ToUnicode"));
        }
    }

    #[test]
    fn numbers_and_strings_are_written_plainly() {
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(2.), "2");
        assert_eq!(num(-0.0001), "0");
        assert_eq!(num(0.12345), "0.123");
        assert_eq!(rgb(0xFF0000), "1 0 0");
        assert_eq!(text_string("Q1"), "(Q1)");
        assert_eq!(text_string("é"), "<FEFF00E9>");
        let map: BTreeMap<u16, char> = [(3, 'A'), (7, '😀')].into();
        let cmap = to_unicode(&map);
        assert!(cmap.contains("<0003> <0041>"));
        assert!(cmap.contains("<0007> <D83DDE00>"));
    }

    #[test]
    fn a_sheet_exports_its_pages() {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for r in 0..120 {
            book.set_input(sheet, CellRef::new(r, 0), &format!("Row {r}"))
                .unwrap();
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.pdf");
        let context = HeaderContext::default();
        let pages = export_pdf(&book, sheet, &context, &path).unwrap();
        assert_eq!(pages, 3);
        let bytes = std::fs::read(&path).unwrap();
        let objects = check_structure(&bytes);
        assert!(objects.join("\n").contains("/Count 3"));
        let empty = Book::new();
        let none = dir.path().join("none.pdf");
        assert_eq!(
            export_pdf(&empty, empty.first_sheet(), &context, &none).unwrap(),
            0
        );
        assert!(!none.exists());
    }
}
