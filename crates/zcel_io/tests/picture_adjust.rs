//! What Excel makes of a picture's image (`picture-adjustments.xlsx`, made
//! by `tools/oracle/windows/make-adjustments.ps1`) against what zcel
//! makes of the same image, dot by dot, and that what zcel changes is
//! written the way Excel writes it.

use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use zcel_core::shape::adjust::PictureEffect;
use zcel_core::{Book, Drawing, Picture, SheetId};
use zcel_io::shapes::{self, ShapeEdit};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle/picture-adjustments.xlsx")
}

struct File {
    book: Book,
    bytes: Vec<u8>,
}

impl File {
    fn excels() -> Self {
        let bytes = std::fs::read(fixture()).unwrap();
        let book = zcel_io::load(&fixture()).unwrap().book;
        Self { book, bytes }
    }

    /// Saved over itself and read again.
    fn again(&self) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from.xlsx"), dir.path().join("to.xlsx"));
        std::fs::write(&from, &self.bytes).unwrap();
        zcel_io::save_as(&self.book, self.sheet(), &to, Some(&from)).unwrap();
        Self {
            book: zcel_io::load(&to).unwrap().book,
            bytes: std::fs::read(&to).unwrap(),
        }
    }

    fn sheet(&self) -> SheetId {
        self.book.first_sheet()
    }

    fn names(&self) -> Vec<String> {
        let all = self.book.drawings(self.sheet());
        all.map(|d| d.name.clone()).collect()
    }

    fn named(&self, name: &str) -> Drawing {
        let mut all = self.book.drawings(self.sheet());
        all.find(|d| d.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
            .clone()
    }

    fn with(&self, drawing: &Drawing, effects: &[PictureEffect]) -> Option<Drawing> {
        let package = Some(&self.bytes[..]);
        shapes::adjusting(&self.book, self.sheet(), drawing, package, effects)?.make()
    }

    fn part(&self, name: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(&self.bytes)).unwrap();
        let mut out = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
        out
    }

    fn media(&self) -> Vec<String> {
        let mut zip = zip::ZipArchive::new(Cursor::new(&self.bytes)).unwrap();
        (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().into_owned())
            .filter(|n| n.starts_with("xl/media/"))
            .collect()
    }
}

/// The effects a picture's name says it was given.
fn asked(name: &str) -> Vec<PictureEffect> {
    let one = |said: &str| {
        let mut words = said.split(' ');
        let kind = words.next().unwrap();
        let v: Vec<f64> = words.map(|w| w.parse().unwrap()).collect();
        let artistic = |name: &str, values: Vec<(String, i64)>| PictureEffect::Artistic {
            name: name.to_owned(),
            values,
        };
        match kind {
            "light" => PictureEffect::Light {
                bright: v[0],
                contrast: v[1],
            },
            "sharpen" => PictureEffect::Sharpen(v[0]),
            "saturation" => PictureEffect::Saturation(v[0]),
            "temperature" => PictureEffect::Temperature(v[0]),
            // Excel leaves out what is as it would be anyway.
            "blur" if v[0] == 10. => artistic("artisticBlur", Vec::new()),
            "blur" => artistic("artisticBlur", vec![("radius".to_owned(), v[0] as i64)]),
            "cutout" => artistic("artisticCutout", Vec::new()),
            "pencil" => artistic("artisticPencilGrayscale", Vec::new()),
            _ => panic!("{said}"),
        }
    };
    name.trim_start_matches("jpg ")
        .split(" + ")
        .map(one)
        .collect()
}

fn effects(drawing: &Drawing) -> &[PictureEffect] {
    &drawing.kind.object().unwrap().picture().unwrap().effects
}

fn image(drawing: &Drawing) -> &Picture {
    drawing.kind.image().unwrap()
}

fn dots(picture: &Picture) -> image::RgbaImage {
    image::load_from_memory(&picture.bytes)
        .unwrap()
        .into_rgba8()
}

/// Whether they show the same image, made the same way, whatever their
/// elements call it.
fn same(a: &Drawing, b: &Drawing) -> bool {
    image(a) == image(b) && effects(a) == effects(b)
}

/// How far the lights of two images are apart: on the whole, and at most
/// but for one in a thousand.
fn apart(a: &Picture, b: &Picture) -> (f64, u8) {
    let (a, b) = (dots(a), dots(b));
    assert_eq!(a.dimensions(), b.dimensions());
    let mut off: Vec<u8> = a
        .iter()
        .zip(b.iter())
        .map(|(a, b)| a.abs_diff(*b))
        .collect();
    off.sort_unstable();
    let sum: f64 = off.iter().map(|v| f64::from(*v)).sum();
    // The opacity, the same in both, is a quarter of what is compared.
    let whole = sum / (off.len() as f64 * 0.75);
    (whole, off[off.len() - 1 - off.len() / 1000])
}

/// Whether zcel makes all of a picture's effects itself.
fn is_made(name: &str) -> bool {
    !name.contains("cutout") && !name.contains("pencil")
}

#[test]
fn excels_effects_are_read() {
    let file = File::excels();
    for name in file.names() {
        let drawing = file.named(&name);
        let want = match name.starts_with("plain") {
            true => Vec::new(),
            false => asked(&name),
        };
        assert_eq!(effects(&drawing), want, "{name}");
        // What is shown is Excel's own image, with nothing done to it.
        assert!(drawing.kind.plain_picture().is_some(), "{name}");
    }
}

/// The lights zcel makes are within 0.7 of 255 of Excel's on the whole and
/// all but one in a thousand within 5.
#[test]
fn an_image_is_made_as_excel_makes_it() {
    let file = File::excels();
    let plain = file.named("plain");
    for name in file.names() {
        if name.contains("plain") || name.starts_with("jpg") || !is_made(&name) {
            continue;
        }
        let mine = file.with(&plain, &[]);
        assert!(mine.is_none(), "nothing asked is nothing changed");
        // One by one, for an order that is not the menus'.
        let mut made = image(&plain).clone();
        for effect in asked(&name) {
            let from = made.clone();
            made = zcel_io::raster::with_effects(&from, &[effect], &from).unwrap();
        }
        let (whole, most) = apart(&made, image(&file.named(&name)));
        println!("{name}: {whole:.2} on the whole, {most} at most");
        assert!(whole <= 0.7 && most <= 5, "{name}: {whole:.2}, {most}");
    }
}

/// Changed again, a picture of Excel's is made anew from the image Excel
/// kept, in JPEG XR, which has lost a little.
#[test]
fn a_change_starts_from_the_image_excel_kept() {
    let file = File::excels();
    let (dark, light) = (file.named("light -0.4 0"), file.named("light 0.4 0"));
    let made = file.with(&dark, &asked("light 0.4 0")).unwrap();
    let (whole, most) = apart(image(&made), image(&light));
    assert!(whole <= 2. && most <= 20, "{whole:.2}, {most}");
    assert_eq!(effects(&made), effects(&light));
    // Without any it is the image it was, and nothing else is kept.
    let none = file.with(&dark, &asked("light 0 0")).unwrap();
    let (whole, most) = apart(image(&none), image(&file.named("plain")));
    assert!(whole <= 1.5 && most <= 15, "{whole:.2}, {most}");
    let restored = shapes::restoring(&file.book, file.sheet(), &dark, Some(&file.bytes));
    assert!(same(&restored.unwrap().make().unwrap(), &none));
    assert_eq!(effects(&none), []);
    let plain = file.named("plain");
    let none = shapes::restoring(&file.book, file.sheet(), &plain, Some(&file.bytes));
    assert!(none.is_none());
}

/// The image a file keeps beside the one shown can be far larger than it:
/// what making the picture anew takes goes by the larger, so that the
/// window does not wait for it.
#[test]
fn the_work_goes_by_the_image_kept_when_that_is_larger() {
    use std::io::Write;
    let file = File::excels();
    let effects = asked("light 0.4 0");
    let dots = |file: &File| {
        let dark = file.named("light -0.4 0");
        let package = Some(&file.bytes[..]);
        shapes::adjusting(&file.book, file.sheet(), &dark, package, &effects).map(|a| a.dots())
    };
    assert_eq!(dots(&file), Some(160 * 120));

    // Excel's file, the images it kept now saying they are 3000 by 3000.
    let mut zip = zip::ZipArchive::new(Cursor::new(&file.bytes)).unwrap();
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for at in 0..zip.len() {
        let mut part = zip.by_index(at).unwrap();
        let name = part.name().unwrap().into_owned();
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        if name.ends_with(".wdp") {
            let head = bytes.windows(8).position(|w| w == b"WMPHOTO\0").unwrap();
            // Sizes of 16 bits, one less than they are.
            assert_eq!(bytes[head + 12..head + 16], [0, 159, 0, 119]);
            bytes[head + 12..head + 16].copy_from_slice(&[0x0b, 0xb7, 0x0b, 0xb7]);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        out.write_all(&bytes).unwrap();
    }
    let bytes = out.finish().unwrap().into_inner();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.xlsx");
    std::fs::write(&path, &bytes).unwrap();
    let book = zcel_io::load(&path).unwrap().book;
    assert_eq!(dots(&File { book, bytes }), Some(3000 * 3000));
}

/// What zcel changes is said in the file as Excel says it, with the image
/// that was beside the one that is; a second save changes nothing, and
/// what is no longer shown goes.
#[test]
fn a_changed_picture_is_written_as_excel_writes_it() {
    let mut file = File::excels();
    let sheet = file.sheet();
    let all = "sharpen 0.25 + temperature 5300 + saturation 0.66 + light 0.2 0.2";
    let excels = file.part("xl/drawings/drawing1.xml");
    let listed = |xml: &str, name: &str| {
        let from = xml.find(&format!("name=\"{name}\"")).unwrap();
        let from = from + xml[from..].find("<a14:imgEffect>").unwrap();
        let to = from + xml[from..].find("</a14:imgLayer>").unwrap();
        xml[from..to].to_owned()
    };
    for name in ["plain", "plain jpg"] {
        let mut mixed = asked(all);
        mixed.reverse();
        let made = file.with(&file.named(name), &mixed).unwrap();
        assert_eq!(effects(&made), asked(all), "in the menus' order");
        file.book.set_drawing(sheet, made);
    }
    let was = file.media().len();
    let first = file.again();
    let xml = first.part("xl/drawings/drawing1.xml");
    for name in ["plain", "plain jpg"] {
        assert_eq!(listed(&xml, name), listed(&excels, all));
        assert!(same(&first.named(name), &file.named(name)));
    }
    let rels = first.part("xl/drawings/_rels/drawing1.xml.rels");
    let hd = "http://schemas.microsoft.com/office/2007/relationships/hdphoto";
    let to = |target: &str| {
        let ends = format!("{target}\"");
        rels.split("<Relationship ")
            .any(|r| r.contains(hd) && r.contains(&ends))
    };
    assert!(to(".png") && to(".jpeg") || to(".jpg"), "{rels}");
    // The two images that were are kept, and two new ones shown.
    assert_eq!(first.media().len(), was + 2);
    let second = first.again();
    assert_eq!(second.part("xl/drawings/drawing1.xml"), xml);
    assert_eq!(second.media(), first.media());

    // Taken off again, nothing is left of it.
    let mut third = second;
    for name in ["plain", "plain jpg"] {
        let drawing = third.named(name);
        let back = shapes::restoring(&third.book, sheet, &drawing, Some(&third.bytes));
        let back = back.unwrap().make().unwrap();
        assert!(image(&back) == image(&File::excels().named(name)), "{name}");
        third.book.set_drawing(sheet, back);
    }
    let last = third.again();
    assert_eq!(last.media().len(), was);
    assert_eq!(effects(&last.named("plain")), []);
}

/// What was done to a picture goes with its copy, and what is done to how
/// it is drawn leaves its effects.
#[test]
fn effects_go_with_a_copy_and_stay_with_a_recolour() {
    let mut file = File::excels();
    let sheet = file.sheet();
    let name = "light 0.2 0.2 + saturation 2";
    let of = file.named(name);
    let mut copy = zcel_io::copied_drawing(&file.book, sheet, &of, Some(&file.bytes)).unwrap();
    copy.name = "copy".to_owned();
    let other = file.book.add_sheet(Some("Other"), None).unwrap();
    file.book.paste_drawing(other, copy);
    let grey = ShapeEdit::Recolor(shapes::Recolor::Grayscale);
    let recoloured = shapes::edited(&of, &[grey]).unwrap();
    file.book.set_drawing(sheet, recoloured);
    let back = file.again();
    let other = back.book.sheet_by_name("Other").unwrap();
    let copy = back.book.drawings(other).next().unwrap().clone();
    assert!(same(&copy, &of));
    let made = shapes::adjusting(
        &back.book,
        other,
        &copy,
        Some(&back.bytes),
        &asked("saturation 0"),
    );
    let made = made.unwrap().make().unwrap();
    assert_eq!(effects(&made), asked("light 0.2 0.2 + saturation 0"));
    let here = back.named(name);
    assert_eq!(effects(&here), asked(name));
    let fill = here.kind.object().unwrap().picture().unwrap();
    assert_eq!(fill.tones.len(), 1);
}

/// Pictures changed by zcel, for Excel to read back
/// (`tools/oracle/windows/check-adjustments.ps1`).
#[test]
#[ignore = "writes a file for Excel"]
fn write_adjustments_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let mut file = File::excels();
    let sheet = file.sheet();
    for name in file.names() {
        if name.starts_with("plain") {
            continue;
        }
        let was = match name.starts_with("jpg") {
            true => "plain jpg",
            false => "plain",
        };
        if let Some(mut made) = file.with(&file.named(was), &asked(&name)) {
            // An order that is not the menus' is not made this way. A name
            // that ended in a number would get another when pasted.
            if effects(&made) == asked(&name) {
                made.name = format!("made [{name}]");
                file.book.paste_drawing(sheet, made);
            }
        }
    }
    // One of Excel's own changed, and one with its effects taken off.
    let dark = file.named("light -0.4 0");
    for (name, to) in [("changed", "light 0.3 0"), ("none", "light 0 0")] {
        let mut made = file.with(&dark, &asked(to)).unwrap();
        made.name = format!("made [{name}]");
        file.book.paste_drawing(sheet, made);
    }
    std::fs::write(out.join("made-adjustments.xlsx"), file.again().bytes).unwrap();
}
