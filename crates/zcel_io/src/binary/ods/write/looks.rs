//! The styles of a workbook as OpenDocument has them: Excel's cell styles
//! are named styles in `styles.xml`, and each way a cell, column, row or
//! sheet looks is an automatic style in `content.xml` that says how it is
//! not like the named one.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::rc::Rc;

use super::super::super::model::attr;
use super::super::super::source::is_set;
use super::super::super::xml::Node;
use super::{inches, numbers, xml_text};
use crate::styles::Palette;

/// What a cell's style can set, each always in the same place.
const CELL: [&str; 14] = [
    "fo:background-color",
    "fo:border-left",
    "fo:border-right",
    "fo:border-top",
    "fo:border-bottom",
    "style:diagonal-bl-tr",
    "style:diagonal-tl-br",
    "style:vertical-align",
    "css3t:vertical-justify",
    "fo:wrap-option",
    "style:shrink-to-fit",
    "style:rotation-angle",
    "style:direction",
    "style:cell-protect",
];
/// The alignment along the line, which is said all together: where a cell
/// has another one than its named style, none of it is the named one's.
const LINE: [&str; 6] = [
    "style:text-align-source",
    "style:repeat-content",
    "fo:text-align",
    "css3t:text-justify",
    "fo:margin-left",
    "style:writing-mode",
];
const TEXT: [&str; 10] = [
    "fo:color",
    "style:font-name",
    "fo:font-size",
    "fo:font-weight",
    "fo:font-style",
    "style:text-underline",
    "style:text-line-through",
    "style:text-position",
    "style:text-outline",
    "fo:text-shadow",
];

/// What a cell looks like: the values of the lists above and the code of
/// its number format.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Look {
    cell: [String; CELL.len()],
    line: [String; LINE.len()],
    text: [String; TEXT.len()],
    code: Rc<str>,
}

pub(super) struct Styles {
    palette: Palette,
    fonts: Vec<Node>,
    fills: Vec<Node>,
    borders: Vec<Node>,
    formats: Vec<Node>,
    conditional: Vec<Node>,
    codes: HashMap<u32, Rc<str>>,
    /// The named styles: each one's name in the file and its look.
    named: Vec<(String, Look)>,
    shown: Vec<String>,
    normal: usize,
    looks: HashMap<u32, Rc<Look>>,
    data: BTreeMap<usize, String>,
    data_names: HashMap<Rc<str>, String>,
    faces: BTreeMap<String, Option<&'static str>>,
    /// The automatic styles, as they come up.
    automatic: String,
    cells: HashMap<(u32, usize), Rc<str>>,
    /// The conditions cells can have, each a list of `<style:map>`.
    conditions: Vec<String>,
    others: HashMap<String, String>,
    counts: HashMap<&'static str, usize>,
    /// Styles that conditions apply, by the look they give.
    applied: Vec<(String, String)>,
    /// A fill or line that has no form here.
    pub lost: bool,
    /// Gradients, dashes, arrowheads and pictures that fill, which styles
    /// of shapes name: each by all but its name.
    drawn: Drawn,
    lists: HashMap<String, String>,
}

/// Gradients and the like by all but their names, and as they are written.
#[derive(Default)]
pub(super) struct Drawn(HashMap<String, String>, String);

impl Drawn {
    pub(super) fn xml(self) -> String {
        self.1
    }
}

fn number_of(node: &Node, name: &str) -> usize {
    node.get(name).and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// `<b/>` and its kin: there and not turned off.
fn on(node: &Node, name: &str) -> bool {
    node.child(name).is_some_and(|n| is_set(n, "val", true))
}

/// A name as XML may have one: anything that is no letter or digit by its
/// number, and so is the start of one that could be an automatic style's.
fn encoded(name: &str) -> String {
    let mut out = String::new();
    let automatic = name == "Default"
        || (name.ends_with(|c: char| c.is_ascii_digit())
            && name.trim_end_matches(|c: char| c.is_ascii_digit()).len() <= 2);
    for (i, c) in name.chars().enumerate() {
        let plain = c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit());
        if plain && !(i == 0 && automatic) {
            out.push(c);
        } else {
            let _ = write!(out, "_{:x}_", u32::from(c));
        }
    }
    out
}

impl Styles {
    pub(super) fn new(xml: &str, sheet: &Node, theme: Option<&str>) -> Self {
        let list = |name: &str, of: &str| -> Vec<Node> {
            sheet
                .child(name)
                .map(|l| l.all(of).cloned().collect())
                .unwrap_or_default()
        };
        let codes = list("numFmts", "numFmt")
            .iter()
            .map(|f| {
                let code = f.get("formatCode").unwrap_or("General");
                (number_of(f, "numFmtId") as u32, Rc::from(code))
            })
            .collect();
        let mut out = Self {
            palette: Palette::new(xml, theme),
            fonts: list("fonts", "font"),
            fills: list("fills", "fill"),
            borders: list("borders", "border"),
            formats: list("cellXfs", "xf"),
            conditional: list("dxfs", "dxf"),
            codes,
            named: Vec::new(),
            shown: Vec::new(),
            normal: 0,
            looks: HashMap::new(),
            data: BTreeMap::new(),
            data_names: HashMap::new(),
            faces: BTreeMap::new(),
            automatic: String::new(),
            cells: HashMap::new(),
            conditions: vec![String::new()],
            others: HashMap::new(),
            counts: HashMap::new(),
            applied: Vec::new(),
            lost: false,
            drawn: Drawn::default(),
            lists: HashMap::new(),
        };
        out.data_style(&Rc::from("General"));
        let names = list("cellStyles", "cellStyle");
        for (i, xf) in list("cellStyleXfs", "xf").iter().enumerate() {
            let known = names.iter().find(|n| number_of(n, "xfId") == i);
            let shown = known.and_then(|n| n.get("name")).map(str::to_owned);
            if known.is_some_and(|n| n.get("builtinId") == Some("0")) {
                out.normal = i;
            }
            let look = out.look_of(xf);
            let shown = shown.unwrap_or_else(|| format!("Style {i}"));
            out.named.push((encoded(&shown), look));
            out.shown.push(shown);
        }
        if out.named.is_empty() {
            let look = out.look_of(&Node::default());
            out.named.push(("Default".into(), look));
            out.shown.push("Normal".into());
        }
        out.named[out.normal].0 = "Default".into();
        out
    }

    fn color(&self, node: Option<&Node>) -> Option<String> {
        let attrs = node?.tag.attrs.iter().cloned().collect();
        let color = self.palette.color(&attrs)?;
        Some(format!("#{:06X}", color.to_rgb()))
    }

    /// The code of a number format.
    fn code(&self, id: u32) -> Rc<str> {
        self.codes.get(&id).cloned().unwrap_or_else(|| {
            crate::layout::builtin_format(id)
                .unwrap_or("General")
                .into()
        })
    }

    /// The colour a fill shows, `None` for no fill at all.
    fn fill(&mut self, fill: &Node, conditional: bool) -> Option<String> {
        if fill.child("gradientFill").is_some() {
            self.lost = true;
            return None;
        }
        let pattern = fill.child("patternFill")?;
        let kind = pattern.get("patternType");
        match kind {
            Some("none") => None,
            // A condition's fill is behind its pattern, whatever that is.
            Some("solid") | None if conditional => self
                .color(pattern.child("bgColor"))
                .or_else(|| self.color(pattern.child("fgColor"))),
            Some("solid") => self
                .color(pattern.child("fgColor"))
                .or_else(|| Some("#000000".into())),
            None => None,
            _ => {
                self.lost = true;
                None
            }
        }
    }

    fn side(&self, side: Option<&Node>) -> String {
        let line = side.and_then(|s| s.get("style")).unwrap_or("none");
        let line = match line {
            "thin" => "thin solid",
            "medium" => "medium solid",
            "thick" => "thick solid",
            "hair" => "0.25pt solid",
            "double" => "thin double",
            "dashed" => "thin dashed",
            "mediumDashed" => "medium dashed",
            "dotted" => "thin dotted",
            "dashDot" => "thin dash-dot",
            "mediumDashDot" | "slantDashDot" => "medium dash-dot",
            "dashDotDot" => "thin dash-dot-dot",
            "mediumDashDotDot" => "medium dash-dot-dot",
            _ => return "none".into(),
        };
        let color = self.color(side.and_then(|s| s.child("color")));
        format!("{line} {}", color.as_deref().unwrap_or("#000000"))
    }

    /// The values of a font, in the order of [`TEXT`].
    pub(super) fn font(&mut self, font: &Node) -> [String; TEXT.len()] {
        let value = |name: &str| font.child(name).and_then(|n| n.get("val"));
        let family = value("name")
            .or_else(|| value("rFont"))
            .unwrap_or("Calibri")
            .to_owned();
        let kind = match value("family") {
            Some("1") => Some("roman"),
            Some("2") => Some("swiss"),
            Some("3") => Some("modern"),
            Some("4") => Some("script"),
            Some("5") => Some("decorative"),
            _ => None,
        };
        let known = self.faces.entry(family.clone()).or_insert(kind);
        *known = known.or(kind);
        let underline = match font.child("u") {
            None => "none",
            Some(u) => match u.get("val") {
                Some("none") => "none",
                Some("double" | "doubleAccounting") => "double",
                _ => "single",
            },
        };
        let set =
            |name: &str, yes: &str, no: &str| if on(font, name) { yes } else { no }.to_owned();
        [
            self.color(font.child("color"))
                .unwrap_or_else(|| "#000000".into()),
            family,
            format!("{}pt", value("sz").unwrap_or("11")),
            set("b", "bold", "normal"),
            set("i", "italic", "normal"),
            underline.into(),
            set("strike", "solid", "none"),
            match value("vertAlign") {
                Some("superscript") => "33%",
                Some("subscript") => "-33%",
                _ => "0%",
            }
            .into(),
            set("outline", "true", "false"),
            set("shadow", "1pt 1pt", "none"),
        ]
    }

    fn look_of(&mut self, xf: &Node) -> Look {
        let empty = Node::default();
        let at = |list: &[Node], name: &str| list.get(number_of(xf, name)).cloned();
        let font = at(&self.fonts, "fontId").unwrap_or_default();
        let fill = at(&self.fills, "fillId").unwrap_or_default();
        let border = at(&self.borders, "borderId").unwrap_or_default();
        let alignment = xf.child("alignment").unwrap_or(&empty);
        let protection = xf.child("protection").unwrap_or(&empty);
        let shown = self.fill(&fill, false);
        let side = |name: &str| self.side(border.child(name));
        let diagonal = |name: &str| {
            if is_set(&border, name, false) {
                side("diagonal")
            } else {
                "none".into()
            }
        };
        let turn = number_of(alignment, "textRotation");
        let vertical = alignment.get("vertical").unwrap_or("bottom");
        let cell = [
            shown.unwrap_or_else(|| "transparent".into()),
            side("left"),
            side("right"),
            side("top"),
            side("bottom"),
            diagonal("diagonalUp"),
            diagonal("diagonalDown"),
            match vertical {
                "top" => "top",
                "center" => "middle",
                "justify" | "distributed" => "justify",
                _ => "automatic",
            }
            .into(),
            if vertical == "distributed" {
                "distribute"
            } else {
                "auto"
            }
            .into(),
            if is_set(alignment, "wrapText", false) {
                "wrap"
            } else {
                "no-wrap"
            }
            .into(),
            is_set(alignment, "shrinkToFit", false).to_string(),
            match turn {
                0..=90 => turn,
                91..=180 => 450 - turn,
                _ => 0,
            }
            .to_string(),
            if turn == 255 { "ttb" } else { "ltr" }.into(),
            match (
                is_set(protection, "locked", true),
                is_set(protection, "hidden", false),
            ) {
                (true, false) => "protected",
                (true, true) => "protected formula-hidden",
                (false, false) => "none",
                (false, true) => "formula-hidden",
            }
            .into(),
        ];
        let horizontal = alignment.get("horizontal").unwrap_or("general");
        let indent = number_of(alignment, "indent");
        let line = [
            if horizontal == "general" {
                "value-type"
            } else {
                "fix"
            }
            .into(),
            (horizontal == "fill").to_string(),
            match horizontal {
                "center" | "centerContinuous" => "center",
                "right" => "end",
                "justify" | "distributed" => "justify",
                _ => "start",
            }
            .into(),
            if horizontal == "distributed" {
                "distribute"
            } else {
                "auto"
            }
            .into(),
            // Three spaces' width each, as Excel has it.
            format!("{}cm", (indent as f64 * 353.).round() / 1000.),
            match alignment.get("readingOrder") {
                Some("1") => "lr-tb",
                Some("2") => "rl-tb",
                _ => "page",
            }
            .into(),
        ];
        Look {
            cell,
            line,
            text: self.font(&font),
            code: self.code(number_of(xf, "numFmtId") as u32),
        }
    }

    fn look(&mut self, format: u32) -> Rc<Look> {
        if let Some(look) = self.looks.get(&format) {
            return look.clone();
        }
        let xf = self.formats.get(format as usize).cloned();
        let look = Rc::new(self.look_of(&xf.unwrap_or_default()));
        self.looks.insert(format, look.clone());
        look
    }

    /// The code cells of the format show their numbers with.
    pub(super) fn code_of(&mut self, format: u32) -> Rc<str> {
        self.look(format).code.clone()
    }

    /// The font of cells of the format.
    pub(super) fn font_of(&mut self, format: u32) -> [String; TEXT.len()] {
        self.look(format).text.clone()
    }

    fn data_style(&mut self, code: &Rc<str>) -> String {
        if let Some(name) = self.data_names.get(code) {
            return name.clone();
        }
        let n = self.data.len();
        let name = format!("N{n}");
        self.data.insert(n, numbers::styles(code, &name));
        self.data_names.insert(code.clone(), name.clone());
        name
    }

    /// The elements that make `look` out of `base`.
    fn sets(look: &Look, base: Option<&Look>) -> String {
        let mut cell = String::new();
        for (i, name) in CELL.iter().enumerate() {
            let usual = matches!(*name, "css3t:vertical-justify") && look.cell[i] == "auto";
            if base.is_none_or(|b| b.cell[i] != look.cell[i]) && !(base.is_none() && usual) {
                cell += &attr(name, &look.cell[i]);
            }
        }
        let mut paragraph = String::new();
        if base.is_none_or(|b| b.line != look.line) {
            for (name, value) in LINE.iter().zip(&look.line) {
                // Text that follows the value has no side of its own.
                let general = look.line[0] == "value-type";
                match *name {
                    "style:text-align-source" | "style:repeat-content" => {
                        cell += &attr(name, value);
                    }
                    "fo:text-align" if general => {}
                    "css3t:text-justify" if value == "auto" => {}
                    _ => paragraph += &attr(name, value),
                }
            }
        }
        let mut out = String::new();
        if !cell.is_empty() {
            let _ = write!(out, "<style:table-cell-properties{cell}/>");
        }
        if !paragraph.is_empty() {
            let _ = write!(out, "<style:paragraph-properties{paragraph}/>");
        }
        out + &text_properties(&look.text, base.map(|b| &b.text))
    }

    /// The name of the style of cells of the format `format` with the
    /// conditions `conditions`.
    pub(super) fn cell(&mut self, format: u32, conditions: usize) -> Rc<str> {
        if let Some(name) = self.cells.get(&(format, conditions)) {
            return name.clone();
        }
        let parent = self
            .formats
            .get(format as usize)
            .map_or(self.normal, |xf| number_of(xf, "xfId"));
        let parent = if parent < self.named.len() {
            parent
        } else {
            self.normal
        };
        let look = self.look(format);
        let (base_name, base) = self.named[parent].clone();
        let mut inner = Self::sets(&look, Some(&base));
        inner += &self.conditions[conditions];
        let name: Rc<str> = if inner.is_empty() && look.code == base.code {
            base_name.into()
        } else {
            let data = self.data_style(&look.code);
            let name = format!("ce{}", self.cells.len() + 1);
            let _ = write!(
                self.automatic,
                r#"<style:style style:name="{name}" style:family="table-cell" style:parent-style-name="{base_name}" style:data-style-name="{data}">{inner}</style:style>"#
            );
            name.into()
        };
        self.cells.insert((format, conditions), name.clone());
        name
    }

    /// Conditions cells may have, given as `<style:map>` elements, by the
    /// number [`Self::cell`] takes.
    pub(super) fn conditions(&mut self, maps: String) -> usize {
        if let Some(at) = self.conditions.iter().position(|m| *m == maps) {
            return at;
        }
        self.conditions.push(maps);
        self.conditions.len() - 1
    }

    /// An automatic style of another kind: `family`, with `inside` in it
    /// and `more` among its attributes.
    pub(super) fn other(
        &mut self,
        prefix: &'static str,
        family: &str,
        more: &str,
        inside: &str,
    ) -> String {
        let xml = format!(r#" style:family="{family}"{more}>{inside}</style:style>"#);
        if let Some(name) = self.others.get(&xml) {
            return name.clone();
        }
        let count = self.counts.entry(prefix).or_default();
        *count += 1;
        let name = format!("{prefix}{count}");
        let _ = write!(self.automatic, r#"<style:style style:name="{name}"{xml}"#);
        self.others.insert(xml, name.clone());
        name
    }

    /// The name of what styles of shapes have by its name alone, such as
    /// `<draw:gradient`: `rest` is what comes after the name, the end
    /// included.
    pub(super) fn drawn(&mut self, tag: &str, name: Option<&str>, rest: &str) -> String {
        let key = format!("{tag}{}{rest}", name.unwrap_or_default());
        if let Some(name) = self.drawn.0.get(&key) {
            return name.clone();
        }
        let name = match name {
            Some(name) => name.to_owned(),
            None => format!("d{}", self.drawn.0.len() + 1),
        };
        let _ = write!(self.drawn.1, r#"<{tag} draw:name="{name}"{rest}"#);
        self.drawn.0.insert(key, name.clone());
        name
    }

    /// Starts over with what styles of shapes name, for a document of its
    /// own, and gives what there was.
    pub(super) fn take_drawn(&mut self) -> Drawn {
        std::mem::take(&mut self.drawn)
    }

    pub(super) fn put_drawn(&mut self, drawn: Drawn) {
        self.drawn = drawn;
    }

    /// The style of a list, of what is in it.
    pub(super) fn list(&mut self, inside: &str) -> String {
        if let Some(name) = self.lists.get(inside) {
            return name.clone();
        }
        let name = format!("L{}", self.lists.len() + 1);
        let _ = write!(
            self.automatic,
            r#"<text:list-style style:name="{name}">{inside}</text:list-style>"#
        );
        self.lists.insert(inside.to_owned(), name.clone());
        name
    }

    /// Lists the font `family` among those of the file.
    pub(super) fn face(&mut self, family: &str) {
        self.faces.entry(family.to_owned()).or_insert(None);
    }

    /// The style of text in the font `font`.
    pub(super) fn text(&mut self, font: &Node, base: Option<&[String; TEXT.len()]>) -> String {
        let font = self.font(font);
        let inside = text_properties(&font, base);
        self.other("T", "text", "", &inside)
    }

    /// The name of the style a condition applies, from its place among
    /// the workbook's.
    pub(super) fn applied(&mut self, place: usize) -> String {
        let dxf = self.conditional.get(place).cloned().unwrap_or_default();
        self.applied_look(&dxf)
    }

    pub(super) fn applied_look(&mut self, dxf: &Node) -> String {
        let mut cell = String::new();
        if let Some(border) = dxf.child("border") {
            for (name, side) in [
                ("fo:border-left", "left"),
                ("fo:border-right", "right"),
                ("fo:border-top", "top"),
                ("fo:border-bottom", "bottom"),
            ] {
                if border.child(side).is_some_and(|s| s.get("style").is_some()) {
                    cell += &attr(name, self.side(border.child(side)));
                }
            }
        }
        if let Some(color) = dxf.child("fill").and_then(|f| self.fill(f, true)) {
            cell += &attr("fo:background-color", color);
        }
        let mut inside = String::new();
        if !cell.is_empty() {
            let _ = write!(inside, "<style:table-cell-properties{cell}/>");
        }
        if let Some(font) = dxf.child("font") {
            let values = self.font(font);
            let mut text = String::new();
            for (i, tag) in ["color", "", "", "b", "i", "u", "strike"]
                .iter()
                .enumerate()
            {
                if !tag.is_empty() && font.child(tag).is_some() {
                    text += &text_attributes(i, &values[i]);
                }
            }
            if !text.is_empty() {
                let _ = write!(inside, "<style:text-properties{text}/>");
            }
        }
        let mut data = String::new();
        if let Some(code) = dxf.child("numFmt").and_then(|n| n.get("formatCode")) {
            data = attr("style:data-style-name", self.data_style(&code.into()));
        }
        let xml = format!(r#" style:family="table-cell"{data}>{inside}</style:style>"#);
        if let Some((name, _)) = self.applied.iter().find(|(_, x)| *x == xml) {
            return name.clone();
        }
        let name = format!("cf{}", self.applied.len() + 1);
        self.applied.push((name.clone(), xml));
        name
    }

    /// `<office:font-face-decls>`, which both parts have.
    pub(super) fn faces(&self) -> String {
        let mut out = String::from("<office:font-face-decls>");
        for (family, kind) in &self.faces {
            let name = xml_text(family);
            let quoted = if family.contains([' ', ',']) {
                format!("&apos;{name}&apos;")
            } else {
                name.clone()
            };
            let _ = write!(
                out,
                r#"<style:font-face style:name="{name}" svg:font-family="{quoted}""#
            );
            if let Some(kind) = kind {
                out += &attr("style:font-family-generic", kind);
            }
            out += "/>";
        }
        out + "</office:font-face-decls>"
    }

    pub(super) fn automatic(&self) -> &str {
        &self.automatic
    }

    /// What `<office:styles>` holds. The last thing to be asked for: what
    /// comes up later is not in it.
    pub(super) fn named(&mut self) -> String {
        let mut own = String::new();
        let normal = self.named[self.normal].1.clone();
        let mut order: Vec<usize> = (0..self.named.len()).collect();
        // The one all others start from is the first.
        order.swap(0, self.normal);
        for i in order {
            let (name, look) = self.named[i].clone();
            let data = self.data_style(&look.code);
            let first = i == self.normal;
            let _ = write!(own, r#"<style:style style:name="{name}""#);
            if !first && name != self.shown[i] {
                own += &attr("style:display-name", &self.shown[i]);
            }
            own += r#" style:family="table-cell""#;
            if !first {
                own += r#" style:parent-style-name="Default""#;
            }
            own += &attr("style:data-style-name", data);
            own.push('>');
            own += &Self::sets(&look, (!first).then_some(&normal));
            own += "</style:style>";
        }
        for (name, xml) in &self.applied {
            let _ = write!(own, r#"<style:style style:name="{name}"{xml}"#);
        }
        let data: String = self.data.values().map(String::as_str).collect();
        data + &self.drawn.1 + &own
    }

    /// The attributes a sheet's columns are styled by. `width` is in
    /// characters.
    pub(super) fn column(&mut self, width: f64, page_break: bool) -> String {
        // Excel cuts it to parts of 256 of a character.
        let width = inches((width * 256. + 0.02) / 256. * 7. / 96.);
        let inside = format!(
            r#"<style:table-column-properties fo:break-before="{}" style:column-width="{width}"/>"#,
            if page_break { "page" } else { "auto" }
        );
        self.other("co", "table-column", "", &inside)
    }

    pub(super) fn row(&mut self, height: f64, custom: bool, page_break: bool) -> String {
        let inside = format!(
            r#"<style:table-row-properties style:row-height="{height}pt" style:use-optimal-row-height="{}" fo:break-before="{}"/>"#,
            !custom,
            if page_break { "page" } else { "auto" }
        );
        self.other("ro", "table-row", "", &inside)
    }

    /// The theme's colours, in the order styles count them.
    pub(super) fn theme<const N: usize>(&self) -> [u32; N] {
        std::array::from_fn(|i| {
            let theme = [("theme".to_owned(), i.to_string())].into();
            self.palette.color(&theme).map_or(0, |c| c.to_rgb())
        })
    }

    pub(super) fn tab_color(&self, node: Option<&Node>) -> Option<String> {
        self.color(node)
    }
}

/// `<style:text-properties>` with what is not as in `base`.
fn text_properties(font: &[String; TEXT.len()], base: Option<&[String; TEXT.len()]>) -> String {
    let mut out = String::new();
    for (i, value) in font.iter().enumerate() {
        if base.is_none_or(|b| b[i] != *value) {
            out += &text_attributes(i, value);
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("<style:text-properties{out}/>")
}

/// The attributes for one of [`TEXT`], for all kinds of writing where
/// they are apart.
fn text_attributes(i: usize, value: &str) -> String {
    let value = xml_text(value);
    match TEXT[i] {
        name @ ("style:font-name" | "fo:font-size" | "fo:font-weight" | "fo:font-style") => {
            let own = name.split_once(':').map_or(name, |(_, own)| own);
            format!(
                r#" {name}="{value}" style:{own}-asian="{value}" style:{own}-complex="{value}""#
            )
        }
        "style:text-underline" => match value.as_str() {
            "none" => {
                r#" style:text-underline-style="none" style:text-underline-type="none""#.into()
            }
            kind => {
                format!(r#" style:text-underline-style="solid" style:text-underline-type="{kind}""#)
            }
        },
        "style:text-line-through" => format!(
            r#" style:text-line-through-style="{value}" style:text-line-through-type="{}""#,
            if value == "none" { "none" } else { "single" }
        ),
        name => attr(name, value),
    }
}
