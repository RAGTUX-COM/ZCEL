//! The fonts a printed page is measured and drawn with: the system's, as
//! fontdb finds them (and on macOS the fonts Microsoft Office carries, so
//! Calibri and Aptos print as themselves when Office is installed), read
//! with ttf-parser.
//!
//! A cell's font is found by its family, then by a family with the same
//! metrics (Carlito for Calibri, Liberation Sans for Arial and so on),
//! then by a common sans serif. A character that face lacks is drawn from
//! the first face that has it, so text in any script prints when some
//! installed font covers it. Only faces with TrueType outlines are used,
//! as those are what the PDF writer can subset.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use fontdb::{Database, Family, Query, Style, Weight};
use zcel_core::print::{ApproxMeasure, Font, Measure};

/// Families with the same metrics as one a file names, to try in order.
const ALIASES: &[(&str, &[&str])] = &[
    ("Calibri", &["Carlito"]),
    ("Cambria", &["Caladea"]),
    ("Arial", &["Liberation Sans", "Arimo", "Helvetica"]),
    ("Helvetica", &["Arial", "Liberation Sans"]),
    ("Times New Roman", &["Liberation Serif", "Tinos", "Times"]),
    ("Courier New", &["Liberation Mono", "Cousine", "Courier"]),
];

/// Families to fall back on when neither the family asked for nor an
/// alias is installed.
const FALLBACKS: &[&str] = &[
    "Arial",
    "Helvetica",
    "Liberation Sans",
    "DejaVu Sans",
    "Noto Sans",
    "Verdana",
];

/// Faces to look in first for characters the cell's font lacks.
const COVERAGE: &[&str] = &[
    "Arial Unicode MS",
    "Noto Sans",
    "DejaVu Sans",
    "Noto Sans CJK SC",
    "Droid Sans Fallback",
    "Microsoft YaHei",
    "MS Gothic",
    "Malgun Gothic",
    "Segoe UI Symbol",
];

/// One face read from the system.
pub(crate) struct Face {
    pub(crate) data: Arc<Vec<u8>>,
    pub(crate) index: u32,
    /// The family as the face names itself.
    pub(crate) family: String,
    pub(crate) post_script_name: String,
    pub(crate) units: f32,
    pub(crate) ascender: f32,
    pub(crate) descender: f32,
    pub(crate) line_gap: f32,
    /// Windows' ascender, which leaves more above the letters than the
    /// other where a font keeps its line gap there.
    pub(crate) windows_ascender: f32,
    pub(crate) cap_height: f32,
    pub(crate) italic_angle: f32,
    pub(crate) bbox: [i16; 4],
    /// Its weight is bold (or heavier) and its style italic.
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) fixed_pitch: bool,
    pub(crate) serif: bool,
    /// What each character maps to: its glyph and advance.
    glyphs: HashMap<char, Option<(u16, u16)>>,
}

impl Face {
    fn read(data: Arc<Vec<u8>>, index: u32, info: &fontdb::FaceInfo) -> Option<Self> {
        let face = ttf_parser::Face::parse(&data, index).ok()?;
        // Only TrueType outlines can be subset.
        let raw = face.raw_face();
        raw.table(ttf_parser::Tag::from_bytes(b"glyf"))?;
        raw.table(ttf_parser::Tag::from_bytes(b"loca"))?;
        let b = face.global_bounding_box();
        let family = info.families.first().map(|f| f.0.as_str()).unwrap_or("");
        let serif = [
            "Times", "Serif", "Cambria", "Georgia", "Garamond", "Book", "Palatino",
        ]
        .iter()
        .any(|w| family.contains(w));
        Some(Self {
            units: f32::from(face.units_per_em().max(1)),
            ascender: f32::from(face.ascender()),
            descender: f32::from(face.descender()),
            line_gap: f32::from(face.line_gap()),
            windows_ascender: face
                .tables()
                .os2
                .map_or(0., |t| f32::from(t.windows_ascender())),
            cap_height: face
                .capital_height()
                .map_or(f32::from(face.ascender()) * 0.7, f32::from),
            italic_angle: face.italic_angle(),
            bbox: [b.x_min, b.y_min, b.x_max, b.y_max],
            bold: info.weight.0 >= 600,
            italic: info.style != Style::Normal,
            fixed_pitch: info.monospaced,
            serif,
            family: family.to_owned(),
            post_script_name: info.post_script_name.clone(),
            glyphs: HashMap::new(),
            index,
            data: data.clone(),
        })
    }

    /// The glyph and advance of `c`, if the face has it.
    pub(crate) fn glyph(&mut self, c: char) -> Option<(u16, u16)> {
        if let Some(found) = self.glyphs.get(&c) {
            return *found;
        }
        let found = ttf_parser::Face::parse(&self.data, self.index)
            .ok()
            .and_then(|face| {
                let id = face.glyph_index(c)?;
                Some((id.0, face.glyph_hor_advance(id).unwrap_or(0)))
            });
        self.glyphs.insert(c, found);
        found
    }

    /// The advance of glyph `gid`, in font units.
    pub(crate) fn advance(&self, gid: u16) -> u16 {
        ttf_parser::Face::parse(&self.data, self.index)
            .ok()
            .and_then(|f| f.glyph_hor_advance(ttf_parser::GlyphId(gid)))
            .unwrap_or(0)
    }
}

/// A run of text drawn from one face: `face` indexes [`FontBook`]'s
/// faces, or is `None` when no face could be found at all; `synthetic`
/// says whether bold and italic must be faked, the face having neither.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Run {
    pub(crate) face: Option<usize>,
    pub(crate) glyphs: Vec<(u16, char)>,
    /// The advance of the whole run, in points.
    pub(crate) width: f32,
    pub(crate) fake_bold: bool,
    pub(crate) fake_italic: bool,
}

#[derive(Default)]
struct State {
    faces: Vec<Face>,
    by_id: HashMap<fontdb::ID, Option<usize>>,
    /// The face found for a family, bold and italic.
    by_request: HashMap<(String, bool, bool), Option<usize>>,
    /// The face a character the asked-for face lacks comes from.
    fallback: HashMap<char, Option<usize>>,
    coverage_loaded: bool,
    coverage: Vec<usize>,
}

/// The system's fonts, for measuring and drawing printed text.
pub struct FontBook {
    db: Arc<Database>,
    state: Mutex<State>,
}

impl FontBook {
    /// The fonts installed on this machine, read once.
    pub fn system() -> &'static FontBook {
        static BOOK: OnceLock<FontBook> = OnceLock::new();
        BOOK.get_or_init(|| {
            let mut db = Database::new();
            db.load_system_fonts();
            // Office for Mac keeps its fonts inside its bundles.
            for app in ["Microsoft Excel", "Microsoft Word", "Microsoft PowerPoint"] {
                let dir = format!("/Applications/{app}.app/Contents/Resources/DFonts");
                if std::path::Path::new(&dir).is_dir() {
                    db.load_fonts_dir(dir);
                    break;
                }
            }
            FontBook::with_database(db)
        })
    }

    /// A book over the fonts in `db`, for tests that bring their own.
    pub fn with_database(db: Database) -> Self {
        Self {
            db: Arc::new(db),
            state: Mutex::new(State::default()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.db.is_empty()
    }

    pub(crate) fn database(&self) -> &Database {
        &self.db
    }

    /// The same fonts for usvg, which keeps them as long as a drawing's tree.
    pub(crate) fn shared_database(&self) -> Arc<Database> {
        self.db.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Loads the face fontdb knows as `id`, once.
    fn load(&self, state: &mut State, id: fontdb::ID) -> Option<usize> {
        if let Some(found) = state.by_id.get(&id) {
            return *found;
        }
        let info = self.db.face(id)?;
        let loaded = self
            .db
            .with_face_data(id, |data, index| (Arc::new(data.to_vec()), index))
            .and_then(|(data, index)| Face::read(data, index, info))
            .map(|face| {
                state.faces.push(face);
                state.faces.len() - 1
            });
        state.by_id.insert(id, loaded);
        loaded
    }

    /// The face of `family` closest to bold and italic as asked, if the
    /// family is installed with TrueType outlines.
    fn family_face(
        &self,
        state: &mut State,
        family: &str,
        bold: bool,
        italic: bool,
    ) -> Option<usize> {
        let families = [Family::Name(family)];
        let query = Query {
            families: &families,
            weight: if bold { Weight::BOLD } else { Weight::NORMAL },
            style: if italic { Style::Italic } else { Style::Normal },
            ..Query::default()
        };
        let id = self.db.query(&query)?;
        // fontdb falls back on other families for generic ones only, but
        // check the name all the same.
        let info = self.db.face(id)?;
        if !info
            .families
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(family))
        {
            return None;
        }
        self.load(state, id)
    }

    /// Whether the face fontdb knows as `id` has TrueType outlines (and
    /// a glyph for `c`), read where it lies without copying it.
    fn usable(&self, id: fontdb::ID, c: Option<char>) -> bool {
        self.db
            .with_face_data(id, |data, index| {
                let Ok(face) = ttf_parser::Face::parse(data, index) else {
                    return false;
                };
                face.raw_face()
                    .table(ttf_parser::Tag::from_bytes(b"glyf"))
                    .is_some()
                    && c.is_none_or(|c| face.glyph_index(c).is_some())
            })
            .unwrap_or(false)
    }

    /// Whether `family`, or one that measures the same, is installed.
    pub(crate) fn has_family(&self, family: &str) -> bool {
        let mut state = self.lock();
        let aliases = ALIASES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(family))
            .map_or(&[][..], |(_, a)| *a);
        std::iter::once(family)
            .chain(aliases.iter().copied())
            .any(|family| self.family_face(&mut state, family, false, false).is_some())
    }

    /// The face `font` draws with.
    fn primary(&self, state: &mut State, font: &Font) -> Option<usize> {
        let key = (font.family.clone(), font.bold, font.italic);
        if let Some(found) = state.by_request.get(&key) {
            return *found;
        }
        let aliases = ALIASES
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&font.family))
            .map_or(&[][..], |(_, a)| *a);
        let found = std::iter::once(font.family.as_str())
            .chain(aliases.iter().copied())
            .chain(FALLBACKS.iter().copied())
            .find_map(|family| self.family_face(state, family, font.bold, font.italic))
            .or_else(|| {
                // Anything at all with TrueType outlines and Latin letters.
                let id = self
                    .db
                    .faces()
                    .map(|f| f.id)
                    .find(|&id| self.usable(id, Some('a')))?;
                self.load(state, id)
            });
        state.by_request.insert(key, found);
        found
    }

    /// A face other than the cell's that has `c`.
    fn fallback(&self, state: &mut State, c: char) -> Option<usize> {
        if let Some(found) = state.fallback.get(&c) {
            return *found;
        }
        if !state.coverage_loaded {
            state.coverage_loaded = true;
            let mut coverage = Vec::new();
            for family in COVERAGE {
                if let Some(face) = self.family_face(state, family, false, false) {
                    coverage.push(face);
                }
            }
            state.coverage = coverage;
        }
        let mut found = None;
        for i in state.coverage.clone() {
            if state.faces[i].glyph(c).is_some() {
                found = Some(i);
                break;
            }
        }
        if found.is_none() {
            // Every installed face, the slow way, once per character,
            // reading each in place and keeping only the one that has it.
            let id = self
                .db
                .faces()
                .map(|f| f.id)
                .find(|&id| self.usable(id, Some(c)));
            found = id.and_then(|id| self.load(state, id));
        }
        state.fallback.insert(c, found);
        found
    }

    /// `text` in `font` as runs of glyphs, each from one face.
    pub(crate) fn runs(&self, text: &str, font: &Font) -> Vec<Run> {
        let mut state = self.lock();
        let primary = self.primary(&mut state, font);
        let mut runs: Vec<Run> = Vec::new();
        for c in text.chars() {
            if c.is_control() {
                continue;
            }
            let mut face = primary;
            let mut glyph = primary.and_then(|p| state.faces[p].glyph(c));
            if glyph.is_none()
                && !c.is_whitespace()
                && let Some(f) = self.fallback(&mut state, c)
            {
                face = Some(f);
                glyph = state.faces[f].glyph(c);
            }
            let (gid, advance) =
                glyph.unwrap_or((0, face.map_or(0, |f| state.faces[f].advance(0))));
            let units = face.map_or(1000., |f| state.faces[f].units);
            let width = f32::from(advance) / units * font.size;
            let (fake_bold, fake_italic) = face.map_or((false, false), |f| {
                let f = &state.faces[f];
                (font.bold && !f.bold, font.italic && !f.italic)
            });
            match runs.last_mut() {
                Some(run) if run.face == face => {
                    run.glyphs.push((gid, c));
                    run.width += width;
                }
                _ => runs.push(Run {
                    face,
                    glyphs: vec![(gid, c)],
                    width,
                    fake_bold,
                    fake_italic,
                }),
            }
        }
        runs
    }

    /// Runs `f` on face `index`.
    pub(crate) fn with_face<T>(&self, index: usize, f: impl FnOnce(&mut Face) -> T) -> Option<T> {
        let mut state = self.lock();
        state.faces.get_mut(index).map(f)
    }

    /// The family `font` is drawn in, as the face found for it names
    /// itself, and the font file holding that face, for a view to load
    /// so it draws text in the face it was measured in.
    pub fn face_for(&self, font: &Font) -> Option<(String, Arc<Vec<u8>>)> {
        let mut state = self.lock();
        let face = self.primary(&mut state, font)?;
        let f = &state.faces[face];
        Some((f.family.clone(), f.data.clone()))
    }

    /// The vertical metrics of `font`'s face, as fractions of its size:
    /// ascent, descent (positive) and the gap between lines.
    fn metrics(&self, font: &Font) -> Option<(f32, f32, f32)> {
        let mut state = self.lock();
        let face = self.primary(&mut state, font)?;
        let f = &state.faces[face];
        Some((
            f.ascender / f.units,
            -f.descender / f.units,
            f.line_gap / f.units,
        ))
    }
}

impl Measure for FontBook {
    fn width(&self, text: &str, font: &Font) -> f32 {
        if self.is_empty() {
            return ApproxMeasure.width(text, font);
        }
        self.runs(text, font).iter().map(|r| r.width).sum()
    }

    fn ascent(&self, font: &Font) -> f32 {
        self.metrics(font)
            .map_or_else(|| ApproxMeasure.ascent(font), |m| m.0 * font.size)
    }

    fn line_ascent(&self, font: &Font) -> f32 {
        let mut state = self.lock();
        let Some(face) = self.primary(&mut state, font) else {
            return ApproxMeasure.line_ascent(font);
        };
        let f = &state.faces[face];
        // Never so far down that the letters' tails leave the line.
        let most = f.ascender + f.line_gap.max(0.);
        f.windows_ascender.clamp(f.ascender.min(most), most) / f.units * font.size
    }

    fn descent(&self, font: &Font) -> f32 {
        self.metrics(font)
            .map_or_else(|| ApproxMeasure.descent(font), |m| m.1 * font.size)
    }

    fn line_height(&self, font: &Font) -> f32 {
        self.metrics(font).map_or_else(
            || ApproxMeasure.line_height(font),
            |(a, d, g)| (a + d + g) * font.size,
        )
    }
    fn has_family(&self, family: &str) -> bool {
        let font = Font {
            family: family.to_owned(),
            size: 10.,
            bold: false,
            italic: false,
        };
        self.face_for(&font)
            .is_some_and(|(found, _)| found.eq_ignore_ascii_case(family))
    }

    fn outline(
        &self,
        text: &str,
        font: &Font,
        spacing: f64,
    ) -> Option<Vec<zcel_core::shape::mark::Segment>> {
        (!self.is_empty()).then(|| crate::raster::letters(self, text, font, spacing))
    }
}
