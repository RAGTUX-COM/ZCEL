//! A page as a printer gets it, held against the same page of the PDF as
//! Windows draws it: two ways from one layout to dots that share no code
//! past it. No printer is asked anything.
#![cfg(windows)]

use std::convert::Infallible;
use std::path::Path;

use image::RgbImage;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream};
use zcel_core::print::{Font, HeaderContext, Item, PageLayout, PrintWhat, Rect};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::mark::{Affine, Mark, Paint, Segment, Spread};
use zcel_io::raster::{Device, page_tiles};
use zcel_io::{FontBook, layout_job, write_pdf};

/// The dots to the inch the pages are drawn at.
const DOTS: u32 = 300;
/// They are compared as the mean of squares so many dots wide: a letter's
/// edge is soft on one side and hard on the other.
const SQUARE: u32 = 6;

/// Letters and borders, headers, charts, rules with bars and icons,
/// pictures.
const FILES: [&str; 5] = [
    "styles.xlsx",
    "print.xlsx",
    "charts.xlsx",
    "conditional.xlsx",
    "images.xlsx",
];

fn as_printed(page: &PageLayout) -> RgbImage {
    let dots = |points: f32| (points * DOTS as f32 / 72.).round() as u32;
    let device = Device {
        dots: (DOTS, DOTS),
        area: (dots(page.width), dots(page.height)),
        from: (0, 0),
        paper: (dots(page.width), dots(page.height)),
    };
    let mut paper = RgbImage::from_pixel(device.area.0, device.area.1, image::Rgb([255; 3]));
    let done: Result<(), Infallible> = page_tiles(page, &device, FontBook::system(), &mut |tile| {
        for y in 0..tile.height {
            for x in 0..tile.width {
                let [_, r, g, b] = tile.color(x, y).to_be_bytes();
                paper.put_pixel(tile.at.0 + x, tile.at.1 + y, image::Rgb([r, g, b]));
            }
        }
        Ok(())
    });
    done.unwrap();
    paper
}

/// The first page of a PDF as Windows draws it, `width` by `height`.
fn as_pdf(pdf: &[u8], (width, height): (u32, u32)) -> windows::core::Result<RgbImage> {
    let file = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&file)?;
    writer.WriteBytes(pdf)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    let page = PdfDocument::LoadFromStreamAsync(&file)?
        .join()?
        .GetPage(0)?;
    let options = PdfPageRenderOptions::new()?;
    options.SetDestinationWidth(width)?;
    options.SetDestinationHeight(height)?;
    let picture = InMemoryRandomAccessStream::new()?;
    page.RenderWithOptionsToStreamAsync(&picture, &options)?
        .join()?;
    let size = picture.Size()? as u32;
    let reader = DataReader::CreateDataReader(&picture.GetInputStreamAt(0)?)?;
    reader.LoadAsync(size)?.join()?;
    let mut bytes = vec![0; size as usize];
    reader.ReadBytes(&mut bytes)?;
    let drawn = image::load_from_memory(&bytes).unwrap().to_rgb8();
    // Windows makes it larger by the scale of the screen.
    let filter = image::imageops::FilterType::Triangle;
    Ok(image::imageops::resize(&drawn, width, height, filter))
}

/// The mean difference of two pages' squares, and the share of the squares
/// that differ by more than a quarter of the way from black to white.
fn apart(a: &RgbImage, b: &RgbImage) -> (f64, f64) {
    assert_eq!(a.dimensions(), b.dimensions());
    let (across, down) = (a.width() / SQUARE, a.height() / SQUARE);
    let mean = |image: &RgbImage, x: u32, y: u32| {
        let mut sum = [0_u32; 3];
        for dy in 0..SQUARE {
            for dx in 0..SQUARE {
                let dot = image.get_pixel(x * SQUARE + dx, y * SQUARE + dy);
                sum.iter_mut()
                    .zip(dot.0)
                    .for_each(|(s, v)| *s += u32::from(v));
            }
        }
        sum.map(|s| f64::from(s) / f64::from(SQUARE * SQUARE))
    };
    let (mut all, mut far) = (0., 0_u32);
    for y in 0..down {
        for x in 0..across {
            let (a, b) = (mean(a, x, y), mean(b, x, y));
            let most = a
                .iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0., f64::max);
            all += most;
            far += u32::from(most > 64.);
        }
    }
    let count = f64::from(across * down);
    (all / count, f64::from(far) / count)
}

/// The share of a page that has something on it, so that two white pages
/// are not taken for a match.
fn inked(page: &RgbImage) -> f64 {
    let ink = page.pixels().filter(|p| p.0 != [255; 3]).count();
    ink as f64 / f64::from(page.width() * page.height())
}

const PAPER: Rect = Rect {
    x: 0.,
    y: 0.,
    w: 612.,
    h: 792.,
};

/// Fails unless `page` comes out alike both ways. `ZCEL_PAGES_OUT` names a
/// folder to keep the two pictures in.
fn compare(name: &str, i: usize, page: &PageLayout) {
    let printed = as_printed(page);
    let pdf = write_pdf(std::slice::from_ref(page), FontBook::system(), "page");
    let pdf = as_pdf(&pdf, printed.dimensions()).unwrap();
    let (mean, far) = apart(&printed, &pdf);
    if let Some(out) = std::env::var_os("ZCEL_PAGES_OUT") {
        let out = Path::new(&out);
        printed
            .save(out.join(format!("{name}-{i}-printed.png")))
            .unwrap();
        pdf.save(out.join(format!("{name}-{i}-pdf.png"))).unwrap();
    }
    println!(
        "{name} page {i}: mean {mean:.2}, far {far:.5}, ink {:.3}",
        inked(&printed)
    );
    assert!(inked(&printed) > 0.0005, "{name} page {i} is empty");
    assert!(mean < 0.8 && far < 0.0005, "{name} page {i}: {mean}, {far}");
    // And the measure tells a page from one with nothing on it.
    let blank = RgbImage::from_pixel(pdf.width(), pdf.height(), image::Rgb([255; 3]));
    assert!(apart(&blank, &pdf).1 > 0.001, "{name} page {i} is not seen");
}

#[test]
fn a_printed_page_looks_as_the_pdfs_does() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/corpus");
    let print = |name: &str| {
        let book = zcel_io::load(&folder.join(name)).unwrap().book;
        let sheet = book.active_sheet().unwrap_or_else(|| book.first_sheet());
        let context = HeaderContext::now(book.sheet_name(sheet), None);
        let pages = layout_job(&book, sheet, PrintWhat::Sheet, &context);
        compare(name, 0, &pages[0]);
    };
    // The dots are many, and a test is built to be found fault in, not to
    // be fast.
    std::thread::scope(|threads| {
        for name in &FILES {
            threads.spawn(|| print(name));
        }
    });
}

/// Shapes that let through what is under them, turned letters and a
/// gradient, which the fixtures have few of.
#[test]
fn transparency_gradients_and_turned_letters_look_as_in_the_pdf() {
    let square = |paint: Paint| Mark::Fill {
        path: vec![
            Segment::Move((0., 0.)),
            Segment::Line((200., 0.)),
            Segment::Cubic((260., 60.), (260., 140.), (200., 200.)),
            Segment::Line((0., 200.)),
            Segment::Close,
        ],
        paint,
    };
    let drawn = |paint: Paint, x: f32, y: f32| Item::Drawn {
        marks: vec![square(paint)].into(),
        origin: (x, y),
        scale: 0.75,
        clip: Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 450.,
        },
    };
    let half = |rgb: u32| Rgba { rgb, alpha: 0.5 };
    let letters = |degrees: f32, x: f32, y: f32| Item::Turned {
        x,
        baseline: y,
        text: "Turned letters gjpq".into(),
        font: Font {
            family: "Arial".into(),
            size: 18.,
            bold: true,
            italic: false,
        },
        color: 0x20_4060,
        clip: PAPER,
        degrees,
        bounds: PAPER,
    };
    let page = PageLayout {
        width: 612.,
        height: 792.,
        scale: 1.,
        items: vec![
            drawn(Paint::Solid(Rgba::solid(0x00_70c0)), 50., 50.),
            drawn(Paint::Solid(half(0xff_0000)), 120., 120.),
            drawn(
                Paint::Gradient {
                    stops: vec![(0., half(0x00_8000)), (1., Rgba::solid(0xff_ff00))].into(),
                    spread: Spread::Linear {
                        start: 0.,
                        across: 1.,
                        down: 0.,
                    },
                    to_box: Affine::scale(1. / 245., 1. / 200.),
                },
                200.,
                250.,
            ),
            letters(45., 300., 700.),
            letters(90., 500., 600.),
            letters(0., 100., 740.),
        ],
        regions: Vec::new(),
    };
    compare("made", 0, &page);
}
