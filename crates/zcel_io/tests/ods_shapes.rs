//! Shapes, text boxes, connectors and pictures in OpenDocument
//! spreadsheets: those of Excel's files saved as .ods by zcel and by Excel
//! and read again, files written the way LibreOffice writes them, and
//! files made to ask for more than there is.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use zcel_core::shape::color::Rgba;
use zcel_core::shape::geometry::{Geometry, Outline};
use zcel_core::shape::line::HeadKind;
use zcel_core::shape::mark::{Point, flatten};
use zcel_core::shape::text::{Bullet, TextAlign, TextAnchor, TextWay};
use zcel_core::shape::{Fill, GradientWay, Object, ObjectKind, Shape};
use zcel_core::{Anchor, Book, DrawingKind};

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

const SPACES: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:loext="urn:org:documentfoundation:names:experimental:office:xmlns:loext:1.0""#;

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
    for (drawing, what) in [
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
        assert!(said.contains(what), "{what} in {said}");
    }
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
