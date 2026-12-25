//! Lines of text as a metafile sets them: each letter an outline at the
//! place the file gives it.

use std::collections::HashMap;
use std::rc::Rc;

use tiny_skia::Stroke;
use zcel_core::print::Font;
use zcel_core::shape::mark::Segment;

use crate::pdf::FontBook;

/// The measures of the face a font is drawn in, as shares of its size.
#[derive(Debug, Clone, Copy)]
pub(super) struct Look {
    pub(super) face: Option<usize>,
    /// Windows' ascent and descent, which lines are placed by.
    pub(super) ascent: f64,
    pub(super) descent: f64,
    /// How far its letters reach over and under the line at most.
    pub(super) reach: (f64, f64),
    /// The mean width of a letter.
    pub(super) mean: f64,
    /// How far over the baseline the underline and the line that strikes
    /// out lie, and how thick they are.
    pub(super) under: (f64, f64),
    pub(super) strike: (f64, f64),
    pub(super) fake_bold: bool,
    pub(super) fake_italic: bool,
}

/// One letter of a line.
#[derive(Debug, Clone, Copy)]
pub(super) struct Letter {
    pub(super) face: Option<usize>,
    pub(super) id: u16,
    /// As a share of the size.
    pub(super) advance: f64,
    pub(super) bold: bool,
    pub(super) italic: bool,
}

/// The faces and outlines a metafile has used so far.
pub(super) struct Letters<'a> {
    fonts: &'a FontBook,
    /// The families asked for, and whether they are installed.
    known: HashMap<String, bool>,
    looks: HashMap<(String, bool, bool), Look>,
    outlines: HashMap<(usize, u16, bool), Rc<[Segment]>>,
}

fn plain(family: &str, bold: bool, italic: bool) -> Font {
    Font {
        family: family.to_owned(),
        size: 1.,
        bold,
        italic,
    }
}

impl<'a> Letters<'a> {
    pub(super) fn new(fonts: &'a FontBook) -> Self {
        Self {
            fonts,
            known: HashMap::new(),
            looks: HashMap::new(),
            outlines: HashMap::new(),
        }
    }

    /// The family a font of this name is drawn in. For one that is not
    /// installed GDI goes by what the file says of its letters, as
    /// `GetTextFace` answered: Courier New where all are as wide, Times New
    /// Roman where they have serifs, and else Arial.
    pub(super) fn family(&mut self, name: &str, pitch: u8) -> String {
        let fonts = self.fonts;
        let known = self.known.entry(name.to_owned());
        if *known.or_insert_with(|| fonts.has_family(name)) {
            return name.to_owned();
        }
        match (pitch & 3, pitch >> 4) {
            (1, _) => "Courier New".to_owned(),
            (_, 1) => "Times New Roman".to_owned(),
            _ => name.to_owned(),
        }
    }

    pub(super) fn look(&mut self, family: &str, bold: bool, italic: bool) -> Look {
        let key = (family.to_owned(), bold, italic);
        if let Some(look) = self.looks.get(&key) {
            return *look;
        }
        let runs = self.fonts.runs("x", &plain(family, bold, italic));
        let run = runs.first();
        let mut look = Look {
            face: run.and_then(|r| r.face),
            ascent: 0.9,
            descent: 0.21,
            reach: (0.9, 0.21),
            mean: 0.44,
            under: (-0.1, 0.07),
            strike: (0.26, 0.05),
            fake_bold: run.is_some_and(|r| r.fake_bold),
            fake_italic: run.is_some_and(|r| r.fake_italic),
        };
        if let Some(face) = look.face {
            self.fonts.with_face(face, |face| {
                let Ok(read) = ttf_parser::Face::parse(&face.data, face.index) else {
                    return;
                };
                let share = |v: i16| f64::from(v) / f64::from(face.units);
                look.ascent = share(read.ascender());
                look.descent = -share(read.descender());
                if let Some(os2) = read.tables().os2 {
                    look.ascent = share(os2.windows_ascender());
                    // The parser gives it as below the line.
                    look.descent = share(os2.windows_descender()).abs();
                }
                let all = read.global_bounding_box();
                look.reach = (share(all.y_max), -share(all.y_min));
                // `xAvgCharWidth` follows the table's version.
                let raw = read.raw_face();
                if let Some(mean) = raw
                    .table(ttf_parser::Tag::from_bytes(b"OS/2"))
                    .and_then(|t| Some(i16::from_be_bytes([*t.get(2)?, *t.get(3)?])))
                    .filter(|v| *v > 0)
                {
                    look.mean = share(mean);
                }
                if let Some(line) = read.underline_metrics() {
                    look.under = (share(line.position), share(line.thickness));
                }
                if let Some(line) = read.strikeout_metrics() {
                    look.strike = (share(line.position), share(line.thickness));
                }
            });
        }
        self.looks.insert(key, look);
        look
    }

    /// The letters of `text`, one for each of its characters.
    pub(super) fn set(&self, text: &[char], family: &str, bold: bool, italic: bool) -> Vec<Letter> {
        // The fonts pass over control characters, which here are nothing.
        let seen: String = text
            .iter()
            .map(|c| if c.is_control() { ' ' } else { *c })
            .collect();
        let mut out = Vec::with_capacity(text.len());
        for run in self.fonts.runs(&seen, &plain(family, bold, italic)) {
            for (id, c) in run.glyphs {
                let advance = run
                    .face
                    .and_then(|f| {
                        self.fonts.with_face(f, |f| match f.glyph(c) {
                            Some((_, w)) => f32::from(w) / f.units,
                            None => f32::from(f.advance(id)) / f.units,
                        })
                    })
                    .unwrap_or(0.5);
                out.push(Letter {
                    face: run.face,
                    id,
                    advance: f64::from(advance),
                    bold: run.fake_bold,
                    italic: run.fake_italic,
                });
            }
        }
        for (letter, c) in out.iter_mut().zip(text) {
            if c.is_control() {
                letter.face = None;
                letter.advance = 0.;
            }
        }
        out
    }

    /// Letters a file gives by their numbers in the font it names, which
    /// say nothing in another: `None` then.
    pub(super) fn numbered(
        &mut self,
        ids: &[u16],
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<Vec<Letter>> {
        let look = self.look(family, bold, italic);
        let face = look.face?;
        self.fonts.with_face(face, |f| {
            f.family.eq_ignore_ascii_case(family).then(|| {
                ids.iter()
                    .map(|&id| Letter {
                        face: Some(face),
                        id,
                        advance: f64::from(f32::from(f.advance(id)) / f.units),
                        bold: look.fake_bold,
                        italic: look.fake_italic,
                    })
                    .collect()
            })
        })?
    }

    /// A letter's outline at a size of one, y going down.
    pub(super) fn outline(&mut self, letter: &Letter) -> Option<Rc<[Segment]>> {
        let face = letter.face?;
        let key = (face, letter.id, letter.bold);
        if let Some(outline) = self.outlines.get(&key) {
            return Some(outline.clone());
        }
        let outline = self
            .fonts
            .with_face(face, |face| {
                let read = ttf_parser::Face::parse(&face.data, face.index).ok()?;
                let mut pen = Pen {
                    out: Vec::new(),
                    now: (0., 0.),
                    k: 1. / f64::from(face.units),
                };
                read.outline_glyph(ttf_parser::GlyphId(letter.id), &mut pen);
                Some(pen.out)
            })
            .flatten()
            .map(|mut outline| {
                if letter.bold
                    && let Some(path) = crate::raster::path(&outline)
                    && let Some(around) = path.stroke(
                        &Stroke {
                            width: 0.035,
                            ..Stroke::default()
                        },
                        64.,
                    )
                {
                    outline.extend(crate::raster::segments(&around));
                }
                outline
            })
            .unwrap_or_default();
        let outline: Rc<[Segment]> = outline.into();
        self.outlines.insert(key, outline.clone());
        Some(outline)
    }
}

struct Pen {
    out: Vec<Segment>,
    now: (f64, f64),
    k: f64,
}

impl Pen {
    fn at(&self, x: f32, y: f32) -> (f64, f64) {
        (f64::from(x) * self.k, -f64::from(y) * self.k)
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.now = self.at(x, y);
        self.out.push(Segment::Move(self.now));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.now = self.at(x, y);
        self.out.push(Segment::Line(self.now));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, to) = (self.at(x1, y1), self.at(x, y));
        self.out.push(quad(self.now, c, to));
        self.now = to;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.now = self.at(x, y);
        self.out
            .push(Segment::Cubic(self.at(x1, y1), self.at(x2, y2), self.now));
    }
    fn close(&mut self) {
        self.out.push(Segment::Close);
    }
}

/// A curve of one control point as one of two.
fn quad(from: (f64, f64), c: (f64, f64), to: (f64, f64)) -> Segment {
    let toward = |p: (f64, f64)| (p.0 + (c.0 - p.0) * 2. / 3., p.1 + (c.1 - p.1) * 2. / 3.);
    Segment::Cubic(toward(from), toward(to), to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_that_is_missing_is_drawn_in_one_of_its_kind() {
        let mut letters = Letters::new(FontBook::system());
        // Any pitch and family, as LOGFONT has them in one byte.
        for (pitch, family) in [
            (0, "No Such Font"),
            (0x01, "Courier New"),
            (0x31, "Courier New"),
            (0x12, "Times New Roman"),
            (0x10, "Times New Roman"),
            (0x22, "No Such Font"),
            (0x42, "No Such Font"),
        ] {
            assert_eq!(letters.family("No Such Font", pitch), family, "{pitch}");
        }
        if FontBook::system().has_family("Arial") {
            assert_eq!(letters.family("Arial", 0x12), "Arial");
        }
    }
}
