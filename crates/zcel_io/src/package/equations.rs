//! Equations in the text of shapes (`a14:m` holding `m:oMathPara` or
//! `m:oMath`), read into the trees of `zcel_core::math`. A save writes an
//! equation back as it was read, so what is not modelled here is only not
//! drawn.

use zcel_core::math::{
    Element, Equation, Face, FractionKind, Justify, MAX_DEPTH, MAX_ELEMENTS, Row, Run, Style,
};

use crate::charts::Node;

/// The equation an `a14:m` holds; `None` when it holds none.
pub(super) fn read(holder: &Node) -> Option<Equation> {
    let mut left = MAX_ELEMENTS;
    if let Some(paragraph) = holder.child("oMathPara") {
        let justify = match paragraph.child("oMathParaPr").and_then(|p| p.val("jc")) {
            Some("left") => Justify::Left,
            Some("right") => Justify::Right,
            Some("center") => Justify::Center,
            _ => Justify::CenterGroup,
        };
        let mut rows: Vec<Row> = paragraph
            .all("oMath")
            .map(|math| row(math, 0, &mut left))
            .collect();
        return Some(Equation {
            display: true,
            justify,
            // Several equations in one paragraph stand one under another.
            row: match rows.len() {
                0 => return None,
                1 => rows.remove(0),
                _ => vec![Element::Array { rows }],
            },
        });
    }
    let math = holder.child("oMath")?;
    Some(Equation {
        display: false,
        justify: Justify::default(),
        row: row(math, 0, &mut left),
    })
}

/// What says how the equation's text looks: the first DrawingML run
/// properties in it.
pub(super) fn look(holder: &Node) -> Option<&Node> {
    fn find(node: &Node, depth: usize) -> Option<&Node> {
        if node.name == "rPr" && (node.attr("sz").is_some() || node.attr("lang").is_some()) {
            return Some(node);
        }
        if depth > 4 * MAX_DEPTH {
            return None;
        }
        node.children.iter().find_map(|c| find(c, depth + 1))
    }
    find(holder, 0)
}

/// Whether a property that is on when it is only named is on.
fn on(props: Option<&Node>, name: &str) -> bool {
    props
        .and_then(|p| p.child(name))
        .is_some_and(|c| !matches!(c.attr("val"), Some("0" | "off" | "false")))
}

/// The character a property names; `None` when it names none, `default`
/// when it is not there.
fn character(props: Option<&Node>, name: &str, default: char) -> Option<char> {
    match props.and_then(|p| p.child(name)) {
        Some(c) => c.attr("val").and_then(|v| v.chars().next()),
        None => Some(default),
    }
}

/// The argument `name` of a structure.
fn arg(node: &Node, name: &str, depth: usize, left: &mut usize) -> Row {
    node.child(name)
        .map(|n| row(n, depth + 1, left))
        .unwrap_or_default()
}

fn row(node: &Node, depth: usize, left: &mut usize) -> Row {
    let mut out = Row::new();
    if depth > MAX_DEPTH {
        return out;
    }
    for child in &node.children {
        if *left == 0 {
            break;
        }
        let props = child.child(&format!("{}Pr", child.name));
        let mut arg = |name: &str| arg(child, name, depth, left);
        let element = match child.name.as_str() {
            "r" => Element::Run(run(child)),
            "f" => Element::Fraction {
                kind: match props.and_then(|p| p.val("type")) {
                    Some("skw") => FractionKind::Skewed,
                    Some("lin") => FractionKind::Linear,
                    Some("noBar") => FractionKind::NoBar,
                    _ => FractionKind::Bar,
                },
                num: arg("num"),
                den: arg("den"),
            },
            "sSub" | "sSup" | "sSubSup" | "sPre" => Element::Script {
                base: arg("e"),
                sub: (child.name != "sSup").then(|| arg("sub")),
                sup: (child.name != "sSub").then(|| arg("sup")),
                before: child.name == "sPre",
            },
            "rad" => Element::Radical {
                // A degree shown and not yet typed is a place to type in.
                degree: (!on(props, "degHide")).then(|| arg("deg")),
                body: arg("e"),
            },
            "nary" => Element::Nary {
                op: character(props, "chr", '∫').unwrap_or('∫'),
                under_over: props
                    .and_then(|p| p.val("limLoc"))
                    .map(|loc| loc == "undOvr"),
                sub: (!on(props, "subHide")).then(|| arg("sub")),
                sup: (!on(props, "supHide")).then(|| arg("sup")),
                body: arg("e"),
            },
            "d" => Element::Delimited {
                open: character(props, "begChr", '('),
                close: character(props, "endChr", ')'),
                separator: character(props, "sepChr", '|').unwrap_or('|'),
                parts: child.all("e").map(|e| row(e, depth + 1, left)).collect(),
            },
            "m" => Element::Matrix {
                rows: child
                    .all("mr")
                    .map(|r| r.all("e").map(|e| row(e, depth + 1, left)).collect())
                    .collect(),
                places: !on(props, "plcHide"),
            },
            "acc" => Element::Accent {
                mark: character(props, "chr", '\u{302}').unwrap_or('\u{302}'),
                body: arg("e"),
            },
            "bar" => Element::Bar {
                over: props.and_then(|p| p.val("pos")) == Some("top"),
                body: arg("e"),
            },
            "groupChr" => Element::GroupChar {
                mark: character(props, "chr", '⏟').unwrap_or('⏟'),
                over: props.and_then(|p| p.val("pos")) == Some("top"),
                body: arg("e"),
            },
            "limLow" | "limUpp" => Element::Limit {
                over: child.name == "limUpp",
                base: arg("e"),
                limit: arg("lim"),
            },
            "func" => Element::Function {
                name: arg("fName"),
                body: arg("e"),
            },
            "eqArr" => Element::Array {
                rows: child.all("e").map(|e| row(e, depth + 1, left)).collect(),
            },
            "box" => Element::Box(arg("e")),
            "borderBox" => Element::Border {
                body: arg("e"),
                hidden: ["hideTop", "hideBot", "hideLeft", "hideRight"].map(|n| on(props, n)),
                strikes: ["strikeH", "strikeV", "strikeBLTR", "strikeTLBR"].map(|n| on(props, n)),
            },
            "phant" => Element::Phantom {
                body: arg("e"),
                show: props.and_then(|p| p.child("show")).is_none() || on(props, "show"),
                zero: ["zeroWid", "zeroAsc", "zeroDesc"].map(|n| on(props, n)),
            },
            _ => continue,
        };
        *left = left.saturating_sub(1);
        out.push(element);
    }
    out
}

fn run(node: &Node) -> Run {
    let mut style = Style::default();
    // The properties of mathematics and of DrawingML are both `rPr`; only
    // the first has these children.
    for props in node.all("rPr") {
        style.normal |= on(Some(props), "nor");
        style.literal |= on(Some(props), "lit");
        match props.val("sty") {
            Some("p") => (style.bold, style.italic) = (false, false),
            Some("b") => (style.bold, style.italic) = (true, false),
            Some("i") => (style.bold, style.italic) = (false, true),
            Some("bi") => (style.bold, style.italic) = (true, true),
            _ => {}
        }
        style.face = match props.val("scr") {
            Some("script") => Face::Script,
            Some("fraktur") => Face::Fraktur,
            Some("double-struck") => Face::DoubleStruck,
            Some("sans-serif") => Face::SansSerif,
            Some("monospace") => Face::Monospace,
            _ => style.face,
        };
    }
    let text = node.child("t").map_or_else(String::new, |t| {
        // A placeholder is a field in the text.
        let field = t.child("fld").and_then(|f| f.child("t"));
        format!("{}{}", t.text, field.map_or("", |f| f.text.as_str()))
    });
    Run { text, style }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

    fn equation(inner: &str) -> Equation {
        let xml = format!(r#"<a14:m xmlns:m="{M}">{inner}</a14:m>"#);
        let root = Node::parse(&xml).unwrap();
        read(&root.children[0]).unwrap()
    }

    /// Makes `gallery.txt` of zcel_core from the lines
    /// `tools/excel_equation/galleries.py` wrote: each equation as zcel
    /// reads it, spelled on one line.
    #[test]
    #[ignore = "a tool: needs ZCEL_EQUATION_LINES and ZCEL_EQUATION_OUT"]
    fn the_galleries_are_written() {
        use zcel_core::math::edit;

        let lines = std::fs::read_to_string(std::env::var("ZCEL_EQUATION_LINES").unwrap());
        let mut out = String::new();
        for line in lines.unwrap().lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let (kept, omml) = match fields[0] {
                "S" => (&fields[..5], fields[5]),
                "B" => (&fields[..2], fields[2]),
                _ => {
                    out.push_str(line);
                    out.push('\n');
                    continue;
                }
            };
            let root = Node::parse(omml).unwrap();
            let equation = read(&root).or_else(|| read(&root.children[0])).unwrap();
            // Runs alike that follow each other are one on the line.
            let line = edit::encode(&equation.row);
            let spelled = edit::spelled(&line);
            assert_eq!(edit::unspelled(&spelled), line);
            assert_eq!(edit::encode(&edit::decode(&line)), line);
            out.push_str(&format!("{}\t{spelled}\n", kept.join("\t")));
        }
        std::fs::write(std::env::var("ZCEL_EQUATION_OUT").unwrap(), out).unwrap();
    }

    #[test]
    fn structures_are_read_with_what_they_leave_unsaid() {
        let read = equation(
            r#"<m:oMathPara><m:oMathParaPr><m:jc m:val="left"/></m:oMathParaPr><m:oMath>
            <m:d><m:e><m:r><m:t>a</m:t></m:r></m:e><m:e/></m:d>
            <m:d><m:dPr><m:begChr m:val="["/><m:endChr m:val=""/></m:dPr><m:e/></m:d>
            <m:nary><m:naryPr><m:supHide m:val="on"/><m:subHide m:val="off"/></m:naryPr><m:sub/><m:sup/><m:e/></m:nary>
            <m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e/></m:rad>
            <m:r><m:rPr><m:sty m:val="bi"/><m:scr m:val="fraktur"/></m:rPr><a:rPr sz="1100"/><m:t>g</m:t></m:r>
            </m:oMath></m:oMathPara>"#,
        );
        assert!(read.display);
        assert_eq!(read.justify, Justify::Left);
        assert_eq!(
            read.row,
            [
                Element::Delimited {
                    open: Some('('),
                    close: Some(')'),
                    separator: '|',
                    parts: vec![vec![Element::Run(Run::new("a"))], vec![]],
                },
                Element::Delimited {
                    open: Some('['),
                    close: None,
                    separator: '|',
                    parts: vec![vec![]],
                },
                Element::Nary {
                    op: '∫',
                    under_over: None,
                    sub: Some(vec![]),
                    sup: None,
                    body: vec![],
                },
                Element::Radical {
                    degree: None,
                    body: vec![],
                },
                Element::Run(Run {
                    text: "g".into(),
                    style: Style {
                        bold: true,
                        italic: true,
                        face: Face::Fraktur,
                        ..Style::default()
                    },
                }),
            ]
        );
    }

    #[test]
    fn what_is_nested_or_goes_on_without_end_is_left_out() {
        // Fractions in fractions, deeper than any equation is.
        let deep = 60;
        let nested = "<m:f><m:num>".repeat(deep) + &"</m:num><m:den/></m:f>".repeat(deep);
        let read = equation(&format!("<m:oMath>{nested}</m:oMath>"));
        let mut depth = 0;
        let mut at = &read.row;
        while let Some(Element::Fraction { num, .. }) = at.first() {
            depth += 1;
            at = num;
        }
        assert_eq!(depth, MAX_DEPTH + 1);
        let many = "<m:r><m:t>x</m:t></m:r>".repeat(MAX_ELEMENTS + 50);
        let read = equation(&format!("<m:oMath>{many}</m:oMath>"));
        assert_eq!(read.len(), MAX_ELEMENTS);
    }
}
