//! Every way a path, or work, comes to tiny-skia. What is refused must be so
//! by `weigh.rs` or `measure.rs`: [`refused`] fails when it took a panic.

use super::*;

const OWN: (f32, f32) = (100., 80.);

fn svg(inside: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         width=\"100\" height=\"80\">{inside}</svg>"
    )
}

/// Draws on this thread, where a panic fails the test.
fn drawn(svg: &str) -> Option<DrawnSvg> {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(STACK)
            .spawn_scoped(scope, || draw(svg.as_bytes(), OWN))
            .unwrap()
            .join()
            .unwrap()
    })
}

/// It is refused, without a panic, and soon.
#[track_caller]
fn refused(inside: &str) {
    let started = Instant::now();
    let shown: String = inside.chars().take(200).collect();
    assert!(drawn(&svg(inside)).is_none(), "drawn: {shown}");
    assert!(started.elapsed().as_secs() < 20, "slow: {shown}");
}

/// The colour at a share across and down of what is drawn.
#[track_caller]
fn color(drawn: &DrawnSvg, across: f64, down: f64) -> [u8; 4] {
    let r = &drawn.raster;
    let (x, y) = (
        (f64::from(r.width) * across) as usize,
        (f64::from(r.height) * down) as usize,
    );
    let at = (y * r.width as usize + x) * 4;
    r.rgba[at..at + 4].try_into().unwrap()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const FAR: &str = "<path d=\"M-719651000 -310980000L943651999 419326000L-587581000 -948069000\"";

#[test]
fn an_ordinary_svg_is_drawn_as_sharp_as_it_is_shown() {
    let one = svg("<rect width=\"50\" height=\"80\" fill=\"red\"/>\
         <rect x=\"50\" width=\"50\" height=\"80\" fill=\"#00f\" fill-opacity=\".5\"/>");
    let d = draw_svg(one.as_bytes(), OWN).unwrap();
    assert_eq!((d.raster.width, d.raster.height), (200, 160));
    assert_eq!(color(&d, 0.25, 0.5), RED);
    let [r, g, b, a] = color(&d, 0.75, 0.5);
    assert_eq!((r, g, b), (0, 0, 255));
    assert!((127..=128).contains(&a));
    assert!(d.fineness.serves((200., 160.)) && !d.fineness.serves((300., 240.)));
    // Larger: drawn again, as large as an image may be.
    let d = draw_svg(one.as_bytes(), (900., 720.)).unwrap();
    assert_eq!((d.raster.width, d.raster.height), (1600, 1280));
    let d = draw_svg(one.as_bytes(), (1e6, 8e5)).unwrap();
    assert!(d.raster.width <= 8192 && d.fineness.is_finest);
    assert!(d.fineness.serves((1e6, 8e5)));
}

#[test]
fn a_packed_svg_is_unpacked_only_so_far() {
    use std::io::Write;
    let pack = |text: &[u8]| {
        let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        out.write_all(text).unwrap();
        out.finish().unwrap()
    };
    let one = svg("<rect width=\"100\" height=\"80\" fill=\"red\"/>");
    let d = draw_svg(&pack(one.as_bytes()), OWN).unwrap();
    assert_eq!(color(&d, 0.5, 0.5), RED);
    let mut long = one.into_bytes();
    long.resize(LONGEST_FILE as usize + 9, b' ');
    assert!(draw_svg(&pack(&long), OWN).is_none());
}

#[test]
fn a_path_far_off_the_page_is_not_drawn() {
    refused(&format!("{FAR} fill=\"red\"/>"));
    refused(&format!(
        "{FAR} fill=\"none\" stroke=\"red\" stroke-width=\"5\"/>"
    ));
    refused(&format!(
        "{FAR} fill=\"red\" shape-rendering=\"crispEdges\"/>"
    ));
    // Hidden ones are not painted.
    assert!(drawn(&svg(&format!("{FAR} visibility=\"hidden\"/>"))).is_some());
    // One a little too far for this size is drawn smaller.
    let near = "<rect width=\"100\" height=\"80\" fill=\"red\"/><rect x=\"-800000\" y=\"-800000\" \
         width=\"9\" height=\"9\"/>";
    let d = drawn(&svg(near)).unwrap();
    assert_eq!((d.raster.width, d.fineness.is_finest), (100, true));
    assert_eq!(color(&d, 0.5, 0.5), RED);
}

#[test]
fn transforms_do_not_carry_a_path_off() {
    let line = "<path d=\"M0 0L70 9L30 80z\" fill=\"red\"/>";
    refused(&format!("<g transform=\"scale(1e9)\">{line}</g>"));
    refused(&format!(
        "<g transform=\"scale(4e4)\"><g transform=\"translate(9 9)scale(3e4)\">{line}</g></g>"
    ));
    refused(&format!(
        "<svg width=\"100\" height=\"80\" viewBox=\"0 0 1e-7 1e-7\">{line}</svg>"
    ));
    // Far coordinates that come back to the page are near.
    let back = "<g transform=\"scale(1e-3)\"><g transform=\"scale(1e-3)\">\
         <path d=\"M0 0H1e8V8e7H0z\" fill=\"red\"/></g></g>";
    assert_eq!(color(&drawn(&svg(back)).unwrap(), 0.5, 0.5), RED);
}

#[test]
fn an_svg_of_any_size_is_drawn_or_refused() {
    let of = |size: &str| {
        let start = "<svg xmlns=\"http://www.w3.org/2000/svg\"";
        let d = drawn(&format!(
            "{start} {size}><rect width=\"9\" height=\"9\"/></svg>"
        ));
        d.map(|d| (d.raster.width, d.raster.height))
    };
    assert_eq!(of("width=\"0\" height=\"0\""), None);
    assert_eq!(of("width=\"-5\" height=\"5\""), None);
    assert_eq!(
        of("width=\"1e-9\" height=\"1e-9\" viewBox=\"0 0 0 0\""),
        None
    );
    let long = of("width=\"1e9\" height=\"1\" viewBox=\"0 0 1e9 1\"");
    assert!(long.is_none_or(|(w, h)| w <= 8192 && h == 1), "{long:?}");
    let large = of("width=\"1e6\" height=\"1e6\" viewBox=\"0 0 10 10\"").unwrap();
    assert!(large.0 * large.1 <= 1 << 24, "{large:?}");
    let small = of("width=\"1e-3\" height=\"1e-3\" viewBox=\"0 0 10 10\"");
    assert!(small.is_none_or(|(w, h)| w * h <= 1 << 24), "{small:?}");
}

#[test]
fn strokes_and_dashes_are_counted() {
    refused("<path d=\"M0 0L9 9\" stroke=\"red\" stroke-width=\"1e9\"/>");
    // Its corner ends far out: drawn or not, there is no panic.
    let sharp = "<path d=\"M0 0L90 0L0 1e-3\" fill=\"none\" stroke=\"red\" stroke-width=\"900\" \
         stroke-miterlimit=\"1e9\"/>";
    drawn(&svg(sharp));
    let dashes = |every: &str| {
        let line = "M0 0H100M0 9H100M0 19H100M0 29H100".repeat(20);
        format!(
            "<path d=\"{line}\" stroke=\"red\" stroke-width=\"3\" stroke-linecap=\"round\" \
             stroke-dasharray=\"{every}\"/>"
        )
    };
    refused(&dashes("1e-6"));
    assert!(drawn(&svg(&dashes("3 2"))).is_some());
}

#[test]
fn clips_and_masks_are_measured() {
    let used = |by: &str, what: &str| {
        format!("<{by} id=\"a\">{what}</{by}><rect width=\"90\" height=\"70\" ")
    };
    refused(&(used("clipPath", &format!("{FAR}/>")) + "clip-path=\"url(#a)\"/>"));
    refused(&(used("mask", &format!("{FAR} fill=\"red\"/>")) + "mask=\"url(#a)\"/>"));
    refused(
        "<mask id=\"a\" x=\"-1e9\" y=\"-1e9\" width=\"3e9\" height=\"2e9\" \
         maskUnits=\"userSpaceOnUse\"><rect width=\"9\" height=\"9\" fill=\"red\"/></mask>\
         <rect width=\"90\" height=\"70\" mask=\"url(#a)\"/>",
    );
    // Cut in a cut in a cut.
    let ok = "<clipPath id=\"b\"><rect width=\"60\" height=\"80\"/></clipPath>\
         <clipPath id=\"a\" clip-path=\"url(#b)\"><rect width=\"90\" height=\"80\"/></clipPath>\
         <rect width=\"100\" height=\"80\" fill=\"red\" clip-path=\"url(#a)\"/>";
    let d = drawn(&svg(ok)).unwrap();
    assert_eq!(color(&d, 0.3, 0.5), RED);
    assert_eq!(color(&d, 0.8, 0.5)[3], 0);
}

#[test]
fn layers_in_layers_take_only_so_much_memory() {
    // Each is as large as five pages by five.
    let wide = "<rect x=\"-999\" y=\"-999\" width=\"3000\" height=\"3000\" fill=\"red\"/>";
    let many = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"2000\" height=\"2000\">{}{wide}{}</svg>",
        "<g opacity=\".9\">".repeat(60),
        "</g>".repeat(60),
    );
    let d = drawn(&many).unwrap();
    assert!(d.raster.width < 2000 && d.fineness.is_finest);
}

#[test]
fn patterns_are_measured() {
    let of = |pattern: &str, inside: &str| {
        format!(
            "<pattern id=\"a\" {pattern}>{inside}</pattern>\
             <rect width=\"90\" height=\"70\" fill=\"url(#a)\"/>"
        )
    };
    let user = "patternUnits=\"userSpaceOnUse\"";
    let dot = "<rect width=\"5\" height=\"5\" fill=\"red\"/>";
    refused(&of(
        &format!("{user} width=\"9\" height=\"9\""),
        &format!("{FAR}/>"),
    ));
    refused(&of(&format!("{user} width=\"1e6\" height=\"1e6\""), dot));
    refused(&of(
        &format!("{user} width=\"9\" height=\"9\" patternTransform=\"scale(1e5)\""),
        dot,
    ));
    let d = drawn(&svg(&of(&format!("{user} width=\"5\" height=\"5\""), dot))).unwrap();
    assert_eq!(color(&d, 0.5, 0.5), RED);
}

#[test]
fn filters_are_measured() {
    let of = |region: &str, steps: &str| {
        format!(
            "<filter id=\"a\" {region}>{steps}</filter>\
             <rect width=\"90\" height=\"70\" fill=\"red\" filter=\"url(#a)\"/>"
        )
    };
    let blur = "<feGaussianBlur stdDeviation=\"3\"/>";
    let huge = "filterUnits=\"userSpaceOnUse\" x=\"-4e5\" y=\"-4e5\" width=\"8e5\" height=\"8e5\"";
    refused(&of(huge, blur));
    refused(&of("", "<feGaussianBlur stdDeviation=\"1e9\"/>"));
    refused(&of(
        "",
        "<feTurbulence baseFrequency=\".1\" numOctaves=\"2000000000\"/>",
    ));
    refused(&of("", "<feOffset dx=\"1e9\" dy=\"0\"/>"));
    // These are drawn, if at all, with few pixels.
    let small = |steps: &str| {
        let d = drawn(&svg(&of("", steps)));
        assert!(d.is_none_or(|d| d.raster.width < 100));
    };
    small(&blur.repeat(20_000));
    refused(&of(
        "",
        &format!("<feImage href=\"#b\"/></filter><filter id=\"c\">{blur}")
            .replace("</filter>", &format!("</filter>{FAR} id=\"b\"/>")),
    ));
    let kernel = "1 ".repeat(90_000);
    small(&format!(
        "<feConvolveMatrix order=\"300\" kernelMatrix=\"{kernel}\"/>"
    ));
    assert!(drawn(&svg(&of("", blur))).is_some());
    assert!(
        drawn(&svg(&of(
            "",
            "<feMorphology operator=\"dilate\" radius=\"2\"/>"
        )))
        .is_some()
    );
}

#[test]
fn what_repeats_is_weighed_before_it_is_written_out() {
    // Each of nine names the one before ten times.
    let of = |wrap: &dyn Fn(usize, String) -> String, one: &dyn Fn(usize) -> String| {
        let mut out = String::from("<defs><path id=\"a0\" d=\"M0 0H9V9z\"/>");
        for i in 1..10 {
            out += &wrap(i, one(i - 1).repeat(10));
        }
        out + "</defs>" + &one(9)
    };
    refused(&of(&|i, all| format!("<g id=\"a{i}\">{all}</g>"), &|i| {
        format!("<use href=\"#a{i}\"/>")
    }));
    let size = "patternUnits=\"userSpaceOnUse\" width=\"9\" height=\"9\"";
    refused(&of(
        &|i, all| format!("<pattern id=\"a{i}\" {size}>{all}</pattern>"),
        &|i| format!("<path d=\"M0 0H9V9z\" fill=\"url(#a{i})\"/>"),
    ));
    refused(&of(
        &|i, all| format!("<marker id=\"a{i}\">{all}</marker>"),
        &|i| format!("<path d=\"M0 0H9V9z\" style=\"marker:url('#a{i}')\"/>"),
    ));
    refused(&of(
        &|i, all| format!("<mask id=\"a{i}\">{all}</mask>"),
        &|i| format!("<path d=\"M0 0H9V9z\" mask=\"url(#a{i})\"/>"),
    ));
    // One marker of a thousand shapes at each of a thousand points.
    refused(&format!(
        "<marker id=\"a\">{}</marker><g marker-mid=\"url(#a)\"><path d=\"M0 0{}\"/></g>",
        "<path d=\"M0 0H9V9z\"/>".repeat(1000),
        "h1".repeat(1000)
    ));
    let twice = "<g id=\"a\"><rect width=\"50\" height=\"80\" fill=\"red\"/></g>\
         <use href=\"#a\" x=\"50\"/>";
    assert_eq!(color(&drawn(&svg(twice)).unwrap(), 0.75, 0.5), RED);
}

#[test]
fn what_names_itself_in_the_end_is_refused() {
    let rect = |look: &str| format!("<rect width=\"9\" height=\"9\" {look}/>");
    let size = "width=\"9\" height=\"9\"";
    // usvg looks two steps ahead, and only at what an element says itself.
    let three = |tag: &str, by: &str| {
        let each = |a: &str, b: &str| {
            let look = format!("{by}=\"url(#{b})\"");
            format!("<{tag} id=\"{a}\" {size}>{}</{tag}>", rect(&look))
        };
        let all = each("a", "b") + &each("b", "c") + &each("c", "a");
        all + &rect(&format!("{by}=\"url(#a)\""))
    };
    refused(&three("pattern", "fill"));
    refused(&three("pattern", "stroke"));
    refused(&three("mask", "mask"));
    refused(&three("clipPath", "clip-path"));
    refused(&format!(
        "<g fill=\"url(#a)\"><pattern id=\"a\" {size}>{0}</pattern>{0}</g>",
        rect("")
    ));
    refused(&format!(
        "<style>.x{{fill:url(#a)}}</style><pattern id=\"a\" {size}>{0}</pattern>{0}",
        rect("class=\"x\"")
    ));
    refused(
        "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#c\"/></g>\
         <g id=\"c\"><use href=\"#a\"/></g>",
    );
}

#[test]
fn elements_lie_only_so_deep() {
    let deep = |n: usize| {
        let rect = "<rect width=\"100\" height=\"80\" fill=\"red\"/>";
        svg(&("<g opacity=\".99\">".repeat(n) + rect + &"</g>".repeat(n)))
    };
    assert!(drawn(&deep(120)).is_some());
    assert!(drawn(&deep(5000)).is_none());
    assert!(drawn(&deep(150_000)).is_none());
}

#[test]
fn xml_and_style_sheets_are_read_only_so_long() {
    let many: String = (0..40_000).map(|i| format!(" a{i}=\"\"")).collect();
    refused(&format!("<g{many}/>"));
    let many: String = (0..5000).map(|i| format!("<g xmlns:a{i}=\"b\">")).collect();
    refused(&many);
    // Each `g` of the selector can be any of those it is in.
    let rule = "b ".to_string() + &"g ".repeat(12) + "rect{fill:red}";
    refused(&format!(
        "<style>{rule}</style>{}{}{}",
        "<g>".repeat(100),
        "<rect width=\"9\" height=\"9\"/>",
        "</g>".repeat(100)
    ));
    let text = |kinds: &str, inside: &str| format!("<!DOCTYPE svg [{kinds}]>{}", svg(inside));
    let deep = "<!ENTITY a \"<g/>\"><!ENTITY b \"&a;&a;\">";
    assert!(drawn(&text(deep, "&b;")).is_none());
    // As Illustrator writes them.
    let kinds = "<!ENTITY ns_svg \"http://www.w3.org/2000/svg\">";
    let plain = text(kinds, "<rect width=\"100\" height=\"80\" fill=\"red\"/>").replacen(
        "http://www.w3.org/2000/svg\" xmlns:x",
        "&ns_svg;\" xmlns:x",
        1,
    );
    assert!(plain.contains("&ns_svg;"));
    assert_eq!(color(&drawn(&plain).unwrap(), 0.5, 0.5), RED);
}

#[test]
fn text_is_measured_in_the_letters_it_is_drawn_with() {
    if FontBook::system().is_empty() {
        return;
    }
    let of = |size: &str, text: &str| {
        format!("<text y=\"60\" font-size=\"{size}\" fill=\"red\">{text}</text>")
    };
    refused(&of("1e8", "zcel"));
    refused(&of("60", &"zcel ".repeat(20_000)));
    let d = drawn(&svg(&of("60", "zcel"))).unwrap();
    assert!(d.raster.rgba.as_chunks::<4>().0.contains(&RED));
}

fn data_uri(kind: &str, bytes: &[u8]) -> String {
    use base64::Engine;
    let text = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!("data:{kind};base64,{text}")
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let raster = Raster {
        width,
        height,
        rect: [0.; 4],
        rgba: RED.repeat((width * height) as usize),
    };
    raster.png().unwrap()
}

#[test]
fn images_within_are_measured() {
    let of = |uri: &str, count: usize| {
        format!("<image width=\"100\" height=\"80\" preserveAspectRatio=\"none\" href=\"{uri}\"/>")
            .repeat(count)
    };
    let small = data_uri("image/png", &png(4, 4));
    assert_eq!(color(&drawn(&svg(&of(&small, 1))).unwrap(), 0.5, 0.5), RED);
    // Its head says it is of ten thousand million pixels.
    let mut large = png(4, 4);
    large[16..24].copy_from_slice(&[0, 1, 0x86, 0xa0, 0, 1, 0x86, 0xa0]);
    let mut sum = flate2::Crc::new();
    sum.update(&large[12..29]);
    large[29..33].copy_from_slice(&sum.sum().to_be_bytes());
    refused(&of(&data_uri("image/png", &large), 1));
    refused(&format!(
        "<image id=\"a\" width=\"1e9\" height=\"1e9\" href=\"{small}\"/>"
    ));
    let mut gif = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(4, 4, RED.repeat(16))
        .unwrap()
        .write_to(&mut gif, image::ImageFormat::Gif)
        .unwrap();
    let gif = data_uri("image/gif", gif.get_ref());
    assert_eq!(color(&drawn(&svg(&of(&gif, 1))).unwrap(), 0.5, 0.5), RED);
}

#[test]
fn an_svg_within_an_svg_is_held_to_the_same() {
    let of = |inside: &str| {
        let uri = data_uri("image/svg+xml", svg(inside).as_bytes());
        format!("<image width=\"100\" height=\"80\" href=\"{uri}\"/>")
    };
    let rect = "<rect width=\"100\" height=\"80\" fill=\"red\"/>";
    assert_eq!(color(&drawn(&svg(&of(rect))).unwrap(), 0.5, 0.5), RED);
    refused(&of(&format!("{FAR}/>")));
    refused(&of(
        "<g id=\"a\"><use href=\"#b\"/></g><g id=\"b\"><use href=\"#a\"/></g>",
    ));
    refused(&of(&of(&of(&of(rect)))));
    // Together they may come to no more than one alone.
    let half = of(&"<g/>".repeat(100_000));
    assert!(drawn(&svg(&half)).is_some());
    refused(&half.repeat(3));
    // One that is only damaged is left out, as before.
    let damaged = data_uri("image/svg+xml", b"<svg");
    let d = drawn(&svg(&format!("{rect}<image href=\"{damaged}\"/>"))).unwrap();
    assert_eq!(color(&d, 0.5, 0.5), RED);
}

#[test]
fn nothing_outside_the_file_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("red.png");
    std::fs::write(&path, png(4, 4)).unwrap();
    let plain = path.display().to_string();
    let slashes = plain.replace('\\', "/");
    let inner = svg(&format!(
        "<image width=\"100\" height=\"80\" href=\"{plain}\"/>"
    ));
    let nested = data_uri("image/svg+xml", inner.as_bytes());
    for href in [&plain, &slashes, &format!("file:///{slashes}"), &nested] {
        let of = |inside: String| drawn(&svg(&inside)).unwrap();
        let image = of(format!(
            "<image width=\"100\" height=\"80\" xlink:href=\"{href}\"/>"
        ));
        assert_eq!(color(&image, 0.5, 0.5)[3], 0, "{href}");
        let filter = of(format!(
            "<filter id=\"a\"><feImage href=\"{href}\"/></filter>\
             <rect width=\"100\" height=\"80\" filter=\"url(#a)\"/>"
        ));
        assert_ne!(color(&filter, 0.5, 0.5), RED, "{href}");
    }
}

/// The last net: usvg takes a size for granted that these make endless.
#[test]
fn a_panic_costs_only_the_picture() {
    let marker = svg(
        "<marker id=\"a\" viewBox=\"0 0 9 9\" markerWidth=\"3e30\" markerHeight=\"3e30\">\
         <rect width=\"9\" height=\"9\"/></marker>\
         <path d=\"M0 0H9V9\" stroke=\"red\" stroke-width=\"3e30\" marker-mid=\"url(#a)\"/>",
    );
    assert!(draw_svg(marker.as_bytes(), OWN).is_none());
    assert!(!super::super::is_guarded());
    let after = svg("<rect width=\"100\" height=\"80\" fill=\"red\"/>");
    assert!(draw_svg(after.as_bytes(), OWN).is_some());
}

/// zcel's own icons, by the way of before.
#[test]
fn ordinary_svgs_are_drawn_as_resvg_draws_them() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icons/fluent");
    let mut count = 0;
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "svg") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let tree = Tree::from_data(&bytes, &Options::default()).unwrap();
        let mut pixels = Pixmap::new(
            tree.size().width() as u32 * 2,
            tree.size().height() as u32 * 2,
        )
        .unwrap();
        resvg::render(&tree, Transform::from_scale(2., 2.), &mut pixels.as_mut());
        let ours = draw_svg(&bytes, (1., 1.)).unwrap();
        let mut theirs = pixels.take();
        for pixel in theirs.as_chunks_mut::<4>().0 {
            *pixel = unmultiplied(*pixel);
        }
        assert!(ours.raster.rgba == theirs, "{}", path.display());
        count += 1;
    }
    assert!(count > 200);
}

/// An arc becomes the more curves the larger and flatter it is.
#[test]
fn arcs_are_counted_before_they_are_made() {
    refused("<path d=\"M9 9A1 8e36 30 0 1 2 2e34 L8 0\"/>");
    refused("<path d=\"M9 9 a1 1 0 0 0 5 5 1 1e-30 0 011e20 5\"/>");
    refused("<ellipse cx=\"9\" cy=\"9\" rx=\"3e38\" ry=\"1e-30\"/>");
    refused("<rect width=\"3e38\" height=\"9\" rx=\"1e38\" ry=\"1\"/>");
    refused("<g font-size=\"1e30\"><ellipse rx=\"9em\" ry=\"1e-9\"/></g>");
    let pie = "<path d=\"M50 40L50 0A40 40 0 1 1 10 40.000000000000006z\" fill=\"red\"/>";
    assert_eq!(color(&drawn(&svg(pie)).unwrap(), 0.6, 0.6), RED);
    let round = "<ellipse cx=\"50%\" cy=\"3em\" rx=\"40%\" ry=\"2em\" fill=\"red\"/>";
    assert_eq!(color(&drawn(&svg(round)).unwrap(), 0.5, 0.5), RED);
}
