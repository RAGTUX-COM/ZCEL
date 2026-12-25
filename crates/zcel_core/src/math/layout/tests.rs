use super::*;
use crate::print::ApproxMeasure;

const SIZE: f64 = 20.;

fn setting(math_font: Option<&'static str>) -> Setting<'static> {
    Setting {
        measure: &ApproxMeasure,
        size: SIZE,
        color: Rgba::BLACK,
        math_font,
        text_font: "Body",
    }
}

fn r(text: &str) -> Element {
    Element::Run(Run::new(text))
}

fn laid(row: Row, display: bool) -> Laid {
    let equation = Equation {
        display,
        row,
        ..Equation::default()
    };
    lay_out(&equation, &setting(None))
}

/// The pieces of text drawn: what, where its baseline starts, its size.
fn texts(laid: &Laid) -> Vec<(String, f64, f64, f32)> {
    let texts = laid.marks.iter().filter_map(|m| match m {
        Mark::Text {
            text, font, place, ..
        } => Some((text.clone(), place.e, place.f, font.size)),
        _ => None,
    });
    texts.collect()
}

/// The box around the paths drawn: left, top, right, bottom.
fn paths(laid: &Laid) -> Vec<[f64; 4]> {
    let boxes = laid.marks.iter().filter_map(|m| match m {
        Mark::Fill { path, .. } | Mark::Stroke { path, .. } => {
            let points = path.iter().flat_map(|s| match *s {
                Segment::Move(p) | Segment::Line(p) => vec![p],
                Segment::Cubic(_, _, p) => vec![p],
                Segment::Close => vec![],
            });
            Some(
                points.fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
                    [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]
                }),
            )
        }
        _ => None,
    });
    boxes.collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn frac(num: Row, den: Row) -> Element {
    Element::Fraction {
        kind: FractionKind::Bar,
        num,
        den,
    }
}

fn sup(base: Row, sup: Row) -> Element {
    Element::Script {
        base,
        sub: None,
        sup: Some(sup),
        before: false,
    }
}

#[test]
fn a_fraction_is_set_about_the_axis() {
    let display = laid(vec![frac(vec![r("a")], vec![r("bcd")])], true);
    let (axis, thick) = (AXIS * SIZE, RULE * SIZE);
    // The bar lies on the axis, as wide as the wider of the two and a
    // little more.
    let [bar] = paths(&display)[..] else {
        panic!("{:?}", display.marks);
    };
    assert!(near(bar[1], -axis - thick / 2.) && near(bar[3], -axis + thick / 2.));
    assert!(near(bar[2] - bar[0], 3. * 10. + 0.06 * SIZE));
    let [num, den] = &texts(&display)[..] else {
        panic!("{:?}", display.marks);
    };
    // Both in the middle of it, their baselines as far from this one as
    // Excel sets them, which keeps both off the bar.
    assert!(near(num.1 + 5., (bar[0] + bar[2]) / 2.));
    assert!(near(den.1 + 15., (bar[0] + bar[2]) / 2.));
    assert!(near(num.2, -0.76 * SIZE));
    assert!(near(den.2, 0.675 * SIZE));
    assert!(den.2 - TALL * SIZE > bar[3] + 2. * thick);
    assert!(near(display.ascent, (0.76 + X_HEIGHT) * SIZE));
    assert!(near(display.width, bar[2] - bar[0] + 0.12 * SIZE));
    // In a display its parts are of the full size; in a line of text
    // they are as small as scripts, and nearer the bar.
    assert_eq!((num.3, den.3), (20., 20.));
    let inline = laid(vec![frac(vec![r("a")], vec![r("bcd")])], false);
    let sizes: Vec<f32> = texts(&inline).iter().map(|t| t.3).collect();
    assert_eq!(sizes, [14.6, 14.6]);
    assert!(inline.ascent < display.ascent && inline.width < display.width);
    // A fraction in a fraction of a display is of the full size too, a
    // little nearer its bar.
    let nested = laid(
        vec![frac(vec![frac(vec![r("a")], vec![r("b")])], vec![r("c")])],
        true,
    );
    let sizes: Vec<f32> = texts(&nested).iter().map(|t| t.3).collect();
    assert_eq!(sizes, [20., 20., 20.]);
    let [a, b, _] = &texts(&nested)[..] else {
        panic!("{:?}", nested.marks);
    };
    assert!(b.2 - a.2 < den.2 - num.2);
    // A fraction with no bar draws none.
    let no_bar = Element::Fraction {
        kind: FractionKind::NoBar,
        num: vec![r("n")],
        den: vec![r("k")],
    };
    assert!(paths(&laid(vec![no_bar], true)).is_empty());
}

#[test]
fn scripts_are_smaller_raised_and_lowered() {
    let both = Element::Script {
        base: vec![r("x")],
        sub: Some(vec![r("i")]),
        sup: Some(vec![r("2")]),
        before: false,
    };
    let set = laid(vec![both], true);
    let [base, up, down] = &texts(&set)[..] else {
        panic!("{:?}", set.marks);
    };
    assert_eq!(
        (base.0.as_str(), base.1, base.2, base.3),
        ("x", 0., 0., 20.)
    );
    assert_eq!((up.0.as_str(), up.3), ("2", 14.6));
    assert_eq!((down.0.as_str(), down.3), ("i", 14.6));
    // Both begin where the base ends; one is above the baseline, one
    // below, and they keep off each other.
    assert!(near(up.1, 10.) && near(down.1, 10.));
    assert!(up.2 <= -0.36 * SIZE && down.2 >= 0.18 * SIZE);
    let between = (down.2 - TALL * 14.6) - (up.2 + 0.01 * 14.6);
    assert!(between >= 4. * RULE * SIZE - 1e-6);
    assert!(near(set.width, 10. + 7.3 + 0.05 * SIZE));
    // A script of a script is smaller again, and nothing is smaller than
    // that.
    let tower = sup(
        vec![r("a")],
        vec![sup(vec![r("b")], vec![sup(vec![r("c")], vec![r("d")])])],
    );
    let sizes: Vec<f32> = texts(&laid(vec![tower], true))
        .iter()
        .map(|t| t.3)
        .collect();
    assert_eq!(sizes, [20., 14.6, 12., 12.]);
    // Scripts before the base end where it begins.
    let before = Element::Script {
        base: vec![r("x")],
        sub: Some(vec![r("ab")]),
        sup: Some(vec![r("c")]),
        before: true,
    };
    let set = laid(vec![before], true);
    let at = |text: &str| texts(&set).into_iter().find(|t| t.0 == text).unwrap();
    assert!(near(at("ab").1, 0.) && near(at("c").1, 7.3));
    assert!(near(at("x").1, 14.6 + 0.05 * SIZE));
}

#[test]
fn a_sum_has_its_limits_under_and_over_in_a_display_only() {
    let sum = |op: char| Element::Nary {
        op,
        under_over: None,
        sub: Some(vec![r("jk")]),
        sup: Some(vec![r("n")]),
        body: vec![r("i")],
    };
    let display = laid(vec![sum('∑')], true);
    let at = |set: &Laid, text: &str| texts(set).into_iter().find(|t| t.0 == text).unwrap();
    // The sign is drawn nearly twice as large, the limits in the middle
    // under and over it.
    let sign = at(&display, "∑");
    assert_eq!(sign.3, 36.);
    let (under, over) = (at(&display, "jk"), at(&display, "n"));
    assert!(under.2 > 0. && over.2 < 0.);
    let middle = |t: &(String, f64, f64, f32)| t.1 + t.0.chars().count() as f64 * 7.3 / 2.;
    assert!(near(middle(&under), middle(&over)));
    assert!(near(middle(&under), sign.1 + 9.));
    // In a line of text, and for an integral anywhere, they are scripts.
    let inline = laid(vec![sum('∑')], false);
    assert_eq!(at(&inline, "∑").3, 20.);
    assert!(at(&inline, "jk").1 >= at(&inline, "∑").1 + 10.);
    let integral = laid(vec![sum('∫')], true);
    assert_eq!(at(&integral, "∫").3, 40.);
    assert!(at(&integral, "n").1 >= at(&integral, "∫").1 + 20.);
    // What it ranges over follows.
    assert!(at(&display, "i").1 > at(&display, "jk").1);
    assert!(display.ascent > inline.ascent);
}

#[test]
fn delimiters_and_radicals_grow_with_what_they_hold() {
    let delimited = |part: Row| Element::Delimited {
        open: Some('('),
        close: Some(']'),
        separator: '|',
        parts: vec![part],
    };
    // About a letter they are the font's own.
    let small = laid(vec![delimited(vec![r("x")])], true);
    let drawn: Vec<String> = texts(&small).into_iter().map(|t| t.0).collect();
    assert_eq!(drawn, ["(", "x", "]"]);
    assert!(paths(&small).is_empty());
    // About a fraction they are paths as tall as it, as far above the
    // axis as below.
    let inner = frac(vec![r("a")], vec![frac(vec![r("b")], vec![r("c")])]);
    let alone = laid(vec![inner.clone()], true);
    let tall = laid(vec![delimited(vec![inner])], true);
    let boxes = paths(&tall);
    let (open, close) = (boxes[0], boxes[boxes.len() - 1]);
    assert!(texts(&tall).iter().all(|t| t.0 != "(" && t.0 != "]"));
    let axis = AXIS * SIZE;
    for delimiter in [open, close] {
        assert!(near(-axis - delimiter[1], delimiter[3] + axis));
        assert!(delimiter[1] <= -alone.ascent && delimiter[3] >= alone.descent);
    }
    assert!(open[2] <= close[0] && near(tall.ascent, -open[1]));
    assert!(tall.width > alone.width + 0.6 * SIZE);
    // A radical's bar lies over all of what is under it, and its sign
    // reaches from above that to its foot.
    let root = Element::Radical {
        degree: Some(vec![r("3")]),
        body: vec![frac(vec![r("a")], vec![r("b")])],
    };
    let set = laid(vec![root], true);
    let body = laid(vec![frac(vec![r("a")], vec![r("b")])], true);
    let sign = paths(&set)[0];
    assert!(sign[1] < -body.ascent && sign[3] >= body.descent - RULE * SIZE);
    assert!(near(sign[2], set.width) && set.width > body.width + 0.5 * SIZE);
    let degree = texts(&set).into_iter().find(|t| t.0 == "3").unwrap();
    assert_eq!(degree.3, 12.);
    assert!(degree.2 < 0. && degree.1 < 0.33 * SIZE);
}

/// Words over an arrow: the arrow is on the line, and a brace is not.
#[test]
fn an_arrow_is_on_the_line_and_its_words_are_not() {
    let group = |mark, on_line| Element::GroupChar {
        mark,
        over: false,
        on_line,
        body: vec![r("x")],
    };
    let line_of = |row: Row| {
        let laid = laid(row, true);
        let x = texts(&laid).into_iter().find(|t| t.0 == "x");
        (x.unwrap().2, laid.ascent, laid.descent)
    };
    let (alone, ascent, _) = line_of(vec![r("x")]);
    let (braced, _, _) = line_of(vec![group('⏟', false)]);
    assert!(near(braced, alone));
    let (over, high, low) = line_of(vec![group('→', true)]);
    let (under, _, deep) = line_of(vec![group('→', false)]);
    assert!(near(under, alone) && over < alone - 2., "{over} {alone}");
    assert!(high > ascent + 2. && low < deep);
}

#[test]
fn matrices_and_arrays_are_set_in_columns() {
    let matrix = Element::Matrix {
        rows: vec![
            vec![vec![r("a")], vec![r("bbb")]],
            vec![vec![r("ccc")], vec![r("d")]],
        ],
        places: false,
    };
    let set = laid(vec![matrix], true);
    let at = |set: &Laid, text: &str| texts(set).into_iter().find(|t| t.0 == text).unwrap();
    // Each cell in the middle of its column, the columns apart.
    assert!(near(at(&set, "a").1, 10.) && near(at(&set, "ccc").1, 0.));
    assert!(near(at(&set, "bbb").1, 30. + 0.8 * SIZE));
    assert!(near(at(&set, "d").1, 30. + 0.8 * SIZE + 10.));
    assert!(near(set.width, 60. + 0.8 * SIZE));
    // The rows one under another, the whole about the axis.
    assert!(at(&set, "a").2 < at(&set, "ccc").2);
    assert!(near(set.ascent - AXIS * SIZE, set.descent + AXIS * SIZE));
    // Equations one under another meet at their marks.
    let array = Element::Array {
        rows: vec![vec![r("x+1&=2")], vec![r("y&=345")]],
    };
    let set = laid(vec![array], true);
    let ends = |text: &str| {
        let t = at(&set, text);
        t.1 + t.0.chars().count() as f64 * 10.
    };
    assert!(near(ends("1"), ends("y")));
    assert!(near(at(&set, "2").1, at(&set, "345").1));
}

#[test]
fn signs_have_the_space_of_mathematics_about_them() {
    let at = |set: &Laid, text: &str| texts(set).into_iter().find(|t| t.0 == text).unwrap();
    let sum = laid(vec![r("a+b=c,d")], true);
    assert!(near(at(&sum, "+").1, 10. + MEDIUM * SIZE));
    assert!(near(at(&sum, "b").1, 20. + 2. * MEDIUM * SIZE));
    assert!(near(at(&sum, "=").1, 30. + (2. * MEDIUM + THICK) * SIZE));
    assert!(near(
        at(&sum, "d").1,
        60. + (2. * MEDIUM + 2. * THICK + THIN) * SIZE
    ));
    // A sign with nothing before it is the sign of what follows, and a
    // hyphen is drawn as a minus.
    let minus = laid(vec![r("-x=-y")], true);
    let drawn: Vec<String> = texts(&minus).into_iter().map(|t| t.0).collect();
    assert_eq!(drawn, ["−", "x", "=", "−", "y"]);
    assert!(near(at(&minus, "x").1, 10.) && near(at(&minus, "y").1, 40. + 2. * THICK * SIZE));
    // Scripts are set tight.
    let script = laid(vec![sup(vec![r("x")], vec![r("a+b")])], true);
    assert!(near(at(&script, "+").1 - at(&script, "a").1, 7.3));
}

#[test]
fn letters_are_the_math_fonts_or_the_text_fonts_in_italics() {
    let equation = Equation {
        row: vec![
            r("x𝑦2"),
            Element::Run(Run {
                text: "sin".into(),
                style: Style::plain(),
            }),
            Element::Run(Run {
                text: "R".into(),
                style: Style {
                    face: Face::DoubleStruck,
                    ..Style::default()
                },
            }),
        ],
        ..Equation::default()
    };
    let fonts = |laid: &Laid| -> Vec<(String, String, bool)> {
        let texts = laid.marks.iter().filter_map(|m| match m {
            Mark::Text { text, font, .. } => Some((text.clone(), font.family.clone(), font.italic)),
            _ => None,
        });
        texts.collect()
    };
    // With a font of mathematics every letter is the character Unicode
    // has for it, upright in that font.
    let with = lay_out(&equation, &setting(Some("Cambria Math")));
    assert_eq!(
        fonts(&with),
        [
            ("𝑥𝑦2".to_owned(), "Cambria Math".to_owned(), false),
            ("sin".to_owned(), "Cambria Math".to_owned(), false),
            ("ℝ".to_owned(), "Cambria Math".to_owned(), false),
        ]
    );
    // Without one the italic letters are the text font's italics, and
    // what the font may have besides is asked of it.
    let without = lay_out(&equation, &setting(None));
    assert_eq!(
        fonts(&without),
        [
            ("xy".to_owned(), "Body".to_owned(), true),
            ("2".to_owned(), "Body".to_owned(), false),
            ("sin".to_owned(), "Body".to_owned(), false),
            ("ℝ".to_owned(), "Body".to_owned(), false),
        ]
    );
    assert!(math_font(&ApproxMeasure).is_none());
}

#[test]
fn an_equation_of_any_depth_or_length_is_set() {
    // Deeper than any file is read, as only code can nest them.
    let mut deep = vec![r("x")];
    for _ in 0..400 {
        deep = vec![frac(deep, vec![r("y")])];
    }
    let set = laid(deep, true);
    assert!(set.width.is_finite() && set.ascent.is_finite() && set.descent.is_finite());
    assert!(set.marks.len() <= 3 * (MAX_DEPTH + 2));
    let mut deep = vec![r("x")];
    for _ in 0..400 {
        deep = vec![Element::Delimited {
            open: Some('('),
            close: Some(')'),
            separator: '|',
            parts: vec![vec![Element::Radical {
                degree: None,
                body: deep,
            }]],
        }];
    }
    assert!(laid(deep, false).ascent.is_finite());
    // Long, and with nothing in it.
    let long: Row = (0..20_000).map(|_| r("a+")).collect();
    assert!(near(
        laid(long, true).width,
        20_000. * (20. + 2. * MEDIUM * SIZE)
    ));
    let empty = laid(Vec::new(), true);
    assert!(empty.width > 0. && empty.marks.len() == 1);
    let holes = laid(vec![frac(Vec::new(), Vec::new())], true);
    assert_eq!(holes.marks.len(), 3);
}

/// How many places a caret has in a row: one before each letter and each
/// structure, and one at the end.
fn places(row: &Row) -> usize {
    let units: usize = (row.iter())
        .map(|e| match e {
            Element::Run(run) => run.text.chars().count(),
            _ => 1,
        })
        .sum();
    units + 1
}

#[test]
fn every_row_says_where_a_caret_stands_in_it() {
    let fraction = Element::Fraction {
        kind: FractionKind::Bar,
        num: vec![r("x+1")],
        den: vec![],
    };
    let set = laid(vec![r("ab"), fraction, r("c")], true);
    let row = |n: usize| set.rows.iter().find(|r| r.row == n).unwrap();
    assert_eq!(set.rows.len(), 3);
    // The whole: before a, b, the fraction and c, and at the end.
    let whole = row(0);
    assert_eq!(whole.stops.len(), 5);
    assert!(whole.stops.windows(2).all(|w| w[0] < w[1]), "{whole:?}");
    assert!(near(whole.stops[0], 0.) && near(whole.stops[4], set.width));
    assert!(near(whole.x, 0.) && near(whole.y, 0.));
    // The numerator is above the baseline, within the fraction; the sign
    // in it has its space before it.
    let (num, den) = (row(1), row(2));
    assert_eq!(num.stops.len(), 4);
    assert!(num.y < 0. && den.y > 0.);
    assert!(num.x >= whole.stops[2] && num.x + num.stops[3] <= whole.stops[3]);
    assert!(num.stops[1] > num.stops[0] && num.stops[2] > num.stops[1]);
    // The empty denominator has one place, in its square.
    assert_eq!(den.stops.len(), 1);
    assert!(den.x + den.stops[0] > whole.stops[2] && den.x + den.stops[0] < whole.stops[3]);
    // A caret is as tall as a letter at least.
    assert!(den.ascent > 0. && whole.ascent >= TALL * SIZE);

    // An equation with nothing in it has the one place.
    let empty = laid(Row::new(), true);
    assert_eq!(empty.rows.len(), 1);
    assert_eq!(empty.rows[0].stops.len(), 1);
}

#[test]
fn every_row_of_every_structure_has_its_places() {
    let cases = [
        "a/b+x_i^2",
        "√(3&x)+√y",
        "∑_(i=1)^n▒i^2 +∫_0^1▒x",
        "(a+b)/[c,d]",
        "■(a&b@c&d)",
        "█(a&=b+c@d&=e)",
        "x̂+¯(ab)+▁y",
        "lim┬(n→∞) a_n",
        "sin⁡x+(_1^2)X",
        "□(a)+▭(b)+⟡(c)",
        "⏞(a+b)+a┴b",
        "x′+a∕b+a⁄b+a¦b",
        "█(a/b&=√c@x&=■(p&q))",
    ];
    for display in [true, false] {
        for case in cases {
            let equation = Equation {
                display,
                row: linear::build(case),
                ..Equation::default()
            };
            let set = lay_out(&equation, &setting(None));
            for (n, of) in equation.rows().iter().enumerate() {
                let found: Vec<&RowBox> = set.rows.iter().filter(|r| r.row == n).collect();
                let [found] = found[..] else {
                    panic!("{case}: row {n} {of:?} is there {} times", found.len());
                };
                assert_eq!(found.stops.len(), places(of), "{case}: row {n} {of:?}");
                assert!(
                    found.stops.windows(2).all(|w| w[0] <= w[1]),
                    "{case}: row {n} {found:?}"
                );
                assert!(found.x >= -0.01 && found.x <= set.width + 0.01, "{case}");
            }
        }
    }
}
