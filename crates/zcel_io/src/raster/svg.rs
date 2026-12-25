//! SVG pictures drawn into images, with resvg, for the window to paint.
//!
//! A workbook can hold any SVG, and neither usvg, which reads it, nor resvg
//! and tiny-skia, which paint it, are made for files that mean harm: numbers
//! too large end them with a panic, elements that repeat one another take all
//! the memory there is, and an image named by its path is read from there,
//! from another computer too. So a file goes through these steps, on a thread
//! of its own:
//!
//! 1. `weigh.rs` reads the XML alone and works out how much the file comes to
//!    with everything it repeats written out, before usvg does that.
//! 2. usvg makes a tree of it, its text in the fonts it will be drawn in.
//!    Images within it are taken from the file itself and from nowhere else.
//! 3. `measure.rs` goes over the tree as resvg will and adds up the memory
//!    and the work, and how far off the page a path goes. What is too much at
//!    the size asked for is drawn smaller, or not at all.
//! 4. resvg draws what was measured: the same tree, so nothing can differ.
//!
//! A panic in any of it ends that thread, and the picture counts as one that
//! cannot be shown. For that zcel is built to unwind (see [`is_guarded`]).

use std::cell::Cell;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use resvg::usvg::{self, ImageKind, Options, Tree, fontdb};
use tiny_skia::{Pixmap, Transform};

use super::{Raster, unmultiplied};
use crate::FontBook;

mod measure;
mod weigh;

/// The longest side of an image drawn, and the most pixels of one.
const LONGEST: f32 = 8192.;
const LARGEST: f32 = (1 << 24) as f32;

/// How many pixels one of the SVG's own takes at least, so that its edges
/// are soft when it is painted at its own size.
const FINE: f32 = 2.;

/// The most bytes of a file, unpacked if it was packed.
const LONGEST_FILE: u64 = 32 << 20;

/// How deep SVGs may lie in one another as images.
const DEEPEST: u32 = 3;

/// The most pixels of an image inside an SVG.
const LARGEST_IMAGE: u64 = 1 << 25;

/// How long fonts may be searched for characters the chosen one lacks.
const SEARCH: Duration = Duration::from_secs(2);

/// The stack of the thread that draws: usvg and resvg go into elements by
/// calling themselves, as deep as `weigh.rs` lets them lie.
const STACK: usize = 64 << 20;

/// An SVG drawn.
#[derive(Debug)]
pub struct DrawnSvg {
    pub raster: Raster,
    pub fineness: Fineness,
}

/// How large an SVG was drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fineness {
    /// Its own width and height, in pixels at 100%.
    pub size: (f32, f32),
    /// The pixels drawn to one of its own.
    pub scale: f32,
    /// Whether it cannot be drawn any larger than this.
    pub is_finest: bool,
}

impl Fineness {
    /// Whether it is sharp when shown so many pixels wide and high.
    pub fn serves(&self, shown: (f32, f32)) -> bool {
        self.is_finest || needed(self.size, shown) <= self.scale * 1.01
    }
}

/// The pixels to one of the SVG's own that `shown` asks for.
fn needed(size: (f32, f32), shown: (f32, f32)) -> f32 {
    (shown.0 / size.0).max(shown.1 / size.1)
}

/// Draws an SVG, packed or not, to be shown `shown` pixels wide and high.
/// `None` for one that is damaged or takes too much. It can take seconds, so
/// it is not for the window's thread; two are never drawn at once, so that
/// what one may take is all that is taken.
pub fn draw_svg(bytes: &[u8], shown: (f32, f32)) -> Option<DrawnSvg> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .name("svg".into())
            .stack_size(STACK)
            .spawn_scoped(scope, || {
                GUARDED.set(true);
                draw(bytes, shown)
            })
            .ok()?
            .join()
            .ok()?
    })
}

thread_local! {
    static GUARDED: Cell<bool> = const { Cell::new(false) };
}

/// Whether a panic on this thread is caught and costs only the picture being
/// drawn. The program's panic hook asks: any other panic ends zcel.
pub fn is_guarded() -> bool {
    GUARDED.try_with(Cell::get).unwrap_or(false)
}

// With `panic = "abort"` a damaged SVG would end the program.
#[cfg(not(panic = "unwind"))]
compile_error!("raster/svg.rs needs a build that unwinds: panics in usvg and resvg are caught");

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn draw(bytes: &[u8], shown: (f32, f32)) -> Option<DrawnSvg> {
    let read = Reading::default();
    let options = read.options();
    let tree = read.tree(bytes, &options)?;
    let size = (tree.size().width(), tree.size().height());
    // Twice its own size, or that doubled until it is as large as it shows,
    // so that zooming draws it again only now and then.
    let mut scale = FINE;
    let wanted = needed(size, shown);
    while scale < wanted && scale < 1e6 {
        scale *= 2.;
    }
    let most = (LONGEST / size.0.max(size.1)).min((LARGEST / size.0 / size.1).sqrt());
    let mut is_finest = scale >= most;
    scale = scale.min(most);
    let images = lock(&read.images);
    // One that is too much at this size may not be at a smaller one.
    for _ in 0..5 {
        let side = |v: f32| ((v * scale).round() as u32).clamp(1, LONGEST as u32);
        let (width, height) = (side(size.0), side(size.1));
        let to = Transform::from_scale(width as f32 / size.0, height as f32 / size.1);
        if measure::fits(&tree, to, (width, height), &images) {
            let mut pixels = Pixmap::new(width, height)?;
            resvg::render(&tree, to, &mut pixels.as_mut());
            let mut rgba = pixels.take();
            for pixel in rgba.as_chunks_mut::<4>().0 {
                *pixel = unmultiplied(*pixel);
            }
            return Some(DrawnSvg {
                raster: Raster {
                    width,
                    height,
                    rect: [0., 0., f64::from(size.0), f64::from(size.1)],
                    rgba,
                },
                fineness: Fineness {
                    size,
                    scale,
                    is_finest,
                },
            });
        }
        if (width, height) == (1, 1) {
            break;
        }
        is_finest = true;
        scale /= 2.;
    }
    None
}

/// The pixels of each image within an SVG, by where its bytes are kept.
type Images = HashMap<usize, u64>;

/// What has been read of one file, the SVGs within it together.
#[derive(Default)]
struct Reading {
    load: Mutex<weigh::Load>,
    images: Mutex<Images>,
    depth: AtomicU32,
    /// An image within it was too much, or something else no picture is worth.
    refused: AtomicBool,
    search: Mutex<Search>,
}

/// The search for characters the chosen font lacks.
#[derive(Default)]
struct Search {
    until: Option<Instant>,
    missing: HashSet<char>,
}

impl Reading {
    /// The options GPUI reads an SVG with, but for what reaches out of the
    /// file: usvg reads an image named by a path, from another computer too.
    fn options(&self) -> Options<'_> {
        let mut options = Options::default();
        options.image_href_resolver.resolve_string = Box::new(|_, _| None);
        options.image_href_resolver.resolve_data =
            Box::new(|kind, data, options| self.image(kind, data, options));
        let select = usvg::FontResolver::default_font_selector();
        options.font_resolver.select_font = Box::new(move |font, db| {
            // Reading the installed fonts takes long; most SVGs have no text.
            if db.is_empty() {
                *db = FontBook::system().shared_database();
            }
            let any = fontdb::Query {
                families: &[fontdb::Family::SansSerif],
                ..Default::default()
            };
            select(font, db)
                .or_else(|| db.query(&any))
                .or_else(|| db.faces().next().map(|f| f.id))
        });
        let fall_back = usvg::FontResolver::default_fallback_selector();
        options.font_resolver.select_fallback = Box::new(move |c, used, db| {
            if let Some(emoji) = emoji_font(c, used, db) {
                return Some(emoji);
            }
            let mut search = lock(&self.search);
            let until = *search.until.get_or_insert_with(|| Instant::now() + SEARCH);
            if search.missing.contains(&c) || Instant::now() > until {
                return None;
            }
            let found = fall_back(c, used, db);
            if found.is_none() {
                search.missing.insert(c);
            }
            found
        });
        options
    }

    /// The tree of an SVG or of one within it.
    fn tree(&self, bytes: &[u8], options: &Options) -> Option<Tree> {
        let unpacked;
        let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            let packed = flate2::read::GzDecoder::new(bytes);
            packed.take(LONGEST_FILE + 1).read_to_end(&mut out).ok()?;
            unpacked = out;
            &unpacked[..]
        } else {
            bytes
        };
        let text = std::str::from_utf8(bytes).ok()?;
        let xml = match bytes.len() as u64 <= LONGEST_FILE {
            true => weigh::read(text),
            false => Err(weigh::Refused::TooMuch),
        };
        let load = xml.as_ref().map_err(|e| *e).and_then(weigh::weigh);
        let (Ok(xml), Ok(load)) = (&xml, load) else {
            // One within another that is only damaged is left out.
            if !matches!(xml, Err(weigh::Refused::Damaged)) {
                self.refuse();
            }
            return None;
        };
        if !lock(&self.load).add(&load) {
            self.refuse();
            return None;
        }
        let tree = Tree::from_xmltree(xml, options).ok()?;
        (!self.refused.load(Ordering::Relaxed)).then_some(tree)
    }

    fn refuse(&self) {
        self.refused.store(true, Ordering::Relaxed);
    }

    /// An image the SVG holds in itself.
    fn image(&self, kind: &str, data: Arc<Vec<u8>>, options: &Options) -> Option<ImageKind> {
        let format = image::guess_format(&data).ok();
        let vector = match kind {
            "image/svg+xml" => true,
            "text/plain" => format.is_none(),
            _ => false,
        };
        if vector {
            if self.depth.load(Ordering::Relaxed) == DEEPEST {
                self.refuse();
                return None;
            }
            self.depth.fetch_add(1, Ordering::Relaxed);
            let tree = self.tree(&data, options);
            self.depth.fetch_sub(1, Ordering::Relaxed);
            return tree.map(ImageKind::SVG);
        }
        let format = format?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&data[..]));
        reader.set_format(format);
        let (width, height) = reader.into_dimensions().ok()?;
        let pixels = u64::from(width) * u64::from(height);
        if pixels > LARGEST_IMAGE {
            self.refuse();
            return None;
        }
        // A frame of a GIF can be larger than the GIF says it is, so it is
        // unpacked here, where that is seen to.
        let data = if format == image::ImageFormat::Gif {
            let unpacked = weigh::Load {
                bytes: 4. * pixels as f64,
                ..Default::default()
            };
            if !lock(&self.load).add(&unpacked) {
                self.refuse();
                return None;
            }
            let frame = image::load_from_memory_with_format(&data, format).ok()?;
            let mut png = std::io::Cursor::new(Vec::new());
            frame.write_to(&mut png, image::ImageFormat::Png).ok()?;
            Arc::new(png.into_inner())
        } else {
            data
        };
        lock(&self.images).insert(Arc::as_ptr(&data).addr(), pixels);
        Some(match format {
            image::ImageFormat::Png | image::ImageFormat::Gif => ImageKind::PNG(data),
            image::ImageFormat::Jpeg => ImageKind::JPEG(data),
            image::ImageFormat::WebP => ImageKind::WEBP(data),
            _ => return None,
        })
    }
}

/// The system's font of emoji, for the characters that are shown as one.
fn emoji_font(c: char, used: &[fontdb::ID], db: &fontdb::Database) -> Option<fontdb::ID> {
    let is_emoji = matches!(
        u32::from(c),
        0x231a..=0x231b
            | 0x23e9..=0x23f3
            | 0x25fd..=0x25fe
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x26a1..=0x26fd
            | 0x2705..=0x2728
            | 0x274c..=0x2757
            | 0x2795..=0x27bf
            | 0x2b1b..=0x2b55
            | 0x1f004..=0x1faff
    );
    if !is_emoji {
        return None;
    }
    [
        "Segoe UI Emoji",
        "Segoe UI Symbol",
        "Apple Color Emoji",
        "Noto Color Emoji",
    ]
    .iter()
    .find_map(|name| {
        let id = db.query(&fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            ..Default::default()
        })?;
        let has = |data: &[u8], index| {
            let face = ttf_parser::Face::parse(data, index).ok()?;
            face.glyph_index(c)
        };
        let found = !used.contains(&id) && db.with_face_data(id, has).flatten().is_some();
        found.then_some(id)
    })
}

#[cfg(test)]
mod tests;
