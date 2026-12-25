//! An equation written as Excel writes one (`a14:m` holding `m:oMathPara`
//! or `m:oMath`): every structure with its properties in the order of the
//! schema, every run with the look of the text it is in and the font of
//! mathematics beside what mathematics says of it.

use zcel_core::math::{
    Element as Math, Equation, Face, FractionKind, Justify, Row, Run, Style, from_alphabet,
};

use super::super::escape;
use super::mend::Pool;
use super::tree::{Element, Item};

pub(super) const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// The font Excel sets equations in, as it names it.
fn font() -> Element {
    Element::new("a:latin")
        .with("typeface", "Cambria Math")
        .with("panose", "02040503050406030204")
        .with("pitchFamily", "18")
        .with("charset", "0")
}

/// The look of an equation's runs from that of the text it is typed in
/// (`a:rPr` or `a:endParaRPr`): its language, size and colour, in the
/// font of mathematics.
pub(super) fn look_from(text: Option<&Element>) -> Element {
    let mut look = Element::new("a:rPr");
    if let Some(text) = text {
        for key in ["lang", "sz"] {
            if let Some(value) = text.tag.get(key) {
                look.tag.set(key, escape(&value));
            }
        }
        let fills = text.items.iter().filter_map(Item::element);
        let fills = fills.filter(|e| matches!(e.name(), "solidFill" | "gradFill" | "noFill"));
        look.items.extend(fills.cloned().map(Item::Element));
    }
    look.tag.set("i", "1");
    look.holding(font())
}

fn child(name: &str) -> Element {
    Element::new(&format!("m:{name}"))
}

fn value(name: &str, value: impl Into<String>) -> Element {
    child(name).with("m:val", escape(&value.into()))
}

pub(super) struct Writer<'a> {
    /// How the runs and signs look.
    pub look: &'a Element,
    /// What was taken out of an equation, which is put in again as it was
    /// where it is in what is written.
    pub pool: Option<&'a Pool<'a>>,
}

/// The first run properties of DrawingML in an equation.
pub(super) fn first_look(element: &Element) -> Option<&Element> {
    let mut children = element.items.iter().filter_map(Item::element);
    children.find_map(|c| {
        if c.tag.name == "a:rPr" {
            Some(c)
        } else {
            first_look(c)
        }
    })
}

/// The letters that may be in one run, as Excel parts them: those of the
/// mathematical alphabets by themselves, Latin ones and Greek ones too. It
/// parts a run that has both when it reads one, and loses half of the
/// letter after the place (it writes a lone surrogate, which no reader of
/// XML takes). So it is whatever the run's style.
pub(super) fn kind_of(c: char) -> u8 {
    match from_alphabet(c) {
        None => 0,
        Some((plain, _)) if plain.is_ascii() => 1,
        Some(_) => 2,
    }
}

/// Whether the letters of a run in `style` lean, as DrawingML has it.
pub(super) fn slant(style: Style) -> &'static str {
    if style.italic && !style.normal {
        "1"
    } else {
        "0"
    }
}

/// What mathematics says of a run in `style`; empty for the usual one.
pub(super) fn props_of(style: Style) -> Element {
    let mut props = child("rPr");
    if style.literal {
        props = props.holding(child("lit"));
    }
    if style.normal {
        return props.holding(child("nor"));
    }
    let face = match style.face {
        Face::Roman => None,
        Face::Script => Some("script"),
        Face::Fraktur => Some("fraktur"),
        Face::DoubleStruck => Some("double-struck"),
        Face::SansSerif => Some("sans-serif"),
        Face::Monospace => Some("monospace"),
    };
    if let Some(face) = face {
        props = props.holding(value("scr", face));
    }
    let sty = match (style.bold, style.italic) {
        (false, true) => None,
        (false, false) => Some("p"),
        (true, false) => Some("b"),
        (true, true) => Some("bi"),
    };
    if let Some(sty) = sty {
        props = props.holding(value("sty", sty));
    }
    props
}

/// What says that a matrix has `count` columns.
pub(super) fn columns(count: usize) -> Element {
    let props = child("mcPr")
        .holding(value("count", count.to_string()))
        .holding(value("mcJc", "center"));
    child("mcs").holding(child("mc").holding(props))
}

/// The element `equation` is in a paragraph, its runs looking as `look`
/// (see [`look_from`]) says.
pub(super) fn written(equation: &Equation, look: &Element) -> Element {
    let writer = Writer { look, pool: None };
    let mut math = child("oMath");
    writer.row(&equation.row, &mut math);
    let holder = Element::new("a14:m");
    if !equation.display {
        return holder.holding(math.with("xmlns:m", M));
    }
    let mut paragraph = child("oMathPara").with("xmlns:m", M);
    let justify = match equation.justify {
        Justify::CenterGroup => None,
        Justify::Center => Some("center"),
        Justify::Left => Some("left"),
        Justify::Right => Some("right"),
    };
    if let Some(justify) = justify {
        paragraph = paragraph.holding(child("oMathParaPr").holding(value("jc", justify)));
    }
    holder.holding(paragraph.holding(math))
}

impl Writer<'_> {
    /// The properties every structure ends with: the look of its signs.
    fn control(&self) -> Element {
        child("ctrlPr").holding(self.look.clone())
    }

    fn row(&self, row: &Row, into: &mut Element) {
        if let Some(pool) = self.pool {
            into.items.extend(pool.row(row, self.look));
            return;
        }
        for element in row {
            match element {
                Math::Run(run) => self.run(run, into),
                other => into.items.push(Item::Element(self.structure(other))),
            }
        }
    }

    /// An argument of a structure.
    fn arg(&self, name: &str, row: &Row) -> Element {
        let mut out = child(name);
        self.row(row, &mut out);
        out
    }

    /// A run, in the pieces [`kind_of`] has.
    pub fn run(&self, run: &Run, into: &mut Element) {
        let props = props_of(run.style);
        let mut look = self.look.clone();
        if slant(run.style) == "0" {
            look.tag.set("i", "0");
        }
        let mut rest = run.text.as_str();
        while let Some(first) = rest.chars().next() {
            let kind = kind_of(first);
            let end = rest
                .char_indices()
                .find(|(_, c)| kind_of(*c) != kind)
                .map_or(rest.len(), |(i, _)| i);
            let mut out = child("r");
            if !props.items.is_empty() {
                out = out.holding(props.clone());
            }
            let mut text = child("t");
            text.items.push(Item::Raw(escape(&rest[..end])));
            into.items
                .push(Item::Element(out.holding(look.clone()).holding(text)));
            rest = &rest[end..];
        }
    }

    pub fn structure(&self, element: &Math) -> Element {
        let on = |name: &str| value(name, "on");
        match element {
            Math::Run(_) => child("r"),
            Math::Fraction { kind, num, den } => {
                let mut props = child("fPr");
                let kind = match kind {
                    FractionKind::Bar => None,
                    FractionKind::Skewed => Some("skw"),
                    FractionKind::Linear => Some("lin"),
                    FractionKind::NoBar => Some("noBar"),
                };
                if let Some(kind) = kind {
                    props = props.holding(value("type", kind));
                }
                child("f")
                    .holding(props.holding(self.control()))
                    .holding(self.arg("num", num))
                    .holding(self.arg("den", den))
            }
            Math::Script {
                base,
                sub,
                sup,
                before,
            } => {
                let name = match (before, sub, sup) {
                    (true, ..) => "sPre",
                    (false, Some(_), Some(_)) => "sSubSup",
                    (false, Some(_), None) => "sSub",
                    (false, None, _) => "sSup",
                };
                let props = child(&format!("{name}Pr")).holding(self.control());
                let empty = Row::new();
                let sub_of = || self.arg("sub", sub.as_ref().unwrap_or(&empty));
                let sup_of = || self.arg("sup", sup.as_ref().unwrap_or(&empty));
                let out = child(name).holding(props);
                match name {
                    "sPre" => out
                        .holding(sub_of())
                        .holding(sup_of())
                        .holding(self.arg("e", base)),
                    "sSubSup" => out
                        .holding(self.arg("e", base))
                        .holding(sub_of())
                        .holding(sup_of()),
                    "sSub" => out.holding(self.arg("e", base)).holding(sub_of()),
                    _ => out.holding(self.arg("e", base)).holding(sup_of()),
                }
            }
            Math::Radical { degree, body } => {
                let mut props = child("radPr");
                if degree.is_none() {
                    props = props.holding(on("degHide"));
                }
                let empty = Row::new();
                child("rad")
                    .holding(props.holding(self.control()))
                    .holding(self.arg("deg", degree.as_ref().unwrap_or(&empty)))
                    .holding(self.arg("e", body))
            }
            Math::Nary {
                op,
                under_over,
                sub,
                sup,
                body,
            } => {
                let mut props = child("naryPr");
                if *op != '∫' {
                    props = props.holding(value("chr", op.to_string()));
                }
                if let Some(under_over) = under_over {
                    let place = if *under_over { "undOvr" } else { "subSup" };
                    props = props.holding(value("limLoc", place));
                }
                if sub.is_none() {
                    props = props.holding(on("subHide"));
                }
                if sup.is_none() {
                    props = props.holding(on("supHide"));
                }
                let empty = Row::new();
                child("nary")
                    .holding(props.holding(self.control()))
                    .holding(self.arg("sub", sub.as_ref().unwrap_or(&empty)))
                    .holding(self.arg("sup", sup.as_ref().unwrap_or(&empty)))
                    .holding(self.arg("e", body))
            }
            Math::Delimited {
                open,
                close,
                separator,
                parts,
            } => {
                let mut props = child("dPr");
                let of = |c: &Option<char>| c.map(String::from).unwrap_or_default();
                if *open != Some('(') {
                    props = props.holding(value("begChr", of(open)));
                }
                if *separator != '|' {
                    props = props.holding(value("sepChr", separator.to_string()));
                }
                if *close != Some(')') {
                    props = props.holding(value("endChr", of(close)));
                }
                let mut out = child("d").holding(props.holding(self.control()));
                for part in parts {
                    out = out.holding(self.arg("e", part));
                }
                out
            }
            Math::Matrix { rows, places } => {
                let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
                let mut props = child("mPr");
                if !places {
                    props = props.holding(on("plcHide"));
                }
                let props = props
                    .holding(self::columns(columns))
                    .holding(self.control());
                let mut out = child("m").holding(props);
                for cells in rows {
                    let mut row = child("mr");
                    for cell in cells {
                        row = row.holding(self.arg("e", cell));
                    }
                    out = out.holding(row);
                }
                out
            }
            Math::Accent { mark, body } => child("acc")
                .holding(
                    child("accPr")
                        .holding(value("chr", mark.to_string()))
                        .holding(self.control()),
                )
                .holding(self.arg("e", body)),
            Math::Bar { over, body } => child("bar")
                .holding(
                    child("barPr")
                        .holding(value("pos", if *over { "top" } else { "bot" }))
                        .holding(self.control()),
                )
                .holding(self.arg("e", body)),
            Math::GroupChar {
                mark,
                over,
                on_line,
                body,
            } => {
                let side = |top: bool| if top { "top" } else { "bot" };
                let (pos, lay) = (side(*over), side(over == on_line));
                child("groupChr")
                    .holding(
                        child("groupChrPr")
                            .holding(value("chr", mark.to_string()))
                            .holding(value("pos", pos))
                            .holding(value("vertJc", lay))
                            .holding(self.control()),
                    )
                    .holding(self.arg("e", body))
            }
            Math::Limit { over, base, limit } => {
                let name = if *over { "limUpp" } else { "limLow" };
                child(name)
                    .holding(child(&format!("{name}Pr")).holding(self.control()))
                    .holding(self.arg("e", base))
                    .holding(self.arg("lim", limit))
            }
            Math::Function { name, body } => child("func")
                .holding(child("funcPr").holding(self.control()))
                .holding(self.arg("fName", name))
                .holding(self.arg("e", body)),
            Math::Array { rows } => {
                let mut out = child("eqArr").holding(child("eqArrPr").holding(self.control()));
                for row in rows {
                    out = out.holding(self.arg("e", row));
                }
                out
            }
            Math::Box(body) => child("box")
                .holding(child("boxPr").holding(self.control()))
                .holding(self.arg("e", body)),
            Math::Border {
                body,
                hidden,
                strikes,
            } => {
                let mut props = child("borderBoxPr");
                let names = ["hideTop", "hideBot", "hideLeft", "hideRight"];
                for (name, _) in names.iter().zip(hidden).filter(|(_, h)| **h) {
                    props = props.holding(on(name));
                }
                let names = ["strikeH", "strikeV", "strikeBLTR", "strikeTLBR"];
                for (name, _) in names.iter().zip(strikes).filter(|(_, s)| **s) {
                    props = props.holding(on(name));
                }
                child("borderBox")
                    .holding(props.holding(self.control()))
                    .holding(self.arg("e", body))
            }
            Math::Phantom { body, show, zero } => {
                let mut props = child("phantPr");
                if !show {
                    props = props.holding(value("show", "off"));
                }
                let names = ["zeroWid", "zeroAsc", "zeroDesc"];
                for (name, _) in names.iter().zip(zero).filter(|(_, z)| **z) {
                    props = props.holding(on(name));
                }
                child("phant")
                    .holding(props.holding(self.control()))
                    .holding(self.arg("e", body))
            }
        }
    }
}
