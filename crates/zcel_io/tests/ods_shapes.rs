//! Shapes, text boxes, connectors and pictures in OpenDocument
//! spreadsheets: those of Excel's files saved as .ods by zcel and by Excel
//! and read again, files written the way LibreOffice writes them, and
//! files made to ask for more than there is.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use zcel_core::shape::color::Rgba;
use zcel_core::shape::geometry::{Geometry, Outline, PathFill};
use zcel_core::shape::line::HeadKind;
use zcel_core::shape::mark::{Point, Segment, flatten};
use zcel_core::shape::text::{Bullet, TextAlign, TextAnchor, TextWay};
use zcel_core::shape::{Fill, GradientWay, Object, ObjectKind, Shape};
use zcel_core::{Anchor, Book, DrawingKind, Follows, Marker};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// The shapes and pictures of a book by their names.
fn objects(book: &Book) -> Vec<(String, bool, Arc<Object>)> {
    let sheets = book.sheet_ids();
    let all = sheets.iter().flat_map(|s| book.drawings(*s));
    all.filter_map(|d| match &d.kind {
        DrawingKind::Shape(object) | DrawingKind::Picture(object) => {
            Some((d.name.clone(), d.hidden, object.clone()))
        }
        _ => None,
    })
    .collect()
}

fn named<'a>(all: &'a [(String, bool, Arc<Object>)], name: &str) -> &'a Object {
    let found = all.iter().find(|(n, ..)| n == name);
    &found.unwrap_or_else(|| panic!("no {name}")).2
}

fn shape(object: &Object) -> &Shape {
    object.shape().unwrap()
}

/// How far any corner of one outline is from the lines of the other, as a
/// share of the shape's size.
fn apart(a: &Outline, b: &Outline, w: f64, h: f64) -> f64 {
    let lines = |outline: &Outline| -> Vec<Vec<Point>> {
        let paths = outline.paths.iter().flat_map(|p| flatten(&p.segments));
        paths
            .map(|(mut points, closed)| {
                if closed {
                    points.push(points[0]);
                }
                points.iter().map(|(x, y)| (x / w, y / h)).collect()
            })
            .collect()
    };
    let (a, b) = (lines(a), lines(b));
    let near = |p: Point, lines: &[Vec<Point>]| {
        let mut least = f64::MAX;
        for (q, r) in lines.iter().flat_map(|l| l.iter().zip(l.iter().skip(1))) {
            let (dx, dy) = (r.0 - q.0, r.1 - q.1);
            let long = dx * dx + dy * dy;
            let along = ((p.0 - q.0) * dx + (p.1 - q.1) * dy) / long.max(1e-12);
            let along = along.clamp(0., 1.);
            least = least.min((q.0 + dx * along - p.0).hypot(q.1 + dy * along - p.1));
        }
        least
    };
    let far = |a: &[Vec<Point>], b: &[Vec<Point>]| {
        a.iter().flatten().map(|p| near(*p, b)).fold(0., f64::max)
    };
    far(&a, &b).max(far(&b, &a))
}

/// The colours of a fill as they are shown, with their places.
fn colors(fill: &Fill, theme: &[u32]) -> Vec<(i64, Rgba)> {
    match fill {
        Fill::Solid(color) => vec![(0, color.resolve(theme, Rgba::BLACK))],
        Fill::Gradient(gradient) => gradient
            .stops
            .iter()
            .map(|(at, c)| ((at * 1000.).round() as i64, c.resolve(theme, Rgba::BLACK)))
            .collect(),
        _ => Vec::new(),
    }
}

fn alike(a: &[(i64, Rgba)], b: &[(i64, Rgba)]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|((x, c), (y, d))| x == y && c.rgb == d.rgb && (c.alpha - d.alpha).abs() < 0.006)
}

/// What is not the same of two objects, in words. `strict` is for what
/// zcel wrote; Excel writes some shapes another way.
fn differences(a: &Object, b: &Object, theme: &[u32], strict: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut check = |same: bool, what: &str| {
        if !same {
            out.push(format!("{}: {what}", a.name));
        }
    };
    check(a.description == b.description, "description");
    let (p, q) = (&a.place, &b.place);
    let (ObjectKind::Shape(x), ObjectKind::Shape(y)) = (&a.kind, &b.kind) else {
        let kinds = (&a.kind, &b.kind);
        let count = |kind: &ObjectKind| match kind {
            ObjectKind::Group { members, .. } => members.len(),
            _ => 0,
        };
        check(count(kinds.0) == count(kinds.1), "members");
        return out;
    };
    check((p.turn - q.turn).abs() < 0.001, "turn");
    check((p.flip_h, p.flip_v) == (q.flip_h, q.flip_v), "flips");
    let (w, h) = (q.w.max(1.), q.h.max(1.));
    let outlines = (x.geometry.outline(w, h), y.geometry.outline(w, h));
    if !x.is_picture {
        let far = apart(&outlines.0, &outlines.1, w, h);
        check(far < 0.012, "outline");
        if strict {
            check(outlines.0.sites.len() == outlines.1.sites.len(), "sites");
        }
    }
    check(x.is_text_box == y.is_text_box || !strict, "text box");
    if let (Some(f), Some(g)) = (&x.fill, &y.fill)
        && !matches!(f, Fill::Pattern { .. })
    {
        check(
            std::mem::discriminant(f) == std::mem::discriminant(g),
            "kind of fill",
        );
        if strict || matches!(f, Fill::Solid(_)) {
            check(alike(&colors(f, theme), &colors(g, theme)), "colours");
        }
    }
    if let (Some(Fill::Solid(_)), Some(Fill::Solid(_))) = (&x.line.fill, &y.line.fill)
        && let (Some(f), Some(g)) = (&x.line.fill, &y.line.fill)
    {
        check(alike(&colors(f, theme), &colors(g, theme)), "line");
        if let (Some(v), Some(w)) = (x.line.width, y.line.width) {
            check((v - w).abs() < 10., "width of line");
        }
    }
    check(x.line.start.is_some() == y.line.start.is_some(), "start");
    check(x.line.end.is_some() == y.line.end.is_some(), "end");
    if strict {
        check(
            (x.line.start, x.line.end) == (y.line.start, y.line.end),
            "heads",
        );
    }
    let plain = |s: &Shape| s.text.as_ref().map(|t| t.plain()).unwrap_or_default();
    check(plain(x) == plain(y), "text");
    if let (Some(s), Some(t)) = (&x.text, &y.text)
        && !plain(x).is_empty()
    {
        check(s.anchor == t.anchor, "place of text");
        check(s.way == t.way || !strict && t.way == TextWay::Across, "way");
        let near = |(a, b): (&i64, &i64)| (a - b).abs() < 10;
        check(s.insets.iter().zip(&t.insets).all(near), "insets");
        for (s, t) in s.paragraphs.iter().zip(&t.paragraphs) {
            check(s.align == t.align, "alignment");
            check((s.left - t.left).abs() < 10, "indent");
            check((s.first - t.first).abs() < 10, "first line");
            check(s.bullet == t.bullet, "bullets");
            for (s, t) in s.runs.iter().zip(&t.runs) {
                let of = |r: &zcel_core::shape::text::TextRun| {
                    (r.text.clone(), r.look.size, r.look.bold, r.look.italic)
                };
                check(of(s) == of(t), "run");
            }
        }
    }
    if let (Some(Fill::Picture(s)), Some(Fill::Picture(t))) = (&x.fill, &y.fill) {
        let near = |(a, b): (&f64, &f64)| (a - b).abs() < 0.001;
        check(s.crop.iter().zip(&t.crop).all(near), "crop");
        check((s.alpha - t.alpha).abs() < 0.006, "opacity");
    }
    out
}

fn compared(from: &Path, to: &Path, strict: bool) -> Vec<String> {
    let (from, to) = (zcel_io::load(from).unwrap(), zcel_io::load(to).unwrap());
    let theme = from.book.theme_colors();
    let (a, b) = (objects(&from.book), objects(&to.book));
    let mut out = Vec::new();
    for (name, hidden, object) in &a {
        match b.iter().find(|(n, ..)| n == name) {
            Some((_, shut, again)) => {
                if hidden != shut {
                    out.push(format!("{name}: hidden"));
                }
                out.extend(differences(object, again, &theme, strict));
            }
            None => out.push(format!("{name}: gone")),
        }
    }
    out
}

fn as_ods(name: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.ods");
    let source = fixture(name);
    let book = zcel_io::load(&source).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let sheet = book.first_sheet();
    let made = zcel_io::prepare_with(&book, sheet, &path, Some(&source), options);
    made.unwrap().write(&path).unwrap();
    (dir, path)
}

/// Every kind of shape, fill, line and text Excel has, saved by zcel.
#[test]
fn shapes_come_back() {
    let name = "excel-oracle/shapes.xlsx";
    let (_dir, path) = as_ods(name);
    let said = compared(&fixture(name), &path, true);
    assert_eq!(said, [""; 0], "{}", said.join("\n"));
}

/// Those on the sheets and the one behind the cells of a sheet, which
/// Excel writes too but does not read again.
#[test]
fn pictures_come_back() {
    let name = "excel-oracle/pictures.xlsx";
    let (_dir, path) = as_ods(name);
    let said = compared(&fixture(name), &path, true);
    assert_eq!(said, [""; 0], "{}", said.join("\n"));
    let shown = |path: &Path| {
        let book = zcel_io::load(path).unwrap().book;
        let sheets = book.sheet_ids();
        let all = sheets.iter().map(|s| book.background(*s).cloned());
        all.collect::<Vec<_>>()
    };
    let backgrounds = shown(&fixture(name));
    assert!(backgrounds.iter().any(Option::is_some));
    assert_eq!(shown(&path), backgrounds);
    assert_eq!(shown(&fixture("twins/pictures.ods")), backgrounds);
}

/// The same shapes saved by Excel, which writes each as formulas. Those of
/// a smiley, a striped arrow, clouds, round callouts and the sign of a
/// division are of older versions and draw them a little another way.
#[test]
fn excels_own_shapes_are_read() {
    let said = compared(
        &fixture("excel-oracle/shapes.xlsx"),
        &fixture("twins/shapes.ods"),
        false,
    );
    let older = ["T17", "T49", "T106", "T108", "T137", "T166", "in 106"];
    let older = older.map(|name| format!("{name}: outline"));
    assert_eq!(said, older, "{}", said.join("\n"));
}

/// But for a picture that was a link to a file.
#[test]
fn excels_own_pictures_are_read() {
    let said = compared(
        &fixture("excel-oracle/pictures.xlsx"),
        &fixture("twins/pictures.ods"),
        false,
    );
    assert_eq!(said, ["linked and kept: gone"], "{}", said.join("\n"));
}

const SPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:drawooo="http://openoffice.org/2010/draw" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0""#;

/// A book of one sheet with `drawings` in its cell B2, and what was said on
/// opening it.
fn load(styles: &str, automatic: &str, drawings: &str) -> (Book, String) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("made.ods");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    let mut put = |name: &str, data: &[u8]| {
        out.start_file(name, options).unwrap();
        out.write_all(data).unwrap();
    };
    put(
        "mimetype",
        b"application/vnd.oasis.opendocument.spreadsheet",
    );
    put(
        "styles.xml",
        format!("<office:document-styles {SPACES}><office:styles>{styles}</office:styles></office:document-styles>").as_bytes(),
    );
    put(
        "content.xml",
        format!(
            r#"<office:document-content {SPACES}><office:automatic-styles>{automatic}</office:automatic-styles><office:body><office:spreadsheet><table:table table:name="S"><table:table-row/><table:table-row><table:table-cell/><table:table-cell>{drawings}</table:table-cell></table:table-row></table:table></office:spreadsheet></office:body></office:document-content>"#
        )
        .as_bytes(),
    );
    out.finish().unwrap();
    let loaded = zcel_io::load(&path).unwrap();
    let said = loaded.report.summary().unwrap_or_default();
    (loaded.book, said)
}

fn graphic(name: &str, properties: &str) -> String {
    format!(
        r#"<style:style style:name="{name}" style:family="graphic" style:parent-style-name="standard"><style:graphic-properties {properties}/></style:style>"#
    )
}

const BOX: &str = r#"svg:x="1in" svg:y="0.5in" svg:width="2in" svg:height="1in""#;
const RECT: &str = r#"<draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:type="rectangle" draw:enhanced-path="M 0 0 L 21600 0 21600 21600 0 21600 0 0 Z N"/>"#;

#[test]
fn shapes_written_as_libreoffice_does_are_read() {
    let styles = r##"<draw:gradient draw:name="g" draw:display-name="G" draw:style="linear" draw:start-color="#ff0000" draw:end-color="#0000ff" draw:start-intensity="100%" draw:end-intensity="100%" draw:angle="0deg" draw:border="0%"><loext:gradient-stop svg:offset="0" loext:color-type="rgb" loext:color-value="#ff0000"/><loext:gradient-stop svg:offset="0.3" loext:color-type="rgb" loext:color-value="#00ff00"/><loext:gradient-stop svg:offset="1" loext:color-type="rgb" loext:color-value="#0000ff"/></draw:gradient><draw:marker draw:name="Arrow" svg:viewBox="0 0 20 30" svg:d="M10 0l-10 30h20z"/><draw:marker draw:name="Circle" svg:viewBox="0 0 20 20" svg:d="M10 0z"/><style:default-style style:family="graphic"><style:graphic-properties svg:stroke-color="#3465a4" draw:fill-color="#729fcf"/><style:text-properties fo:font-size="12pt"/></style:default-style><style:style style:name="standard" style:family="graphic"><style:graphic-properties svg:stroke-width="0.02in" draw:stroke="solid" draw:fill="solid" fo:padding="0.05in"/></style:style>"##;
    let automatic = [
        graphic("plain", r#"draw:textarea-vertical-align="middle""#),
        graphic("fading", r#"draw:fill="gradient" draw:fill-gradient-name="g""#),
        graphic(
            "arrow",
            r#"draw:marker-start="Arrow" draw:marker-start-width="0.12in" draw:marker-end="Circle" draw:marker-end-width="0.06in""#,
        ),
        r##"<style:style style:name="P1" style:family="paragraph"><style:paragraph-properties fo:text-align="center" fo:margin-left="0.5in"/><style:text-properties fo:color="#ff0000"/></style:style><style:style style:name="T1" style:family="text"><style:text-properties fo:font-weight="bold" fo:font-size="24pt"/></style:style><text:list-style style:name="L1"><text:list-level-style-bullet text:level="1" text:bullet-char="•"><style:list-level-properties text:space-before="0.1in" text:min-label-width="0.2in"/></text:list-level-style-bullet></text:list-style>"##.to_owned(),
    ]
    .concat();
    let drawings = [
        format!(r#"<draw:custom-shape draw:name="words" draw:id="a" draw:style-name="plain" draw:text-style-name="P1" {BOX}><svg:title>A title</svg:title><text:p text:style-name="P1">a <text:s text:c="2"/>b<text:span text:style-name="T1">c</text:span></text:p><text:list text:style-name="L1"><text:list-item><text:p>one</text:p></text:list-item></text:list>{RECT}</draw:custom-shape>"#),
        format!(r#"<draw:custom-shape draw:name="round" draw:id="b" draw:style-name="fading" {BOX}><draw:enhanced-geometry svg:viewBox="0 0 21600 21600" draw:path-stretchpoint-x="10800" draw:path-stretchpoint-y="10800" draw:text-areas="?f3 ?f4 ?f5 ?f6" draw:type="round-rectangle" draw:modifiers="3600" draw:enhanced-path="M ?f7 0 X 0 ?f8 L 0 ?f9 Y ?f7 21600 L ?f10 21600 X 21600 ?f9 L 21600 ?f8 Y ?f10 0 Z N"><draw:equation draw:name="f0" draw:formula="45"/><draw:equation draw:name="f1" draw:formula="$0 *sin(?f0 *(pi/180))"/><draw:equation draw:name="f2" draw:formula="?f1 *3163/7636"/><draw:equation draw:name="f3" draw:formula="left+?f2 "/><draw:equation draw:name="f4" draw:formula="top+?f2 "/><draw:equation draw:name="f5" draw:formula="right-?f2 "/><draw:equation draw:name="f6" draw:formula="bottom-?f2 "/><draw:equation draw:name="f7" draw:formula="left+$0 "/><draw:equation draw:name="f8" draw:formula="top+$0 "/><draw:equation draw:name="f9" draw:formula="bottom-$0 "/><draw:equation draw:name="f10" draw:formula="right-$0 "/></draw:enhanced-geometry></draw:custom-shape>"#),
        format!(r#"<draw:custom-shape draw:name="star" draw:style-name="plain" {BOX}><draw:enhanced-geometry draw:mirror-horizontal="true" svg:viewBox="0 0 10 10" draw:type="ooxml-star5" draw:modifiers="30000 105146 110557" draw:enhanced-path="M 0 0 L 10 10 N"/></draw:custom-shape>"#),
        r#"<draw:custom-shape draw:name="turned" draw:style-name="plain" svg:width="2in" svg:height="1in" draw:transform="rotate (-1.5707963267949) translate (2in 0.5in)"><draw:enhanced-geometry draw:type="ellipse" svg:viewBox="0 0 21600 21600" draw:enhanced-path="U 10800 10800 10800 10800 0 360 Z N"/></draw:custom-shape>"#.to_owned(),
        r#"<draw:line draw:name="line" draw:style-name="arrow" svg:x1="1in" svg:y1="2in" svg:x2="3in" svg:y2="1in"/>"#.to_owned(),
        r##"<draw:connector draw:name="join" draw:style-name="arrow" svg:x1="1in" svg:y1="2in" svg:x2="3in" svg:y2="1in" draw:start-shape="a" draw:start-glue-point="1" draw:end-shape="gone" draw:end-glue-point="2" svg:d="M0 2540h1270v-2540h3810" svg:viewBox="0 0 5081 2541"/>"##.to_owned(),
        format!(r#"<draw:g draw:name="group"><draw:rect draw:name="first" draw:style-name="plain" {BOX}/><draw:g><draw:polygon draw:name="second" draw:style-name="plain" {BOX} svg:viewBox="0 0 200 100" draw:points="0,0 200,0 100,100"/></draw:g></draw:g>"#),
        format!(r#"<draw:frame draw:name="box" draw:style-name="plain" {BOX} draw:display="none"><draw:text-box><text:p>in a box</text:p></draw:text-box></draw:frame>"#),
    ]
    .concat();
    let (book, said) = load(styles, &automatic, &drawings);
    assert_eq!(said, "");
    let all = objects(&book);
    assert_eq!(all.len(), 8);
    let theme = book.theme_colors();

    let words = named(&all, "words");
    let first = book.drawings(book.first_sheet()).next().unwrap();
    assert_eq!(first.description.as_deref(), Some("A title"));
    assert_eq!(shape(words).geometry, Geometry::preset("rect"));
    let fill = colors(shape(words).fill.as_ref().unwrap(), &theme);
    assert_eq!(fill, [(0, Rgba::solid(0x0072_9FCF))]);
    let text = shape(words).text.as_ref().unwrap();
    assert_eq!(text.plain(), "a   bc\none");
    assert_eq!(text.anchor, TextAnchor::Middle);
    assert_eq!(text.insets, [45_720; 4]);
    let [first, item] = &text.paragraphs[..] else {
        panic!("{:?}", text.paragraphs)
    };
    assert_eq!((first.align, first.left), (TextAlign::Center, 457_200));
    let looks: Vec<_> = first
        .runs
        .iter()
        .map(|r| (r.look.size, r.look.bold))
        .collect();
    assert_eq!(looks, [(12., false), (24., true)]);
    let red = first.runs[1].look.color.as_ref().unwrap();
    assert_eq!(red.resolve(&theme, Rgba::BLACK), Rgba::solid(0x00FF_0000));
    assert_eq!(item.bullet, Some(Bullet::Char("•".into())));

    let round = shape(named(&all, "round"));
    let (w, h) = (200., 100.);
    let as_excels = Geometry::Preset {
        name: "roundRect".into(),
        adjusts: vec![("adj".into(), 100_000. / 6.)],
    };
    let far = apart(
        &round.geometry.outline(w, h),
        &as_excels.outline(w, h),
        w,
        h,
    );
    assert!(far < 0.005, "{far}");
    let Some(Fill::Gradient(gradient)) = &round.fill else {
        panic!("{:?}", round.fill)
    };
    assert!(matches!(gradient.way, GradientWay::Linear { angle, .. } if angle == 90.));
    let places: Vec<f64> = gradient.stops.iter().map(|(at, _)| *at).collect();
    assert_eq!(places, [0., 0.3, 1.]);

    let star = named(&all, "star");
    assert!(star.place.flip_h && !star.place.flip_v);
    let as_excels = Geometry::Preset {
        name: "star5".into(),
        adjusts: vec![("adj".into(), 30_000.)],
    };
    assert_eq!(shape(star).geometry, as_excels);

    // Turned about its corner a quarter clockwise, it is as high as it was
    // wide, left of the corner.
    let turned = book
        .drawings(book.first_sheet())
        .find(|d| d.name == "turned");
    let Anchor::OneCell { from, size } = &turned.unwrap().anchor else {
        panic!()
    };
    assert_eq!(*size, (914_400, 1_828_800));
    assert_eq!((from.col, from.row), (1, 1));
    assert_eq!((from.col_off, from.row_off), (914_400, 457_200));
    assert_eq!(named(&all, "turned").place.turn, 90.);

    let line = named(&all, "line");
    assert!(line.place.flip_v && !line.place.flip_h);
    let kinds = |s: &Shape| (s.line.start.map(|h| h.kind), s.line.end.map(|h| h.kind));
    let expected = (Some(HeadKind::Triangle), Some(HeadKind::Oval));
    assert_eq!(kinds(shape(line)), expected);

    let join = named(&all, "join");
    let as_excels = Geometry::Preset {
        name: "bentConnector3".into(),
        adjusts: vec![("adj1".into(), 25_000.)],
    };
    assert_eq!(shape(join).geometry, as_excels);
    let source = book.drawings(book.first_sheet()).find(|d| d.name == "join");
    let source = &source.unwrap().source.as_ref().unwrap().0;
    // The right side, and nothing for a shape that is not there.
    assert!(source.contains(r#"<a:stCxn id="2" idx="3"/>"#), "{source}");
    assert!(!source.contains("endCxn"), "{source}");

    let ObjectKind::Group { members, .. } = &named(&all, "group").kind else {
        panic!()
    };
    assert_eq!(members[0].name, "first");
    let ObjectKind::Group { members, .. } = &members[1].kind else {
        panic!()
    };
    let far = apart(
        &shape(&members[0]).geometry.outline(w, h),
        &Geometry::preset("flowChartMerge").outline(w, h),
        w,
        h,
    );
    assert!(far < 0.001, "{far}");

    let hidden: Vec<_> = all.iter().filter(|(_, hidden, _)| *hidden).collect();
    assert_eq!(hidden.len(), 1);
    assert!(shape(&hidden[0].2).is_text_box);
}

/// What shapes have here and not in a file Excel reads is named.
#[test]
fn what_is_lost_of_shapes_is_said() {
    const DETAILS: &str = "3-D looks and other details";
    let styled = |text: &str| {
        format!(r#"<draw:rect draw:style-name="S" {BOX}><text:p>{text}</text:p></draw:rect>"#)
    };
    let geometry = |more: &str| {
        format!(
            r#"<draw:custom-shape {BOX}><draw:enhanced-geometry draw:enhanced-path="M 0 0 L 9 9 N" {more}</draw:custom-shape>"#
        )
    };
    let mut silent = Vec::new();
    for (properties, text) in [
        (r#"loext:reflection="true""#, ""),
        (r#"draw:opacity-name="fades""#, ""),
        (r#"draw:gamma="150%""#, ""),
        (r#"draw:color-inversion="true""#, ""),
        (r#"draw:fit-to-size="true""#, ""),
        ("", r##"fo:background-color="#ffff00""##),
        ("", r#"style:text-outline="true""#),
        ("", r#"fo:text-shadow="1pt 1pt""#),
    ] {
        let style = format!(
            r#"<style:style style:name="S" style:family="graphic"><style:graphic-properties {properties}/><style:text-properties {text}/></style:style>"#
        );
        let (_, said) = load("", &style, &styled("a"));
        if !said.contains(DETAILS) {
            silent.push(format!("{properties}{text} in {said}"));
        }
    }
    for (kind, node) in [
        (
            "hatch",
            r##"<draw:hatch draw:name="f" draw:style="single" draw:color="#ff0000" draw:distance="0.1in" draw:rotation="300"/>"##,
        ),
        (
            "gradient",
            r##"<draw:gradient draw:name="f" draw:style="ellipsoid" draw:start-color="#ff0000" draw:end-color="#0000ff"/>"##,
        ),
        (
            "gradient",
            r##"<draw:gradient draw:name="f" draw:style="square" draw:start-color="#ff0000" draw:end-color="#0000ff"/>"##,
        ),
    ] {
        let style = format!(
            r#"<style:style style:name="S" style:family="graphic"><style:graphic-properties draw:fill="{kind}" draw:fill-{kind}-name="f"/></style:style>"#
        );
        let (_, said) = load(node, &style, &styled("a"));
        if !said.contains("The exact hatching and gradients of some shapes") {
            silent.push(format!("{node} in {said}"));
        }
    }
    for (drawing, what) in [
        (geometry(r#"draw:extrusion="true"/>"#), DETAILS),
        (geometry(r#"draw:text-path="true"/>"#), DETAILS),
        (
            r#"<draw:rect svg:width="2in" svg:height="1in" draw:transform="skewX(0.5) translate(1in 1in)"/>"#.into(),
            DETAILS,
        ),
        (
            format!(r#"<draw:rect {BOX} table:table-background="true"/>"#),
            "That some shapes are behind the cells",
        ),
        (
            format!(r#"<draw:rect {BOX} drawooo:display="printer"/>"#),
            "Which shapes are only printed",
        ),
        (
            format!(r#"<draw:g><draw:rect {BOX} draw:display="screen"/></draw:g>"#),
            "Which shapes are only printed",
        ),
        (
            format!(r#"<draw:rect {BOX}><office:event-listeners><script:event-listener/></office:event-listeners></draw:rect>"#),
            "Macros",
        ),
        (
            r#"<draw:measure svg:x2="1in"><text:p><text:measure text:kind="value">1</text:measure></text:p></draw:measure>"#.into(),
            "The text of lines",
        ),
        (
            format!(r#"<draw:frame {BOX}><draw:text-box><table:table><table:table-row><table:table-cell><text:p>x</text:p></table:table-cell></table:table-row></table:table></draw:text-box></draw:frame>"#),
            "Some text of shapes",
        ),
        (
            format!(r#"<draw:frame {BOX}><draw:image xlink:href="gone.png"><text:p>on it</text:p></draw:image></draw:frame>"#),
            "Some text of shapes",
        ),
        (
            geometry(&format!("><draw:equation draw:name=\"a\"/></draw:enhanced-geometry><draw:enhanced-geometry draw:enhanced-path=\"{}\"/>", ""))
                .replace("M 0 0 L 9 9 N", &"U 1 1 1 1 0 360 ".repeat(200_000)),
            "The outlines of some shapes",
        ),
        (
            format!(r#"<draw:polyline {BOX} draw:points="{}"/>"#, "1,1 ".repeat(900_000)),
            "The outlines of some shapes",
        ),
        (
            format!(r#"<draw:a xlink:href="http://a.b"><draw:rect {BOX}/></draw:a>"#),
            "Links of shapes",
        ),
        (
            format!(r#"<draw:frame {BOX}><draw:image xlink:href="gone.png"/></draw:frame>"#),
            "Some pictures",
        ),
        (
            format!(
                r#"<draw:custom-shape {BOX}><draw:enhanced-geometry draw:type="smiley"/></draw:custom-shape>"#
            ),
            "The outlines of some shapes",
        ),
        ("<draw:control/>".into(), "Form controls"),
        (
            r#"<draw:line svg:x2="1in"><text:p>on it</text:p></draw:line>"#.into(),
            "The text of lines",
        ),
    ] {
        let (_, said) = load("", "", &drawing);
        if !said.contains(what) {
            silent.push(format!("{what} in {said}"));
        }
    }
    assert!(silent.is_empty(), "{}", silent.join("\n"));
}

/// What LibreOffice says in words of its own, which OpenDocument has not
/// or not yet.
#[test]
fn what_only_libreoffice_says_is_read() {
    let automatic = [
        graphic(
            "glowing",
            r##"loext:glow-radius="0.1in" loext:glow-color="#00ff00" loext:glow-transparency="40%""##,
        ),
        graphic("soft", r#"loext:softedge-radius="0.05in""#),
        r#"<style:style style:name="P" style:family="paragraph"><style:paragraph-properties style:writing-mode="rl-tb"/><style:text-properties style:text-underline-style="wave" style:text-underline-type="single"/></style:style>"#.to_owned(),
    ]
    .concat();
    let upright = r#"svg:width="2in" svg:height="1in" draw:transform="rotate (-1.5707963267949) translate (2in 0.5in)""#;
    let to = r#"table:end-cell-address="S.D9" table:end-x="0.1in" table:end-y="0.05in""#;
    let drawings = [
        format!(r#"<draw:rect draw:name="sizes" {BOX} {to}/>"#),
        format!(r#"<draw:rect draw:name="upright" {upright} {to}/>"#),
        format!(r#"<draw:g draw:name="group" {to}><draw:rect {BOX}/></draw:g>"#),
        format!(r#"<draw:rect draw:name="unseen" {BOX} drawooo:display="none"/>"#),
        format!(r#"<draw:rect draw:name="on screen" {BOX} drawooo:display="screen"/>"#),
        format!(r#"<draw:rect draw:name="told" {BOX}><svg:title>T</svg:title><svg:desc>D</svg:desc></draw:rect>"#),
        format!(r#"<draw:rect draw:name="decorative" {BOX} loext:decorative="true"/>"#),
        format!(r#"<draw:rect draw:name="glowing" {BOX} draw:style-name="glowing"/>"#),
        format!(r#"<draw:rect draw:name="soft" {BOX} draw:style-name="soft"/>"#),
        format!(r#"<draw:rect draw:name="text" {BOX}><text:p text:style-name="P">a</text:p></draw:rect>"#),
        format!(r#"<draw:custom-shape draw:name="arc" {BOX}><draw:enhanced-geometry svg:viewBox="0 0 200 100" draw:type="ooxml-non-primitive" draw:enhanced-path="M 0 50 N" drawooo:enhanced-path="H M 0 50 G 100 50 180 90 N"/></draw:custom-shape>"#),
        format!(r#"<draw:custom-shape draw:name="tilted text" {BOX}><draw:enhanced-geometry draw:type="rectangle" draw:text-rotate-angle="-30"/></draw:custom-shape>"#),
    ]
    .concat();
    let (book, said) = load("", &automatic, &drawings);
    assert_eq!(said, "");
    let all: Vec<_> = book.drawings(book.first_sheet()).cloned().collect();
    let named = |name: &str| all.iter().find(|d| d.name == name).unwrap();
    let object = |name: &str| named(name).kind.object().unwrap().clone();
    let source = |name: &str| named(name).source.as_ref().unwrap().0.to_string();
    let end = |name: &str| match &named(name).anchor {
        Anchor::TwoCell { to, follows, .. } if *follows == Follows::MoveAndSize => {
            (to.col, to.row, to.col_off, to.row_off)
        }
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!(end("sizes"), (3, 8, 91_440, 45_720));
    assert_eq!(end("group"), (3, 8, 91_440, 45_720));
    // Its box is an inch wide and two high once it is turned: from an inch
    // into B and half an inch into row 2, over rows of twenty pixels.
    assert_eq!(end("upright"), (4, 13, 0, 0));
    assert!(named("unseen").hidden && !named("on screen").hidden);
    assert!(!named("on screen").rules.prints && named("sizes").rules.prints);
    assert_eq!(named("told").description.as_deref(), Some("D"));
    assert!(source("told").contains(r#"title="T""#));
    assert!(named("decorative").decorative && !named("told").decorative);
    let glow = object("glowing").shape().unwrap().effects.glow.clone();
    let (far, color) = glow.unwrap();
    let color = color.resolve(&[0; 12], Rgba::BLACK);
    assert_eq!((far, color.rgb), (91_440., 0xFF00));
    assert!((color.alpha - 0.6).abs() < 1e-4);
    assert_eq!(object("soft").shape().unwrap().effects.soft, Some(45_720.));
    let text = source("text");
    assert!(
        text.contains(r#"rtl="1""#) && text.contains(r#"u="wavy""#),
        "{text}"
    );
    let arc = object("arc").shape().unwrap().geometry.outline(200., 100.);
    assert_eq!(arc.paths[0].fill, PathFill::Darken);
    let Some(Segment::Cubic(.., last)) = arc.paths[0].segments.last() else {
        panic!("{arc:?}")
    };
    assert!((last.0 - 100.).hypot(last.1) < 0.1, "{last:?}");
    let turned = object("tilted text").shape().unwrap().text.clone();
    assert_eq!(turned.unwrap().turned, 30.);
}

const DRAWN: &str = r#"xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A workbook with these anchors saved as .ods: what the question names,
/// the book read again and its `content.xml`.
fn through(anchors: &str) -> (Vec<String>, Book, String) {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.xlsx");
    let mut out = zip::ZipWriter::new(std::fs::File::create(&source).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let relations = |kind: &str, target: &str| {
        format!(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{OFFICE}/{kind}" Target="{target}"/></Relationships>"#
        )
    };
    const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    const KIND: &str = "application/vnd.openxmlformats-officedocument";
    for (name, data) in [
        (
            "[Content_Types].xml",
            format!(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Override PartName="/xl/workbook.xml" ContentType="{KIND}.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="{KIND}.spreadsheetml.worksheet+xml"/><Override PartName="/xl/drawings/drawing1.xml" ContentType="{KIND}.drawing+xml"/></Types>"#
            ),
        ),
        (
            "_rels/.rels",
            relations("officeDocument", "xl/workbook.xml"),
        ),
        (
            "xl/workbook.xml",
            format!(
                r#"<workbook {MAIN}><sheets><sheet name="It's one" sheetId="1" r:id="rId1"/></sheets></workbook>"#
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            relations("worksheet", "worksheets/sheet1.xml"),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!(
                r#"<worksheet {MAIN}><sheetFormatPr defaultRowHeight="15"/><sheetData><row r="2" ht="30" customHeight="1"/><row r="5" hidden="1"/></sheetData><drawing r:id="rId1"/></worksheet>"#
            ),
        ),
        (
            "xl/worksheets/_rels/sheet1.xml.rels",
            relations("drawing", "../drawings/drawing1.xml"),
        ),
        (
            "xl/drawings/_rels/drawing1.xml.rels",
            relations("hyperlink", "http://a.b")
                .replace("/></Rel", r#" TargetMode="External"/></Rel"#),
        ),
        (
            "xl/drawings/drawing1.xml",
            format!("<xdr:wsDr {DRAWN}>{anchors}</xdr:wsDr>"),
        ),
    ] {
        out.start_file(name, options).unwrap();
        out.write_all(data.as_bytes()).unwrap();
    }
    out.finish().unwrap();
    let path = dir.path().join("a.ods");
    let book = zcel_io::load(&source).unwrap().book;
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(&book, book.first_sheet(), &path, Some(&source), options);
    let made = made.unwrap();
    let left_out = made.left_out().iter().map(ToString::to_string).collect();
    made.write(&path).unwrap();
    let mut package = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut content = String::new();
    let mut part = package.by_name("content.xml").unwrap();
    std::io::Read::read_to_string(&mut part, &mut content).unwrap();
    (left_out, zcel_io::load(&path).unwrap().book, content)
}

const FROM: &str = "<xdr:from><xdr:col>1</xdr:col><xdr:colOff>9525</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>19050</xdr:rowOff></xdr:from>";
const TO: &str = "<xdr:to><xdr:col>3</xdr:col><xdr:colOff>19050</xdr:colOff><xdr:row>8</xdr:row><xdr:rowOff>9525</xdr:rowOff></xdr:to>";

/// A shape named `name`, with more in its `cNvPr`, its `spPr` and after.
fn sp(name: &str, about: &str, look: &str, rest: &str) -> String {
    format!(
        r#"<xdr:sp macro="" textlink=""><xdr:nvSpPr><xdr:cNvPr id="2" name="{name}"{about}</xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{look}</xdr:spPr>{rest}</xdr:sp>"#
    )
}

const PLAIN: &str = r#"<a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;

/// A shape sizes with its cells, moves with them or does neither, as it
/// did.
#[test]
fn how_drawings_follow_cells_is_kept() {
    let turned = PLAIN.replace("<a:xfrm>", r#"<a:xfrm rot="5400000">"#);
    let two = |more: &str, sp: &str| {
        format!("<xdr:twoCellAnchor{more}>{FROM}{TO}{sp}<xdr:clientData/></xdr:twoCellAnchor>")
    };
    let anchors = [
        two("", &sp("sizes", ">", PLAIN, "")),
        two("", &sp("turned", ">", &turned, "")),
        two(r#" editAs="oneCell""#, &sp("moves", ">", PLAIN, "")),
        two(r#" editAs="absolute""#, &sp("stays", ">", PLAIN, "")),
        format!(
            r#"<xdr:absoluteAnchor><xdr:pos x="952500" y="1905000"/><xdr:ext cx="914400" cy="457200"/>{}<xdr:clientData/></xdr:absoluteAnchor>"#,
            sp("placed", ">", PLAIN, "")
        ),
    ]
    .concat();
    let (left_out, book, content) = through(&anchors);
    assert_eq!(left_out, [""; 0]);
    let to = "'It''s one'.D9".replace('\'', "&apos;");
    let to = format!(r#"table:end-cell-address="{to}""#);
    assert!(content.contains(&to), "{content}");
    let anchor = |name: &str| {
        let mut all = book.drawings(book.first_sheet());
        all.find(|d| d.name == name).unwrap().anchor
    };
    for name in ["sizes", "turned"] {
        let Anchor::TwoCell {
            from, to, follows, ..
        } = anchor(name)
        else {
            panic!("{name}")
        };
        assert_eq!(follows, Follows::MoveAndSize);
        let near = |a: Marker, b: (u32, i64, u32, i64)| {
            assert_eq!((a.col, a.row), (b.0, b.2), "{name}");
            assert!(
                (a.col_off - b.1).abs() < 9525 && (a.row_off - b.3).abs() < 9525,
                "{name} {a:?}"
            );
        };
        near(from, (1, 9525, 1, 19_050));
        near(to, (3, 19_050, 8, 9525));
    }
    assert!(matches!(anchor("moves"), Anchor::OneCell { .. }));
    // A column of 64 pixels and a row of 20, and two into the next.
    let Anchor::Absolute { pos, .. } = anchor("stays") else {
        panic!()
    };
    let off = (pos.0 - 65 * 9525, pos.1 - 22 * 9525);
    assert!(off.0.abs() < 2 && off.1.abs() < 2, "{pos:?}");
    let Anchor::Absolute { pos, size } = anchor("placed") else {
        panic!()
    };
    let off = (pos.0 - 952_500, pos.1 - 1_905_000);
    assert!(off.0.abs() < 2 && off.1.abs() < 2, "{pos:?}");
    assert_eq!(size, (914_400, 457_200));
}

/// What is said of a shape is said of a chart too.
#[test]
fn a_chart_is_hidden_decorative_and_not_printed_again() {
    let dir = tempfile::tempdir().unwrap();
    let (source, path) = (fixture("corpus/charts.xlsx"), dir.path().join("a.ods"));
    let mut book = zcel_io::load(&source).unwrap().book;
    let sheet = book.first_sheet();
    let all: Vec<_> = book.drawings(sheet).cloned().collect();
    let (mut first, mut second) = (all[0].clone(), all[1].clone());
    (first.hidden, first.decorative, first.description) = (true, true, None);
    second.rules.prints = false;
    assert!(book.set_drawing(sheet, first) && book.set_drawing(sheet, second));
    let options = zcel_io::SaveOptions::default();
    let made = zcel_io::prepare_with(&book, sheet, &path, Some(&source), options);
    made.unwrap().write(&path).unwrap();
    let again = zcel_io::load(&path).unwrap().book;
    let said: Vec<_> = again
        .drawings(again.first_sheet())
        .map(|d| (d.hidden, d.decorative, d.rules.prints))
        .take(2)
        .collect();
    assert_eq!(said, [(true, true, true), (false, false, false)]);
}

/// Excel opens a pie without its second axis as if it was not there.
#[test]
fn round_charts_have_both_axes() {
    let (_dir, path) = as_ods("excel-oracle/chart-style-src.xlsx");
    let mut package = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut pies = 0;
    for i in 1.. {
        let Ok(mut part) = package.by_name(&format!("Object {i}/content.xml")) else {
            break;
        };
        let mut chart = String::new();
        std::io::Read::read_to_string(&mut part, &mut chart).unwrap();
        if chart.contains(r#"<chart:chart chart:class="chart:circle""#) {
            pies += 1;
            assert!(chart.contains(r#"chart:dimension="y""#), "{chart}");
        }
    }
    assert_eq!(pies, 1);
}

/// What of shapes is not written is named, and what need not be lost is
/// there again.
#[test]
fn what_shapes_leave_behind_is_named() {
    let one = |open: &str, object: &str, client: &str| {
        format!(
            r#"<xdr:oneCellAnchor>{FROM}<xdr:ext cx="914400" cy="457200"/>{open}{object}<xdr:clientData{client}/></xdr:oneCellAnchor>"#
        )
    };
    let text = |body: &str, look: &str, run: &str| {
        format!(
            "<xdr:txBody><a:bodyPr>{body}</a:bodyPr><a:lstStyle/><a:p><a:pPr{look}<a:r><a:rPr{run}</a:rPr><a:t>x</a:t></a:r></a:p></xdr:txBody>"
        )
    };
    let words = |body: &str, look: &str, run: &str| sp("s", ">", PLAIN, &text(body, look, run));
    const LOOKS: &str = "effects, 3-D looks and other details of how shapes look";
    const LINKS: &str = "links of shapes and pictures";
    const LOCKS: &str = "what of shapes and pictures is locked";
    const FREE: &str = r#"<a:custGeom><a:avLst><a:gd name="a" fmla="val 5"/></a:avLst><a:gdLst/><a:ahLst><a:ahXY gdRefX="a" minX="0" maxX="10"><a:pos x="a" y="0"/></a:ahXY></a:ahLst><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="a" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let pattern = format!(
        r#"{PLAIN}<a:pattFill prst="pct50"><a:fgClr><a:srgbClr val="FF0000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#
    );
    let mut silent = Vec::new();
    for (object, client, what) in [
        (
            sp("s", ">", &pattern, ""),
            "",
            "patterns in shapes, which become pictures",
        ),
        (sp("s", ">", PLAIN, ""), r#" fLocksWithSheet="0""#, LOCKS),
        (
            sp("s", ">", PLAIN, "").replace("<xdr:sp ", r#"<xdr:sp fLocksText="0" "#),
            "",
            LOCKS,
        ),
        (
            sp("s", ">", PLAIN, "").replace(
                "<xdr:cNvSpPr/>",
                r#"<xdr:cNvSpPr><a:spLocks noChangeAspect="1"/></xdr:cNvSpPr>"#,
            ),
            "",
            LOCKS,
        ),
        (
            words("", "/>", r#"><a:hlinkClick r:id="rId1"/>"#),
            "",
            LINKS,
        ),
        (
            sp("s", r#"><a:hlinkHover r:id="rId1"/>"#, PLAIN, ""),
            "",
            LINKS,
        ),
        (
            words(
                "",
                "/>",
                r#"><a:highlight><a:srgbClr val="FFFF00"/></a:highlight>"#,
            ),
            "",
            LOOKS,
        ),
        (words("", "/>", r#" strike="dblStrike">"#), "", LOOKS),
        (words("", "/>", r#" cap="small">"#), "", LOOKS),
        (words("", "/>", r#" u="wavy">"#), "", LOOKS),
        (words("", r#" algn="dist"/>"#, ">"), "", LOOKS),
        (words("", r#" rtl="1"/>"#, ">"), "", LOOKS),
        (
            words(r#"<a:normAutofit fontScale="70000"/>"#, "/>", ">"),
            "",
            LOOKS,
        ),
        (
            sp("s", ">", FREE, ""),
            "",
            "the handles that change the form of freeforms",
        ),
        (
            sp("s", r#" hidden="1">"#, PLAIN, ""),
            r#" fPrintsWithSheet="0""#,
            "that some hidden shapes are not printed when shown",
        ),
    ] {
        let (left_out, ..) = through(&one("", &object, client));
        if left_out != [what] {
            silent.push(format!("{what} in {left_out:?}"));
        }
    }
    assert!(silent.is_empty(), "{}", silent.join("\n"));
    let shaded = r#"<a:custGeom><a:avLst/><a:gdLst/><a:pathLst><a:path w="10" h="10" fill="darken"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:lnTo><a:pt x="0" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#;
    let shaded = PLAIN.replace(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#, shaded);
    let mark = r#"><a:extLst><a:ext uri="{C183D7F6-B498-43B3-948B-1728B52AA6E4}"><adec:decorative xmlns:adec="http://schemas.microsoft.com/office/drawing/2017/decorative" val="1"/></a:ext></a:extLst>"#;
    let anchors = [
        one(
            "",
            &sp("on screen", ">", PLAIN, ""),
            r#" fPrintsWithSheet="0""#,
        ),
        one("", &sp("decorative", mark, PLAIN, ""), ""),
        one("", &sp("told", r#" descr="D" title="T">"#, PLAIN, ""), ""),
        one("", &sp("shaded", ">", &shaded, ""), ""),
    ]
    .concat();
    let (left_out, book, _) = through(&anchors);
    assert_eq!(left_out, [""; 0]);
    let all: Vec<_> = book.drawings(book.first_sheet()).collect();
    assert_eq!(all.len(), 4);
    assert!(!all[0].rules.prints && all[1].rules.prints);
    assert!(all[1].decorative && !all[2].decorative);
    assert_eq!(all[2].description.as_deref(), Some("D"));
    let source = &all[2].source.as_ref().unwrap().0;
    assert!(source.contains(r#"title="T""#), "{source}");
    let shade = shape(all[3].kind.object().unwrap())
        .geometry
        .outline(1., 1.);
    assert_eq!(shade.paths[0].fill, PathFill::Darken);
}

/// Excel has no more links on a sheet than 65,530.
#[test]
fn links_past_excels_last_are_named() {
    let link = r##"</table:table-cell><table:table-cell><text:p><text:a xlink:href="#A1"> </text:a></text:p>"##;
    let row = format!(
        "{}</table:table-cell></table:table-row><table:table-row><table:table-cell>",
        link.repeat(1000)
    );
    let (book, said) = load("", "", &row.repeat(66));
    assert!(said.contains("Some links"), "{said}");
    assert_eq!(book.hyperlinks(book.first_sheet()).len(), 65_530);
}

/// Files that ask for more than there is: groups in groups, a style of
/// shapes and their text said once and used any number of times, shapes
/// far off their cells, and styles that are their own parents.
#[test]
fn shapes_made_to_ask_for_much_end() {
    let started = Instant::now();
    let deep = format!(
        "{}<draw:rect {BOX}/>{}",
        "<draw:g>".repeat(150),
        "</draw:g>".repeat(150)
    );
    let (book, said) = load("", "", &deep);
    assert!(said.contains("Some groups"), "{said}");
    assert_eq!(objects(&book).len(), 0);

    let face = "a".repeat(200);
    let style = format!(
        r#"<style:style style:name="T" style:family="text"><style:text-properties fo:font-family="{face}"/></style:style><style:style style:name="S" style:family="graphic" style:parent-style-name="S"/>"#
    );
    let words = r#"<text:span text:style-name="T">a</text:span><text:span>b</text:span>"#;
    let many = format!(
        r#"<draw:rect draw:style-name="S" {BOX}><text:p>{}</text:p></draw:rect>"#,
        words.repeat(2000)
    )
    .repeat(150);
    let (_, said) = load("", &style, &many);
    assert!(said.contains("Some shapes"), "{said}");

    let far =
        r#"<draw:rect svg:x="-900000in" svg:y="-900000in" svg:width="900000in" svg:height="1in"/>"#
            .repeat(20_000);
    let (book, _) = load("", "", &far);
    assert_eq!(objects(&book).len(), 20_000);
    assert!(started.elapsed() < Duration::from_secs(120));
}
