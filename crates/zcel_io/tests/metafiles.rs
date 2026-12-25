//! Windows metafiles: each of `fixtures/metafiles` drawn as Excel draws it
//! (`tools/oracle/windows/make-metafiles.ps1` has Excel's drawing as the
//! mean colour of every nine by nine dots), damaged ones drawn without
//! harm, and those in a workbook read, printed and kept.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::print::{Font, HeaderContext};
use zcel_core::shape::mark::{Affine, Mark, Paint, Segment};
use zcel_core::{Anchor, Book, DrawingKind, Follows, Marker, Picture, PictureFormat, SheetId};
use zcel_io::raster::{Raster, draw};
use zcel_io::{FontBook, SaveOptions};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/metafiles")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(folder().join(name)).unwrap()
}

/// The files of the corpus, by name.
fn corpus() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".emf") || n.ends_with(".wmf"))
        .collect();
    names.sort();
    assert!(names.len() >= 14, "{names:?}");
    names
}

fn play(name: &str, bytes: Vec<u8>, (w, h): (f64, f64)) -> Option<Raster> {
    let picture = Picture::from_bytes(bytes, name.rsplit('.').next())?;
    let mark = Mark::Fill {
        path: vec![
            Segment::Move((0., 0.)),
            Segment::Line((w, 0.)),
            Segment::Line((w, h)),
            Segment::Line((0., h)),
            Segment::Close,
        ],
        paint: Paint::Picture {
            picture: Arc::new(picture),
            to_image: Affine::scale(1. / w, 1. / h),
            tiled: false,
            alpha: 1.,
            tints: Arc::default(),
        },
    };
    draw(&[mark], 1., Some([0., 0., w, h]), FontBook::system())
}

/// How far a mean colour of zcel's may be from Excel's, of 255: Excel's
/// are kept to 17.
const COLOR: i64 = 24;
/// And how far off its place, in dots of 1260 across.
const PLACE: i64 = 3;

/// The share of the cells of Excel's drawing that zcel's has nothing like
/// within `PLACE` dots, in thousandths, and a few of them.
fn apart(name: &str) -> (f64, Vec<String>) {
    let grid = std::fs::read_to_string(folder().join(name).with_extension("txt")).unwrap();
    let mut lines = grid.lines();
    let head: Vec<i64> = lines
        .next()
        .unwrap()
        .split(' ')
        .map(|n| n.parse().unwrap())
        .collect();
    let [width, height, n] = head[..] else {
        panic!("{head:?}");
    };
    let drawn = play(name, read(name), (width as f64, height as f64)).unwrap();
    // Sums of all above and left of each dot, on white.
    let (w, h) = (width as usize, height as usize);
    let edge = (-drawn.rect[0].round() as i64, -drawn.rect[1].round() as i64);
    let dot = |x: usize, y: usize| -> [i64; 3] {
        let (x, y) = (x as i64 + edge.0, y as i64 + edge.1);
        let at = ((y * i64::from(drawn.width) + x) * 4) as usize;
        let [r, g, b, a] = drawn.rgba[at..at + 4] else {
            unreachable!()
        };
        [r, g, b].map(|v| (i64::from(v) * i64::from(a) + 255 * (255 - i64::from(a))) / 255)
    };
    let mut sums = vec![[0_i64; 3]; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = [0; 3];
        for x in 0..w {
            let c = dot(x, y);
            for i in 0..3 {
                row[i] += c[i];
                sums[(y + 1) * (w + 1) + x + 1][i] = sums[y * (w + 1) + x + 1][i] + row[i];
            }
        }
    }
    let mean = |x: i64, y: i64| -> [i64; 3] {
        let (x0, y0) = (x.max(0), y.max(0));
        let (x1, y1) = ((x + n).min(width), (y + n).min(height));
        let at = |x: i64, y: i64| sums[(y * (width + 1) + x) as usize];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        std::array::from_fn(|i| (d[i] - b[i] - c[i] + a[i]) / ((x1 - x0) * (y1 - y0)))
    };
    let (mut count, mut wrong) = (0, Vec::new());
    for (row, line) in lines.enumerate() {
        let mut col = 0;
        for run in line.split(' ') {
            let (color, times) = run.split_once('*').unwrap_or((run, "1"));
            let color = i64::from_str_radix(color, 16).unwrap();
            let color = [color >> 8, color >> 4 & 15, color & 15].map(|v| v * 17);
            for _ in 0..times.parse().unwrap() {
                let (x, y) = (col * n, row as i64 * n);
                let mut low = [255; 3];
                let mut high = [0; 3];
                for dy in -PLACE..=PLACE {
                    for dx in -PLACE..=PLACE {
                        let c = mean(x + dx, y + dy);
                        for i in 0..3 {
                            low[i] = low[i].min(c[i]);
                            high[i] = high[i].max(c[i]);
                        }
                    }
                }
                let off = (0..3).any(|i| color[i] < low[i] - COLOR || color[i] > high[i] + COLOR);
                if off {
                    wrong.push(format!("{x},{y}: {color:?}, zcel {:?}", mean(x, y)));
                }
                count += 1;
                col += 1;
            }
        }
        assert_eq!(col, width / n, "{name} row {row}");
    }
    assert_eq!(count, width / n * (height / n), "{name}");
    let share = wrong.len() as f64 * 1000. / count as f64;
    wrong.truncate(12);
    (share, wrong)
}

/// Whether the fonts the scenes name are here; another's letters are not
/// where Excel's are.
fn has_fonts() -> bool {
    ["Arial", "Times New Roman", "Courier New"]
        .iter()
        .all(|family| {
            let font = Font {
                family: (*family).to_owned(),
                size: 10.,
                bold: false,
                italic: false,
            };
            FontBook::system()
                .face_for(&font)
                .is_some_and(|(name, _)| name == *family)
        })
}

#[test]
fn the_corpus_draws_as_excel_draws_it() {
    let fonts = has_fonts();
    let mut wrong = Vec::new();
    for name in corpus() {
        let words = ["words", "chart", "dual", "plus-only", "old", "paths"];
        if !fonts && words.iter().any(|w| name.starts_with(w)) {
            eprintln!("{name} skipped: its fonts are not installed");
            continue;
        }
        let (share, cells) = apart(&name);
        eprintln!("{name}: {share:.2} of a thousand cells apart");
        if share > 2. {
            wrong.push(format!("{name}: {share:.2} of a thousand {cells:#?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Numbers that come out the same every time (xorshift).
struct Numbers(u64);

impl Numbers {
    fn next(&mut self, under: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % under.max(1) as u64) as usize
    }
}

#[test]
fn damaged_files_do_no_harm() {
    let mut numbers = Numbers(0x2545_f491_4f6c_dd1d);
    let size = (48., 36.);
    for name in corpus() {
        let whole = read(&name);
        for _ in 0..12 {
            // Cut short anywhere.
            let cut = numbers.next(whole.len());
            play(&name, whole[..cut].to_vec(), size);
            // Bytes changed, some of them to what is largest or least.
            let mut bytes = whole.clone();
            for _ in 0..=numbers.next(24) {
                let at = numbers.next(bytes.len());
                bytes[at] = match numbers.next(4) {
                    0 => 0xff,
                    1 => 0x7f,
                    2 => 0,
                    _ => numbers.next(256) as u8,
                };
            }
            play(&name, bytes, size);
            // Whole numbers changed, past the header.
            let mut bytes = whole.clone();
            for _ in 0..=numbers.next(6) {
                let at = 108.min(bytes.len() / 2) + numbers.next(bytes.len() / 2);
                let at = at / 4 * 4;
                let odd = [u32::MAX, 0x8000_0000, 0x7fff_ffff, 0, 1, 0x0001_0000];
                let odd = odd[numbers.next(odd.len())].to_le_bytes();
                if let Some(four) = bytes.get_mut(at..at + 4) {
                    four.copy_from_slice(&odd);
                }
            }
            play(&name, bytes, size);
        }
    }
}

/// A record of an enhanced metafile.
fn record(kind: u32, words: &[u32]) -> Vec<u8> {
    let mut out = kind.to_le_bytes().to_vec();
    out.extend((8 + words.len() as u32 * 4).to_le_bytes());
    out.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    out
}

/// A file of these records behind the header of one of the corpus.
fn made_of(records: &[Vec<u8>]) -> Vec<u8> {
    let mut out = read("lines.emf");
    let head = u32::from_le_bytes(out[4..8].try_into().unwrap());
    out.truncate(head as usize);
    out.extend(records.concat());
    out
}

#[test]
fn a_file_cannot_ask_for_more_than_it_is_worth() {
    let started = std::time::Instant::now();
    let huge = 0x7fff_ffff;
    // Shapes with more points than there are bytes, and huge ones.
    let points = [0, 0, 0, 0, u32::MAX, 1, 2, 3, 4];
    let polys = [0, 0, 0, 0, u32::MAX, u32::MAX, 7, 7, 7];
    let region = [
        0,
        0,
        0,
        0,
        u32::MAX,
        1,
        32,
        1,
        u32::MAX,
        u32::MAX,
        0,
        0,
        huge,
        huge,
        0,
        0,
        huge,
        huge,
    ];
    let mut records = vec![
        record(3, &points),
        record(4, &points),
        record(8, &polys),
        record(74, &region),
        record(43, &[0x8000_0000, 0x8000_0000, huge, huge]),
        record(42, &[0x8000_0000, 0x8000_0000, huge, huge]),
        // A window with no size.
        record(17, &[8]),
        record(9, &[0, 0]),
        record(43, &[0, 0, 100, 100]),
    ];
    // States saved and never restored, and restored that were not saved.
    records.extend(std::iter::repeat_n(record(33, &[]), 100_000));
    records.push(record(34, &[0x8000_0000]));
    // A bitmap that says it is far larger than its bytes, over and over.
    let bitmap = [
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        30_000,
        30_000,
        80,
        40,
        120,
        0,
        0,
        0x00cc_0020,
        90,
        90,
        40,
        30_000,
        30_000,
        0x0018_0001,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    records.extend(std::iter::repeat_n(record(81, &bitmap), 5_000));
    // Dashes too small to count.
    records.push(record(95, &[1, 0, 0, 0, 0, 0x10001, 1, 0, 0, 0, 0]));
    records.push(record(37, &[1]));
    records.push(record(54, &[huge, huge]));
    // A record of no size ends the file.
    records.push(vec![0; 64]);
    play("made.emf", made_of(&records), (300., 200.)).unwrap();
    // It is over long before a reader gives up; in seconds even here.
    assert!(started.elapsed().as_secs() < 180, "{:?}", started.elapsed());

    // What is no metafile leaves a frame where it would be.
    assert!(play("no.emf", b"nothing".to_vec(), (40., 40.)).is_some());
}

#[test]
fn a_metafile_says_what_it_is_and_how_large() {
    let emf = Picture::from_bytes(read("chart.emf"), None).unwrap();
    assert_eq!(emf.format, PictureFormat::Emf);
    let (w, h) = emf.pixel_size().unwrap();
    // The frame its header gives: 87.5 by 65 millimetres.
    assert_eq!((w, h), (331, 246));
    let wmf = Picture::from_bytes(read("old.wmf"), None).unwrap();
    assert_eq!(wmf.format, PictureFormat::Wmf);
    assert_eq!(wmf.pixel_size(), Some((480, 360)));
}

fn part(package: &Path, name: &str) -> Vec<u8> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(package).unwrap()).unwrap();
    let mut bytes = Vec::new();
    zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}

/// How many images the printed sheet has.
fn images(book: &Book, sheet: SheetId) -> usize {
    let (_dir, to) = temp("pdf");
    zcel_io::export_pdf(book, sheet, &HeaderContext::default(), &to).unwrap();
    let pdf = std::fs::read(&to).unwrap();
    let mark = b"/Subtype /Image";
    pdf.windows(mark.len()).filter(|w| w == mark).count()
}

/// A file in a folder that is gone when the first of the two is dropped.
fn temp(extension: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(format!("embedded.{extension}"));
    (dir, file)
}

#[test]
fn an_embedded_object_shows_its_picture_and_is_kept() {
    let from = folder().join("embedded.xlsx");
    let loaded = zcel_io::load(&from).unwrap();
    // It is shown, so nothing says otherwise.
    assert_eq!(loaded.report.summary(), None);
    let mut book = loaded.book;
    let sheet = book.sheet_ids()[0];
    let object = book.drawings(sheet).next().unwrap().clone();
    let DrawingKind::Embedded(embedded) = &object.kind else {
        panic!("{:?}", object.kind);
    };
    let picture = embedded.picture.as_ref().unwrap();
    let kept = part(&from, "xl/media/image1.emf");
    assert_eq!(picture.bytes[..], kept);
    assert!(!object.hidden);
    let marks = book.drawing_marks(sheet, &object, (240., 180.), FontBook::system());
    let drawn = draw(&marks.unwrap(), 1., None, FontBook::system()).unwrap();
    let inked = drawn.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] > 200);
    assert!(inked.count() > 2000);

    // Printed too, and with it a metafile put in as a picture.
    let picture = Picture::from_bytes(read("old.wmf"), None).unwrap();
    let anchor = Anchor::TwoCell {
        from: Marker::new(1, 0, 20, 0),
        to: Marker::new(5, 0, 30, 0),
        follows: Follows::Move,
        size: None,
    };
    let one = images(&book, sheet);
    book.add_drawing(sheet, anchor, DrawingKind::picture(Arc::new(picture)), None);
    let two = images(&book, sheet);
    assert!(one >= 1 && two > one, "{one} {two}");

    let (_dir, to) = temp("xlsx");
    let source = std::fs::read(&from).unwrap();
    zcel_io::save_from(&book, sheet, &to, &source, SaveOptions::default()).unwrap();
    for name in [
        "xl/media/image1.emf",
        "xl/embeddings/oleObject1.bin",
        "xl/drawings/vmlDrawing1.vml",
    ] {
        assert_eq!(part(&to, name), part(&from, name), "{name}");
    }
    let sheet_xml = |p: &Path| {
        let xml = String::from_utf8(part(p, "xl/worksheets/sheet1.xml")).unwrap();
        xml[xml.find("<oleObjects").unwrap()..].to_owned()
    };
    assert_eq!(sheet_xml(&to), sheet_xml(&from));
    let again = zcel_io::load(&to).unwrap().book;
    let kinds: Vec<_> = again
        .drawings(again.sheet_ids()[0])
        .map(|d| d.kind.clone())
        .collect();
    let [DrawingKind::Embedded(a), DrawingKind::Picture(b)] = &kinds[..] else {
        panic!("{kinds:?}");
    };
    assert_eq!(a.picture.as_ref().unwrap().bytes[..], kept);
    assert_eq!(b.picture().unwrap().picture.bytes[..], read("old.wmf"));
}

#[test]
fn a_metafile_is_cropped_and_recoloured_as_an_image_is() {
    use zcel_io::shapes::{Recolor, ShapeEdit, edited};
    let mut book = zcel_core::Book::new();
    let sheet = book.first_sheet();
    let picture = Picture::from_bytes(read("fills.emf"), None).unwrap();
    let anchor = Anchor::OneCell {
        from: Marker::default(),
        size: (240 * 9525, 180 * 9525),
    };
    let kind = DrawingKind::picture(Arc::new(picture));
    let id = book.add_drawing(sheet, anchor, kind, None).unwrap();
    let plain = book.drawing(sheet, id).unwrap().clone();
    let seen = |drawing: &zcel_core::Drawing| {
        let marks = book.drawing_marks(sheet, drawing, (240., 180.), FontBook::system());
        draw(
            &marks.unwrap(),
            1.,
            Some([0., 0., 240., 180.]),
            FontBook::system(),
        )
        .unwrap()
        .rgba
    };
    let is_grey = |rgba: &[u8]| {
        let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
        let pixels = rgba.as_chunks::<4>().0;
        pixels.iter().all(|p| near(p[0], p[1]) && near(p[1], p[2]))
    };
    let whole = seen(&plain);
    assert!(!is_grey(&whole));
    let grey = edited(&plain, &[ShapeEdit::Recolor(Recolor::Grayscale)]).unwrap();
    assert!(is_grey(&seen(&grey)));
    let cropped = edited(&plain, &[ShapeEdit::Crop([0.5, 0., 0., 0.])]).unwrap();
    assert_ne!(seen(&cropped), whole);
}
