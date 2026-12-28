//! The engine against the drawings Excel saved.

use std::io::Read;

use zcel_core::diagram::{Layout, lay_out};
use zcel_core::shape::ShapeTheme;

use crate::charts::Node;

fn parts(path: &std::path::Path) -> Vec<(String, String)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = Vec::new();
    for n in 0..zip.len() {
        let mut file = zip.by_index(n).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut text = String::new();
        if name.ends_with(".xml") {
            file.read_to_string(&mut text).unwrap();
            out.push((name, text));
        }
    }
    out.sort();
    out
}

/// The shapes Excel saved: the point, the place, the turn and the size of
/// the first text.
type Saved = (String, [f64; 4], f64, Option<f64>);

fn saved(xml: &str) -> Vec<Saved> {
    let root = Node::parse(xml).unwrap();
    let tree = root.at(&["drawing", "spTree"]).unwrap();
    let of = |sp: &Node| {
        let n = |node: &Node, key: &str| node.attr(key).map_or(0., |v| v.parse().unwrap());
        let xfrm = sp.at(&["spPr", "xfrm"]).unwrap();
        let (off, ext) = (xfrm.child("off").unwrap(), xfrm.child("ext").unwrap());
        let paragraphs = sp.child("txBody").into_iter().flat_map(|b| b.all("p"));
        let size = paragraphs
            .flat_map(|p| p.all("r"))
            .find_map(|r| r.child("rPr")?.attr("sz")?.parse::<f64>().ok());
        (
            sp.attr("modelId").unwrap().to_owned(),
            [n(off, "x"), n(off, "y"), n(ext, "cx"), n(ext, "cy")],
            n(xfrm, "rot") / 60_000.,
            size.map(|s| s / 100.),
        )
    };
    tree.all("sp").map(of).collect()
}

/// What a file has of a diagram and what zcel makes of the same data.
struct Compared {
    layout: String,
    ours: Layout,
    theirs: Vec<Saved>,
    size: (f64, f64),
    /// The names of the shapes in the data as Excel saved it.
    named: Vec<String>,
}

fn compared(path: &std::path::Path) -> Vec<Compared> {
    let parts = parts(path);
    let find = |kind: &str, n: usize| {
        let name = format!("xl/diagrams/{kind}{n}.xml");
        parts.iter().find(|p| p.0 == name).map(|p| p.1.as_str())
    };
    let theme = parts.iter().find(|p| p.0.starts_with("xl/theme/theme"));
    let theme: ShapeTheme = crate::package::shapes::theme(&theme.unwrap().1).unwrap();
    let measure = crate::FontBook::system();
    let mut out = Vec::new();
    for n in 1.. {
        let Some(data) = find("data", n) else { break };
        let (layout, drawn) = (find("layout", n).unwrap(), find("drawing", n).unwrap());
        let definition = super::definition::read(layout).unwrap();
        let model = super::data::read(data).unwrap();
        let lay = |size| lay_out(&model, &definition, size, measure, &theme).ok();
        // The size Excel's file says depends on the screen it was made on.
        let usual = (310. * 12_700., 220. * 12_700.);
        let size = super::size_of(drawn, usual, lay).unwrap_or(usual);
        let root = Node::parse(data).unwrap();
        let points = root.at(&["dataModel", "ptLst"]).unwrap();
        let named = points
            .all("pt")
            .filter_map(|p| p.child("prSet")?.attr("presName"))
            .map(str::to_owned);
        out.push(Compared {
            layout: definition.id.rsplit('/').next().unwrap().to_owned(),
            ours: lay(size).unwrap(),
            theirs: saved(drawn),
            size,
            named: named.collect(),
        });
    }
    out
}

/// The furthest a side of a shape is from Excel's and the most a size of
/// text differs, shapes in the order they are drawn.
fn apart(ours: &Layout, theirs: &[Saved], (w, h): (f64, f64)) -> (f64, f64) {
    let mut far = 0f64;
    let mut sizes = 0f64;
    for (o, t) in ours.drawn.iter().map(|k| &ours.shapes[*k]).zip(theirs) {
        let turned = (o.turn - t.2 + 180.).rem_euclid(360.) - 180.;
        for i in 0..4 {
            let long = if i % 2 == 0 { w } else { h };
            far = far.max((o.place[i] - t.1[i]).abs() / long);
        }
        far = far.max(turned.abs() / 360.);
        let size = o
            .text
            .as_ref()
            .and_then(|t| t.paragraphs.first())
            .map(|p| p.size);
        if let Some((o, t)) = size.zip(t.3) {
            sizes = sizes.max((o - t).abs());
        }
    }
    (far, sizes)
}

/// Excel's own diagrams, laid out from their data by the definitions in the
/// file. The fonts of the file may be lacking here, so that text is of
/// another width: shapes are only about where Excel has them.
#[test]
fn diagrams_are_laid_out_as_excel_has_them() {
    let file = "tests/fixtures/excel-oracle/smartart.xlsx";
    let all = compared(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(file));
    assert_eq!(all.len(), 6);
    for one in &all {
        let name = &one.layout;
        let mut named: Vec<&str> = one.ours.shapes.iter().map(|s| s.name.as_str()).collect();
        let mut theirs: Vec<&str> = one.named.iter().map(String::as_str).collect();
        named.sort_unstable();
        theirs.sort_unstable();
        assert_eq!(named, theirs, "{name}");
        assert_eq!(one.ours.drawn.len(), one.theirs.len(), "{name}");
        // The bars of this list are as high as its text.
        let most = if name == "vList2" { 0.15 } else { 0.03 };
        let (far, _) = apart(&one.ours, &one.theirs, one.size);
        assert!(far < most, "{name}: {far}");
    }
}

/// Says of every diagram of the file `DIAGRAMS` how far the furthest shape
/// is from where Excel has it, as a share of the diagram.
#[test]
#[ignore = "for a file given by DIAGRAMS"]
fn compared_with_a_file() {
    let path = std::env::var("DIAGRAMS").unwrap();
    let all = compared(std::path::Path::new(&path));
    let mut good = 0;
    for one in &all {
        let (far, sizes) = apart(&one.ours, &one.theirs, one.size);
        let is_good = far < 0.02 && one.ours.drawn.len() == one.theirs.len();
        good += usize::from(is_good);
        println!(
            "{} {}: {} of {} shapes, {:.2}% off, text {sizes:.1}",
            if is_good { "ok " } else { "BAD" },
            one.layout,
            one.ours.drawn.len(),
            one.theirs.len(),
            far * 100.
        );
    }
    println!("{good} of {}", all.len());
}
