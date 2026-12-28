//! The pictures of headers and footers: read from a file Excel 365 made
//! (`fixtures/excel-oracle/header-pictures.xlsx`), laid out where its PDF
//! has them, and written.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zcel_core::print::{
    ApproxMeasure, HeaderContext, HeaderPicture, HeaderPictureColor, HeaderSlot, Item, layout_page,
    paginate,
};
use zcel_core::{Book, Picture, SheetId};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/excel-oracle")
        .join(name)
}

fn open(path: &Path) -> Book {
    zcel_io::load(path).unwrap().book
}

fn slot(id: &str) -> HeaderSlot {
    HeaderSlot::from_id(id).unwrap()
}

fn pictures(book: &Book, sheet: SheetId) -> &BTreeMap<HeaderSlot, HeaderPicture> {
    &book.page_setup(sheet).header_footer.pictures
}

fn ids(book: &Book, sheet: SheetId) -> Vec<String> {
    pictures(book, sheet).keys().map(|s| s.id()).collect()
}

/// Every part of the file at `path` but the properties a save stamps.
fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    (0..zip.len())
        .map(|i| {
            let mut file = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).unwrap();
            (file.name().unwrap().into_owned(), bytes)
        })
        .collect()
}

#[test]
fn excels_pictures_are_read_as_page_setup_says_them() {
    let book = open(&fixture("header-pictures.xlsx"));
    let sheets = book.sheet_ids();
    let six = ["LH", "CH", "RH", "LF", "CF", "RF"].map(str::to_owned);
    assert_eq!(ids(&book, sheets[0]), six);
    let first = &pictures(&book, sheets[0])[&slot("LH")];
    assert_eq!((first.width, first.height), (144., 72.));
    assert_eq!(first.natural_size(), (144., 72.));
    assert_eq!(first.name, "logo");
    assert!(first.keeps_shape);
    let third = pictures(&book, sheets[2]);
    let cropped = &third[&slot("LH")];
    assert_eq!((cropped.width, cropped.height), (120., 60.));
    let sixth = 10924. / 65536.;
    assert_eq!(cropped.crop, [sixth, sixth, 0., 0.]);
    let (w, h) = cropped.whole_size();
    assert!((w - 144.).abs() < 0.01 && (h - 72.).abs() < 0.01);
    let sized = &third[&slot("CH")];
    assert!((sized.width - 50.14).abs() < 0.01 && sized.height == 60.);
    assert!(!sized.keeps_shape);
    let colors = ["RH", "LF", "CF", "RF"].map(|id| {
        let p = &third[&slot(id)];
        let percent = |v: f64| (v * 100.).round();
        (p.color, percent(p.brightness), percent(p.contrast))
    });
    let expected = [
        (HeaderPictureColor::Grayscale, 50., 50.),
        (HeaderPictureColor::BlackAndWhite, 50., 50.),
        (HeaderPictureColor::Automatic, 85., 15.),
        (HeaderPictureColor::Automatic, 70., 30.),
    ];
    assert_eq!(colors, expected);
    assert_eq!(ids(&book, sheets[5]), ["LH", "CHFIRST", "RFEVEN"]);
    // At 144 dots per inch.
    assert_eq!(pictures(&book, sheets[5])[&slot("LH")].width, 96.);
    // One whose section does not show it is kept.
    assert_eq!(ids(&book, sheets[6]), ["CH", "RH"]);
}

/// The boxes of a page's header pictures in points, and its texts with
/// their baselines, on the scale the page prints at.
type Laid = (Vec<[f32; 4]>, Vec<(String, f32)>);

fn laid(book: &Book, sheet: usize, page: usize) -> Laid {
    let sheet = book.sheet_ids()[sheet];
    let setup = book.page_setup(sheet);
    let pages = paginate(book, sheet, setup);
    let context = HeaderContext::default();
    let layout = layout_page(book, sheet, setup, &pages, page, &ApproxMeasure, &context);
    let mut boxes = Vec::new();
    let mut texts = Vec::new();
    for item in &layout.items {
        match item {
            Item::Drawn {
                marks,
                origin,
                scale,
                ..
            } => {
                let [_, _, w, h] = zcel_core::shape::mark::bounds(marks).unwrap();
                let size = [w as f32 * scale, h as f32 * scale];
                // Under all else on the page.
                assert!(texts.is_empty());
                boxes.push([origin.0, origin.1, size[0], size[1]].map(|v| v.round()));
            }
            Item::Text { text, baseline, .. } => texts.push((text.clone(), *baseline)),
            _ => {}
        }
    }
    (boxes, texts)
}

/// Excel's PDF has them 0.3 inches from the paper's edges and in line with
/// the margins, standing on the line their text is on. (It draws them 1%
/// wider and 5% taller than `PageSetup` says they are; zcel does not.)
#[test]
fn they_are_laid_out_where_excel_prints_them() {
    let book = open(&fixture("header-pictures.xlsx"));
    // A4, with margins of 0.7 inches at the sides.
    let (width, height) = (595.3, 841.9);
    let (left, top) = (50., 22.);
    let right = |w: f32| (width - 50.4 - w).round();
    let middle = |w: f32| ((width - w) / 2.).round();
    let foot = |h: f32| (height - 21.6 - h).round();
    let (boxes, _) = laid(&book, 0, 0);
    let size = [144., 72.];
    let at = |x: f32, y: f32, [w, h]: [f32; 2]| [x, y, w, h];
    let expected = [
        at(left, top, size),
        at(middle(144.), top, size),
        at(right(144.), top, size),
        at(left, foot(72.), size),
        at(middle(144.), foot(72.), size),
        at(right(144.), foot(72.), size),
    ];
    assert_eq!(boxes, expected);
    // With text beside it, on the same baseline; the text of the next
    // line is under it, and that of the line before over it.
    let (boxes, texts) = laid(&book, 1, 0);
    let baseline = |name: &str| texts.iter().find(|t| t.0 == name).unwrap().1;
    assert_eq!(boxes[0][1..], [22., 144., 72.]);
    assert!(boxes[0][0] > left);
    assert!((baseline("Ab") - (21.6 + 72.)).abs() < 0.1);
    assert!(baseline("Below") > boxes[1][1] + 72.);
    assert!(baseline("Above") < boxes[2][1]);
    // Cropped and sized ones take the room they show at.
    let (boxes, _) = laid(&book, 2, 0);
    assert_eq!(boxes[0][2..], [120., 60.]);
    assert_eq!(boxes[1][2..], [50., 60.]);
    // Half as large on a page at half size, but where headers do not
    // scale with it.
    assert_eq!(laid(&book, 3, 0).0, [[left, top, 72., 36.]]);
    assert_eq!(laid(&book, 4, 0).0, [[left, top, 144., 72.]]);
    // The first page's own, the even page's and the odd page's.
    assert_eq!(laid(&book, 5, 0).0, [at(middle(144.), top, size)]);
    let even = at(right(144.), foot(72.), size);
    assert_eq!(laid(&book, 5, 1).0, [even]);
    assert_eq!(laid(&book, 5, 2).0, [[left, top, 96., 48.]]);
    // A code without a picture shows nothing, a second code no second one.
    assert_eq!(laid(&book, 6, 0).0, [at(right(144.), top, size)]);
}

#[test]
fn untouched_ones_stay_as_the_file_has_them() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("header-pictures.xlsx");
    let mut book = open(&source);
    let sheet = book.sheet_ids()[0];
    book.set_input(sheet, "B2".parse().unwrap(), "changed")
        .unwrap();
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheet, &out, Some(&source)).unwrap();
    let (before, after) = (parts(&source), parts(&out));
    for (name, bytes) in &before {
        if name.contains("vmlDrawing") || name.contains("media/") {
            assert_eq!(after.get(name), Some(bytes), "{name}");
        }
    }
}

#[test]
fn changed_added_and_removed_ones_are_saved() {
    let dir = tempfile::tempdir().unwrap();
    let source = fixture("header-pictures.xlsx");
    let mut book = open(&source);
    let sheets = book.sheet_ids();
    let dot = include_bytes!("../examples/data/dot.png").to_vec();
    let dot = Arc::new(Picture::from_bytes(dot, Some("png")).unwrap());
    let change = |book: &mut Book, sheet: usize, f: &dyn Fn(&mut zcel_core::print::PageSetup)| {
        let mut setup = book.page_setup(sheets[sheet]).clone();
        f(&mut setup);
        book.set_page_setup(sheets[sheet], setup);
    };
    // One of a sheet's changes, the others stay; another image comes in.
    change(&mut book, 2, &|setup| {
        let pictures = &mut setup.header_footer.pictures;
        let sized = pictures.get_mut(&slot("LH")).unwrap();
        (sized.width, sized.height) = (60., 30.);
        sized.crop = [0.25, 0., 0., 0.125];
        sized.brightness = 0.75;
        sized.contrast = 0.75;
        sized.keeps_shape = false;
        pictures.insert(
            slot("CF"),
            HeaderPicture::new(dot.clone(), "a \"dot\" & more".into()),
        );
    });
    // A sheet loses its only ones, and one loses its headers.
    change(&mut book, 3, &|setup| setup.header_footer.pictures.clear());
    change(&mut book, 4, &|setup| {
        setup.header_footer = Default::default()
    });
    let out = dir.path().join("out.xlsx");
    zcel_io::save_as(&book, sheets[0], &out, Some(&source)).unwrap();
    let again = open(&out);
    for (i, (&was, now)) in sheets.iter().zip(again.sheet_ids()).enumerate() {
        let wanted = match i {
            4 => BTreeMap::new(),
            _ => pictures(&book, was).clone(),
        };
        assert_eq!(pictures(&again, now), &wanted, "sheet {i}");
    }
    // Nothing is left of the drawings that went.
    let after = parts(&out);
    let drawings = after.keys().filter(|n| n.contains("/vmlDrawing"));
    assert_eq!(drawings.count(), 2 * 6);

    // A new book's: with a note beside it, and the same image twice.
    let mut book = Book::new();
    let sheet = book.first_sheet();
    let note = zcel_core::Note::new("A note", Some("Ada"));
    book.set_note(sheet, "B2".parse().unwrap(), Some(note));
    let mut setup = book.page_setup(sheet).clone();
    setup.header_footer.odd_header = "&L&G&R&G".to_owned();
    for id in ["LH", "RH"] {
        let picture = HeaderPicture::new(dot.clone(), "dot".into());
        setup.header_footer.pictures.insert(slot(id), picture);
    }
    book.set_page_setup(sheet, setup);
    let new = dir.path().join("new.xlsx");
    zcel_io::save_as(&book, sheet, &new, None).unwrap();
    let again = open(&new);
    let sheet_again = again.first_sheet();
    assert_eq!(pictures(&again, sheet_again), pictures(&book, sheet));
    let at = "B2".parse().unwrap();
    let text = again.note_at(sheet_again, at).map(|n| n.text.as_str());
    assert_eq!(text, Some("A note"));
    let images = parts(&new).into_keys().filter(|n| n.contains("media/"));
    assert_eq!(images.count(), 1);

    // For `tools/oracle/windows/open-check.ps1`.
    if let Some(keep) = std::env::var_os("ZCEL_KEEP_HEADER_PICTURES") {
        for file in [&out, &new] {
            let name = format!("header-pictures-{}", file.file_name().unwrap().display());
            std::fs::copy(file, Path::new(&keep).join(name)).unwrap();
        }
    }
}

/// A file has one set of pictures for a sheet, which every custom view of
/// it shows: a view made before a picture was put in does not take it away
/// or bring back the one that was there.
#[test]
fn a_custom_view_leaves_the_sheets_header_pictures() {
    let mut book = open(&fixture("header-pictures.xlsx"));
    let sheet = book.sheet_ids()[0];
    let was = pictures(&book, sheet).clone();
    book.add_custom_view("Before", true, true, Vec::new());
    let view = book.custom_views()[0].id.clone();
    let mut setup = book.page_setup(sheet).clone();
    let changed = setup.header_footer.pictures.get_mut(&slot("LH")).unwrap();
    changed.width = 33.;
    let changed = changed.clone();
    book.set_page_setup(sheet, setup);

    assert!(book.show_custom_view(&view));
    assert_eq!(pictures(&book, sheet)[&slot("LH")], changed);
    assert_eq!(pictures(&book, sheet)[&slot("RF")], was[&slot("RF")]);

    // One the sheet no longer has comes with the view that prints it.
    let mut setup = book.page_setup(sheet).clone();
    setup.header_footer = Default::default();
    book.set_page_setup(sheet, setup);
    assert!(book.show_custom_view(&view));
    assert_eq!(pictures(&book, sheet), &was);
}
