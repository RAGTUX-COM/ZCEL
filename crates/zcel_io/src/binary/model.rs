//! What both binary formats say of fonts, fills, borders, formats and
//! cells, each written as the XML an .xlsx file has for it.

use std::fmt::Write;

use zcel_core::{CellRange, CellRef};

use super::formula::number;
use crate::package::escape;
use crate::rich::escape_excel;

/// The namespaces of the parts written here.
pub(super) const MAIN: &str = r#"xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
pub(super) const DECLARATION: &str =
    "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// ` name="value"`.
/// A line break or a tab is written by its number, since one written as
/// it is reads as a space, and what XML has no way to write is left out,
/// since with it the whole part cannot be read.
pub(super) fn attr(name: &str, value: impl std::fmt::Display) -> String {
    let mut value = escape(&value.to_string());
    let unsaid = |c: char| c < ' ' || matches!(c, '\u{FFFE}' | '\u{FFFF}');
    if value.contains(unsaid) {
        value = value
            .chars()
            .filter_map(|c| match c {
                '\n' => Some("&#10;".to_owned()),
                '\t' => Some("&#9;".to_owned()),
                '\r' => Some("&#13;".to_owned()),
                c if unsaid(c) => None,
                c => Some(c.to_string()),
            })
            .collect();
    }
    format!(" {name}=\"{value}\"")
}

/// The attribute when it is set, as `1`.
pub(super) fn flag(name: &str, set: bool) -> String {
    if set { attr(name, 1) } else { String::new() }
}

/// Text as an attribute or a formula has it, its control characters
/// escaped as Excel does.
pub(super) fn text_value(text: &str) -> String {
    escape(&escape_excel(text, &['\t', '\n', '\r']))
}

/// The cells of rows `r1` to `r2` and columns `c1` to `c2`, put into the
/// sheet should they run off it.
pub(super) fn range_text(r1: u32, r2: u32, c1: u32, c2: u32) -> String {
    let at = |row: u32, col: u32| {
        CellRef::new(
            row.min(zcel_core::MAX_ROWS - 1),
            col.min(zcel_core::MAX_COLS - 1),
        )
    };
    CellRange::new(at(r1, c1), at(r2, c2)).to_string()
}

/// A colour, as `<color>` and its kin say it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(super) enum Color {
    #[default]
    None,
    Auto,
    Indexed(u32),
    /// Red, green and blue.
    Rgb([u8; 3]),
    /// A place in the theme and how much lighter or darker, -1 to 1.
    Theme(u32, f64),
}

impl Color {
    pub(super) fn xml(self, tag: &str) -> String {
        match self {
            Self::None => String::new(),
            Self::Auto => format!(r#"<{tag} auto="1"/>"#),
            Self::Indexed(i) => format!(r#"<{tag} indexed="{i}"/>"#),
            Self::Rgb([r, g, b]) => format!(r#"<{tag} rgb="FF{r:02X}{g:02X}{b:02X}"/>"#),
            Self::Theme(i, 0.) => format!(r#"<{tag} theme="{i}"/>"#),
            Self::Theme(i, tint) => format!(r#"<{tag} theme="{i}" tint="{tint}"/>"#),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Font {
    /// In twentieths of a point.
    pub size: u16,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub outline: bool,
    pub shadow: bool,
    pub underline: u8,
    /// 1 for superscript, 2 for subscript.
    pub vertical: u16,
    pub family: u8,
    pub charset: u8,
    pub color: Color,
    /// 1 for the theme's headings font, 2 for its body font.
    pub scheme: u8,
    pub name: String,
}

/// `<u>` for the number both formats have for an underline.
pub(super) fn underline_xml(value: u16) -> String {
    match value {
        0 => r#"<u val="none"/>"#.into(),
        1 => "<u/>".into(),
        2 => r#"<u val="double"/>"#.into(),
        33 => r#"<u val="singleAccounting"/>"#.into(),
        34 => r#"<u val="doubleAccounting"/>"#.into(),
        _ => String::new(),
    }
}

impl Font {
    /// The font as `tag` with its name as `name`: `<font>` and `<name>`
    /// among the styles, `<rPr>` and `<rFont>` in rich text.
    pub(super) fn xml(&self, tag: &str, name: &str) -> String {
        let mut out = format!("<{tag}>");
        for (set, element) in [
            (self.bold, "<b/>"),
            (self.italic, "<i/>"),
            (self.strike, "<strike/>"),
            (self.outline, "<outline/>"),
            (self.shadow, "<shadow/>"),
        ] {
            if set {
                out += element;
            }
        }
        if self.underline != 0 {
            out += &underline_xml(self.underline.into());
        }
        match self.vertical {
            1 => out += r#"<vertAlign val="superscript"/>"#,
            2 => out += r#"<vertAlign val="subscript"/>"#,
            _ => {}
        }
        let _ = write!(out, r#"<sz val="{}"/>"#, f64::from(self.size) / 20.);
        out += &self.color.xml("color");
        // Written again for each run of text in the font. Excel's names are
        // of 31 characters at most.
        if self.name.len() <= 255 {
            let _ = write!(out, r#"<{name} val="{}"/>"#, text_value(&self.name));
        }
        if self.family != 0 {
            let _ = write!(out, r#"<family val="{}"/>"#, self.family);
        }
        if self.charset != 0 {
            let _ = write!(out, r#"<charset val="{}"/>"#, self.charset);
        }
        match self.scheme {
            1 => out += r#"<scheme val="major"/>"#,
            2 => out += r#"<scheme val="minor"/>"#,
            _ => {}
        }
        out + &format!("</{tag}>")
    }
}

/// The name of a pattern, by its number.
pub(super) fn pattern_name(pattern: u32) -> &'static str {
    const NAMES: [&str; 19] = [
        "none",
        "solid",
        "mediumGray",
        "darkGray",
        "lightGray",
        "darkHorizontal",
        "darkVertical",
        "darkDown",
        "darkUp",
        "darkGrid",
        "darkTrellis",
        "lightHorizontal",
        "lightVertical",
        "lightDown",
        "lightUp",
        "lightGrid",
        "lightTrellis",
        "gray125",
        "gray0625",
    ];
    NAMES.get(pattern as usize).copied().unwrap_or("none")
}

#[derive(Debug, Clone)]
pub(super) enum Fill {
    Pattern {
        pattern: u32,
        front: Color,
        back: Color,
    },
    Gradient {
        /// From a point outwards, not along a line.
        path: bool,
        degree: f64,
        /// Left, right, top and bottom of the point.
        sides: [f64; 4],
        stops: Vec<(Color, f64)>,
    },
}

impl Fill {
    pub(super) fn xml(&self) -> String {
        match self {
            Self::Pattern {
                pattern,
                front,
                back,
            } => {
                let mut colors = String::new();
                if *pattern != 0 {
                    colors = front.xml("fgColor") + &back.xml("bgColor");
                }
                format!(
                    r#"<fill><patternFill patternType="{}">{colors}</patternFill></fill>"#,
                    pattern_name(*pattern)
                )
            }
            Self::Gradient {
                path,
                degree,
                sides,
                stops,
            } => {
                let mut out = String::from("<fill><gradientFill");
                if *path {
                    out += r#" type="path""#;
                }
                if *degree != 0. {
                    out += &attr("degree", degree);
                }
                for (name, side) in ["left", "right", "top", "bottom"].iter().zip(sides) {
                    if *side != 0. {
                        out += &attr(name, side);
                    }
                }
                out.push('>');
                for (color, position) in stops {
                    let _ = write!(
                        out,
                        r#"<stop position="{position}">{}</stop>"#,
                        color.xml("color")
                    );
                }
                out + "</gradientFill></fill>"
            }
        }
    }
}

/// The name of a border's line, by its number.
pub(super) fn line_name(line: u8) -> Option<&'static str> {
    const NAMES: [&str; 13] = [
        "thin",
        "medium",
        "dashed",
        "dotted",
        "thick",
        "double",
        "hair",
        "mediumDashed",
        "dashDot",
        "mediumDashDot",
        "dashDotDot",
        "mediumDashDotDot",
        "slantDashDot",
    ];
    NAMES.get(usize::from(line.checked_sub(1)?)).copied()
}

/// One side of a border.
pub(super) fn side_xml(side: &str, line: u8, color: Color) -> String {
    match line_name(line) {
        Some(name) => format!(r#"<{side} style="{name}">{}</{side}>"#, color.xml("color")),
        None => format!("<{side}/>"),
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Border {
    /// The diagonal goes down to the right, up to the right.
    pub down: bool,
    pub up: bool,
    /// Left, right, top, bottom and diagonal: each line and its colour.
    pub sides: [(u8, Color); 5],
}

impl Border {
    pub(super) fn xml(&self) -> String {
        let mut out = String::from("<border");
        out += &flag("diagonalUp", self.up);
        out += &flag("diagonalDown", self.down);
        out.push('>');
        for (name, (line, color)) in ["left", "right", "top", "bottom", "diagonal"]
            .iter()
            .zip(self.sides)
        {
            out += &side_xml(name, line, color);
        }
        out + "</border>"
    }
}

/// The name of a horizontal or vertical alignment, by its number; `None`
/// for the one a cell has anyway.
pub(super) fn horizontal_name(value: u16) -> Option<&'static str> {
    [
        "left",
        "center",
        "right",
        "fill",
        "justify",
        "centerContinuous",
        "distributed",
    ]
    .get(usize::from(value.checked_sub(1)?))
    .copied()
}

pub(super) fn vertical_name(value: u16) -> Option<&'static str> {
    match value {
        0 => Some("top"),
        1 => Some("center"),
        3 => Some("justify"),
        4 => Some("distributed"),
        _ => None,
    }
}

/// Which of a format's parts are its own (see [`Xf::applied`]).
pub(super) const NUMBER: u8 = 1;
pub(super) const FONT: u8 = 2;
pub(super) const ALIGNMENT: u8 = 4;
pub(super) const BORDER: u8 = 8;
pub(super) const FILL: u8 = 16;
pub(super) const PROTECTION: u8 = 32;

/// A cell format, or a named style's.
#[derive(Debug, Clone, Default)]
pub(super) struct Xf {
    /// The style a cell's format goes with; `None` for a style's own.
    pub style: Option<u16>,
    pub number: u16,
    pub font: u16,
    pub fill: u16,
    pub border: u16,
    pub rotation: u8,
    pub indent: u8,
    pub horizontal: u16,
    pub vertical: u16,
    pub wrap: bool,
    pub justify_last: bool,
    pub shrink: bool,
    pub reading: u16,
    pub locked: bool,
    pub hidden: bool,
    pub quote: bool,
    pub pivot: bool,
    /// The parts that are the format's own and not its style's; for a
    /// style, the parts it sets.
    pub applied: u8,
}

impl Xf {
    pub(super) fn xml(&self) -> String {
        let mut out = String::from("<xf");
        out += &attr("numFmtId", self.number);
        out += &attr("fontId", self.font);
        out += &attr("fillId", self.fill);
        out += &attr("borderId", self.border);
        if let Some(style) = self.style {
            out += &attr("xfId", style);
        }
        out += &flag("quotePrefix", self.quote);
        out += &flag("pivotButton", self.pivot);
        for (bit, name) in [
            (NUMBER, "applyNumberFormat"),
            (FONT, "applyFont"),
            (FILL, "applyFill"),
            (BORDER, "applyBorder"),
            (ALIGNMENT, "applyAlignment"),
            (PROTECTION, "applyProtection"),
        ] {
            let applied = self.applied & bit != 0;
            // Each is taken as not applied in a cell's format, and as
            // applied in a style's.
            if applied == self.style.is_some() {
                out += &attr(name, u8::from(applied));
            }
        }
        let mut alignment = String::new();
        if let Some(name) = horizontal_name(self.horizontal) {
            alignment += &attr("horizontal", name);
        }
        if let Some(name) = vertical_name(self.vertical) {
            alignment += &attr("vertical", name);
        }
        if self.rotation != 0 {
            alignment += &attr("textRotation", self.rotation);
        }
        alignment += &flag("wrapText", self.wrap);
        if self.indent != 0 {
            alignment += &attr("indent", self.indent);
        }
        alignment += &flag("justifyLastLine", self.justify_last);
        alignment += &flag("shrinkToFit", self.shrink);
        if self.reading != 0 {
            alignment += &attr("readingOrder", self.reading);
        }
        let mut inner = String::new();
        if !alignment.is_empty() {
            let _ = write!(inner, "<alignment{alignment}/>");
        }
        if !self.locked || self.hidden {
            inner += "<protection";
            if !self.locked {
                inner += r#" locked="0""#;
            }
            inner += &flag("hidden", self.hidden);
            inner += "/>";
        }
        if inner.is_empty() {
            out + "/>"
        } else {
            format!("{out}>{inner}</xf>")
        }
    }
}

/// Text and where its fonts change: each place, in UTF-16 units, and the
/// font from there on. `None` is the font of the cell.
#[derive(Debug, Clone, Default)]
pub(super) struct Rich {
    pub text: String,
    pub runs: Vec<(usize, Option<usize>)>,
}

impl Rich {
    /// The runs as `<t>` or `<r>` elements.
    pub(super) fn xml(&self, fonts: &[Font]) -> String {
        let t = |text: &str| {
            let spaced =
                text.starts_with(char::is_whitespace) || text.ends_with(char::is_whitespace);
            let space = if spaced {
                r#" xml:space="preserve""#
            } else {
                ""
            };
            format!("<t{space}>{}</t>", text_value(text))
        };
        if self.runs.is_empty() {
            return t(&self.text);
        }
        let units: Vec<u16> = self.text.encode_utf16().collect();
        let mut out = String::new();
        let first = self.runs[0].0.min(units.len());
        if first > 0 {
            let _ = write!(
                out,
                "<r>{}</r>",
                t(&String::from_utf16_lossy(&units[..first]))
            );
        }
        // Each run starts after the last; one that goes back would say the
        // same text again.
        let mut done = 0;
        for (i, &(start, font)) in self.runs.iter().enumerate() {
            let start = start.max(done);
            let end = self
                .runs
                .get(i + 1)
                .map_or(units.len(), |next| next.0)
                .min(units.len());
            if start >= end {
                continue;
            }
            done = end;
            out += "<r>";
            if let Some(font) = font.and_then(|f| fonts.get(f)) {
                out += &font.xml("rPr", "rFont");
            }
            out += &t(&String::from_utf16_lossy(&units[start..end]));
            out += "</r>";
        }
        out
    }
}

/// The characters a phonetic guide is shown in, by number, and how it
/// stands over its text. Of either the second is the usual one.
pub(super) const GUIDE_KINDS: [&str; 4] = [
    "halfwidthKatakana",
    "fullwidthKatakana",
    "Hiragana",
    "noConversion",
];
pub(super) const GUIDE_PLACES: [&str; 4] = ["noControl", "left", "center", "distributed"];

/// `<phoneticPr>`: how the guides of a string, or of a sheet's new ones,
/// look.
pub(super) fn guide_look(font: u16, kind: usize, place: usize) -> String {
    let mut out = String::from("<phoneticPr");
    out += &attr("fontId", font);
    for (name, words, at) in [
        ("type", GUIDE_KINDS, kind),
        ("alignment", GUIDE_PLACES, place),
    ] {
        if at != 1 {
            out += &attr(name, words[at & 3]);
        }
    }
    out + "/>"
}

/// What a cell holds.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    None,
    Number(f64),
    Bool(bool),
    Error(&'static str),
    /// A place in the shared strings.
    Shared(u32),
    Text(String),
}

/// A cell's formula.
#[derive(Debug, Clone)]
pub(super) enum CellFormula {
    Plain(String),
    /// Of the cells in the range.
    Array(String, String),
    /// The attributes of a data table's first cell.
    DataTable(String),
}

/// Writes a cell at the end of `out`.
pub(super) fn write_cell(
    out: &mut String,
    (row, col): (u32, u32),
    style: u32,
    value: &Value,
    formula: Option<&CellFormula>,
    dynamic: bool,
) {
    let _ = write!(
        out,
        r#"<c r="{}{}""#,
        zcel_core::column_name(col),
        u64::from(row) + 1
    );
    if style != 0 {
        let _ = write!(out, r#" s="{style}""#);
    }
    let (kind, text) = match value {
        Value::None => ("", String::new()),
        // Excel has no numbers that are not numbers, and none smaller than
        // this, which fifteen digits make too small.
        Value::Number(n) if !n.is_finite() || n.abs() < 2.225_073_858_507_25e-308 => {
            ("", "0".into())
        }
        Value::Number(n) => ("", number(*n)),
        Value::Bool(b) => ("b", u8::from(*b).to_string()),
        Value::Error(e) => ("e", (*e).to_owned()),
        Value::Shared(i) => ("s", i.to_string()),
        Value::Text(t) => ("str", text_value(t)),
    };
    if !kind.is_empty() {
        let _ = write!(out, r#" t="{kind}""#);
    }
    if dynamic {
        out.push_str(r#" cm="1""#);
    }
    if formula.is_none() && *value == Value::None {
        out.push_str("/>");
        return;
    }
    out.push('>');
    match formula {
        Some(CellFormula::Plain(text)) => {
            let _ = write!(out, r#"<f xml:space="preserve">{}</f>"#, text_value(text));
        }
        Some(CellFormula::Array(text, range)) => {
            let _ = write!(
                out,
                r#"<f t="array" ref="{range}" xml:space="preserve">{}</f>"#,
                text_value(text)
            );
        }
        Some(CellFormula::DataTable(attributes)) => {
            let _ = write!(out, r#"<f t="dataTable"{attributes}/>"#);
        }
        None => {}
    }
    if *value != Value::None {
        let _ = write!(out, r#"<v xml:space="preserve">{text}</v>"#);
    }
    out.push_str("</c>");
}

/// A row's height, look and place in the outline, as attributes.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RowLook {
    pub row: u32,
    /// Its format, when it has one of its own.
    pub style: Option<u32>,
    /// In twentieths of a point.
    pub height: u16,
    pub custom_height: bool,
    pub hidden: bool,
    pub level: u8,
    pub collapsed: bool,
}

impl RowLook {
    pub(super) fn open(&self, default_height: u16) -> String {
        let mut out = format!(r#"<row r="{}""#, u64::from(self.row) + 1);
        if let Some(style) = self.style {
            let _ = write!(out, r#" s="{style}" customFormat="1""#);
        }
        if self.custom_height || self.height != default_height {
            out += &attr("ht", f64::from(self.height) / 20.);
        }
        out += &flag("hidden", self.hidden);
        out += &flag("customHeight", self.custom_height);
        if self.level != 0 {
            out += &attr("outlineLevel", self.level);
        }
        out += &flag("collapsed", self.collapsed);
        out + ">"
    }
}

/// A worksheet's elements, in the order the file has them.
#[derive(Debug, Default)]
pub(super) struct SheetXml {
    pub properties: String,
    pub views: String,
    pub format: String,
    pub columns: String,
    pub rows: String,
    pub protection: String,
    pub editable: String,
    pub scenarios: String,
    pub filter: String,
    pub sorting: String,
    pub consolidation: String,
    /// How the sheet looks in custom views.
    pub custom: String,
    pub merges: Vec<String>,
    pub phonetic: String,
    pub conditional: String,
    pub validations: Vec<String>,
    pub links: String,
    pub print_options: String,
    pub margins: String,
    pub page: String,
    pub header_footer: String,
    pub row_breaks: Vec<String>,
    pub column_breaks: Vec<String>,
    /// The breaks being read are columns'.
    pub in_columns: bool,
    pub watches: String,
    pub ignored: String,
    pub drawing: String,
    pub legacy_drawing: String,
    pub header_drawing: String,
    pub picture: String,
    pub controls: String,
    pub tables: Vec<String>,
    pub extensions: String,
}

/// The elements `items` in one that counts them, or nothing.
fn list(tag: &str, items: &[String]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let count = items.len();
    format!(r#"<{tag} count="{count}">{}</{tag}>"#, items.concat())
}

impl SheetXml {
    /// `<rowBreaks>` and `<colBreaks>`.
    pub(super) fn breaks(&self) -> String {
        let breaks = |tag: &str, items: &[String]| {
            let by_hand = format!(r#" manualBreakCount="{}" count="#, items.len());
            list(tag, items).replacen(" count=", &by_hand, 1)
        };
        breaks("rowBreaks", &self.row_breaks) + &breaks("colBreaks", &self.column_breaks)
    }

    pub(super) fn xml(&self) -> String {
        let wrap = |tag: &str, inner: &str| {
            if inner.is_empty() {
                String::new()
            } else {
                format!("<{tag}>{inner}</{tag}>")
            }
        };
        [
            DECLARATION,
            &format!("<worksheet {MAIN}>"),
            &self.properties,
            &wrap("sheetViews", &self.views),
            &self.format,
            &wrap("cols", &self.columns),
            "<sheetData>",
            &self.rows,
            "</sheetData>",
            &self.protection,
            &wrap("protectedRanges", &self.editable),
            &self.scenarios,
            &self.filter,
            &self.sorting,
            &self.consolidation,
            &self.custom,
            &list("mergeCells", &self.merges),
            &self.phonetic,
            &self.conditional,
            &list("dataValidations", &self.validations),
            &wrap("hyperlinks", &self.links),
            &self.print_options,
            &self.margins,
            &self.page,
            &self.header_footer,
            &self.breaks(),
            &wrap("cellWatches", &self.watches),
            &wrap("ignoredErrors", &self.ignored),
            &self.drawing,
            &self.legacy_drawing,
            &self.header_drawing,
            &self.picture,
            &self.controls,
            &list("tableParts", &self.tables),
            &wrap("extLst", &self.extensions),
            "</worksheet>",
        ]
        .concat()
    }
}

/// `styles.xml` from its parts, each already XML.
#[derive(Debug, Default)]
pub(super) struct StylesXml {
    pub numbers: Vec<String>,
    pub fonts: Vec<Font>,
    pub fills: Vec<String>,
    pub borders: Vec<String>,
    pub style_formats: Vec<String>,
    pub formats: Vec<String>,
    pub styles: Vec<String>,
    pub conditional: Vec<String>,
    /// `<tableStyles>`, whole.
    pub table_styles: String,
    /// The file's own palette, `RRGGBB` each.
    pub palette: Vec<String>,
    /// The `<ext>` elements.
    pub extensions: String,
}

impl StylesXml {
    pub(super) fn xml(&self) -> String {
        let list = |tag: &str, items: &[String]| {
            if items.is_empty() {
                String::new()
            } else {
                format!(
                    r#"<{tag} count="{}">{}</{tag}>"#,
                    items.len(),
                    items.concat()
                )
            }
        };
        let fonts: Vec<String> = self.fonts.iter().map(|f| f.xml("font", "name")).collect();
        let palette: String = self
            .palette
            .iter()
            .map(|c| format!(r#"<rgbColor rgb="00{c}"/>"#))
            .collect();
        let palette = if palette.is_empty() {
            palette
        } else {
            format!("<colors><indexedColors>{palette}</indexedColors></colors>")
        };
        [
            DECLARATION,
            &format!("<styleSheet {MAIN}>"),
            &list("numFmts", &self.numbers),
            &list("fonts", &fonts),
            &list("fills", &self.fills),
            &list("borders", &self.borders),
            &list("cellStyleXfs", &self.style_formats),
            &list("cellXfs", &self.formats),
            &list("cellStyles", &self.styles),
            &list("dxfs", &self.conditional),
            &self.table_styles,
            &palette,
            &if self.extensions.is_empty() {
                String::new()
            } else {
                format!("<extLst>{}</extLst>", self.extensions)
            },
            "</styleSheet>",
        ]
        .concat()
    }
}

/// The rules of a conditional format as both formats number them.
#[derive(Debug, Clone, Default)]
pub(super) struct Rule {
    pub kind: u32,
    pub template: u32,
    /// Its look, a place among the `dxfs`.
    pub look: Option<u32>,
    pub priority: u32,
    pub param: u32,
    pub stop: bool,
    pub bottom: bool,
    pub percent: bool,
    pub text: Option<String>,
    pub formulas: Vec<String>,
    /// The scale, bars or icons, whole.
    pub inner: String,
    /// The id by which a newer look of the rule names it.
    pub id: Option<String>,
}

/// A comparison's name, by the number both formats have for it.
pub(super) fn comparison_name(value: u32) -> Option<&'static str> {
    [
        "between",
        "notBetween",
        "equal",
        "notEqual",
        "greaterThan",
        "lessThan",
        "greaterThanOrEqual",
        "lessThanOrEqual",
    ]
    .get(value as usize)
    .copied()
}

impl Rule {
    /// The bits of a rule in .xlsb.
    pub(super) fn set_flags(&mut self, flags: u16) {
        self.stop = flags & 2 != 0;
        self.bottom = flags & 8 != 0;
        self.percent = flags & 16 != 0;
    }

    /// The rule as `<cfRule>`; `None` for one that makes no sense.
    pub(super) fn xml(&self) -> Option<String> {
        let mut out = format!("<cfRule{}>", self.attributes()?);
        for formula in &self.formulas {
            let _ = write!(out, "<formula>{}</formula>", text_value(formula));
        }
        out += &self.inner;
        if let Some(id) = &self.id {
            let _ = write!(
                out,
                r#"<extLst><ext uri="{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main"><x14:id>{id}</x14:id></ext></extLst>"#
            );
        }
        Some(out + "</cfRule>")
    }

    /// The rule as `<x14:cfRule>` with its own look, a `<dxf>`.
    pub(super) fn extended_xml(&self, id: &str, look: &str) -> Option<String> {
        let mut out = format!("<x14:cfRule{}", self.attributes()?);
        out += &attr("id", id);
        out.push('>');
        for formula in &self.formulas {
            let _ = write!(out, "<xm:f>{}</xm:f>", text_value(formula));
        }
        out += &self.inner;
        out += &look
            .replace("<dxf>", "<x14:dxf>")
            .replace("</dxf>", "</x14:dxf>");
        Some(out + "</x14:cfRule>")
    }

    fn attributes(&self) -> Option<String> {
        let mut more = String::new();
        let kind = match (self.kind, self.template) {
            (1, _) => {
                more += &attr("operator", comparison_name(self.param.checked_sub(1)?)?);
                "cellIs"
            }
            (3, _) => "colorScale",
            (4, _) => "dataBar",
            (6, _) => "iconSet",
            (5, _) => {
                more += &flag("percent", self.percent);
                more += &flag("bottom", self.bottom);
                more += &attr("rank", self.param);
                "top10"
            }
            (2, 7) => "uniqueValues",
            (2, 27) => "duplicateValues",
            (2, 8) => {
                let (kind, operator) = match self.param {
                    0 => ("containsText", "containsText"),
                    1 => ("notContainsText", "notContains"),
                    2 => ("beginsWith", "beginsWith"),
                    _ => ("endsWith", "endsWith"),
                };
                more += &attr("operator", operator);
                more += &format!(r#" text="{}""#, text_value(self.text.as_deref()?));
                kind
            }
            (2, 9) => "containsBlanks",
            (2, 10) => "notContainsBlanks",
            (2, 11) => "containsErrors",
            (2, 12) => "notContainsErrors",
            (2, period @ 15..=24) => {
                const PERIODS: [&str; 10] = [
                    "today",
                    "tomorrow",
                    "yesterday",
                    "last7Days",
                    "lastMonth",
                    "nextMonth",
                    "thisWeek",
                    "nextWeek",
                    "lastWeek",
                    "thisMonth",
                ];
                more += &attr("timePeriod", PERIODS[period as usize - 15]);
                "timePeriod"
            }
            (2, side @ (25 | 26 | 29 | 30)) => {
                if matches!(side, 26 | 30) {
                    more += &attr("aboveAverage", 0);
                }
                more += &flag("equalAverage", side >= 29);
                if self.param != 0 {
                    more += &attr("stdDev", self.param);
                }
                "aboveAverage"
            }
            (2, _) => "expression",
            _ => return None,
        };
        let mut out = attr("type", kind);
        if let Some(look) = self.look {
            out += &attr("dxfId", look);
        }
        if self.priority != 0 {
            out += &attr("priority", self.priority);
        }
        out += &flag("stopIfTrue", self.stop);
        Some(out + &more)
    }
}

/// A set of icons' name, by its number.
pub(super) fn icon_set_name(value: u32) -> Option<&'static str> {
    [
        "3Arrows",
        "3ArrowsGray",
        "3Flags",
        "3TrafficLights1",
        "3TrafficLights2",
        "3Signs",
        "3Symbols",
        "3Symbols2",
        "4Arrows",
        "4ArrowsGray",
        "4RedToBlack",
        "4Rating",
        "4TrafficLights",
        "5Arrows",
        "5ArrowsGray",
        "5Rating",
        "5Quarters",
        "3Stars",
        "3Triangles",
        "5Boxes",
    ]
    .get(value as usize)
    .copied()
}

/// A validation as both formats have it: the same bits, the same texts.
#[derive(Debug, Clone, Default)]
pub(super) struct Validation {
    pub flags: u32,
    pub ranges: String,
    pub error_title: Option<String>,
    pub error: Option<String>,
    pub prompt_title: Option<String>,
    pub prompt: Option<String>,
    pub formulas: [Option<String>; 2],
}

impl Validation {
    pub(super) fn xml(&self) -> String {
        let mut out = String::from("<dataValidation");
        out += &self.attributes();
        out += &attr("sqref", &self.ranges);
        out.push('>');
        for (i, formula) in self.formulas.iter().enumerate() {
            if let Some(formula) = formula {
                let _ = write!(
                    out,
                    "<formula{n}>{}</formula{n}>",
                    text_value(formula),
                    n = i + 1
                );
            }
        }
        out + "</dataValidation>"
    }

    /// The validation as `<x14:dataValidation>`, which may refer to other
    /// sheets.
    pub(super) fn extended_xml(&self) -> String {
        let mut out = String::from("<x14:dataValidation");
        out += &self.attributes();
        out.push('>');
        for (i, formula) in self.formulas.iter().enumerate() {
            if let Some(formula) = formula {
                let _ = write!(
                    out,
                    "<x14:formula{n}><xm:f>{}</xm:f></x14:formula{n}>",
                    text_value(formula),
                    n = i + 1
                );
            }
        }
        let _ = write!(out, "<xm:sqref>{}</xm:sqref>", self.ranges);
        out + "</x14:dataValidation>"
    }

    fn attributes(&self) -> String {
        let bit = |n: u32| self.flags >> n & 1 != 0;
        let mut out = String::new();
        let kind = (self.flags & 15) as usize;
        if let Some(kind) = [
            "none",
            "whole",
            "decimal",
            "list",
            "date",
            "time",
            "textLength",
            "custom",
        ]
        .get(kind)
        .filter(|_| kind > 0)
        {
            out += &attr("type", kind);
        }
        match self.flags >> 4 & 7 {
            1 => out += &attr("errorStyle", "warning"),
            2 => out += &attr("errorStyle", "information"),
            _ => {}
        }
        if let Some(operator) = comparison_name(self.flags >> 20 & 15).filter(|o| *o != "between") {
            out += &attr("operator", operator);
        }
        out += &flag("allowBlank", bit(8));
        out += &flag("showDropDown", bit(9));
        out += &flag("showInputMessage", bit(18));
        out += &flag("showErrorMessage", bit(19));
        for (name, text) in [
            ("errorTitle", &self.error_title),
            ("error", &self.error),
            ("promptTitle", &self.prompt_title),
            ("prompt", &self.prompt),
        ] {
            if let Some(text) = text.as_deref().filter(|t| !t.is_empty()) {
                // A line break in an attribute reads as a space.
                let text = text_value(text).replace('\n', "&#10;");
                let _ = write!(out, r#" {name}="{text}""#);
            }
        }
        out
    }
}

/// The settings of a sheet's page both formats have.
#[derive(Debug, Clone, Default)]
pub(super) struct Page {
    pub paper: u32,
    pub scale: u32,
    pub first_page: i32,
    pub wide: u32,
    pub tall: u32,
    pub copies: u32,
    /// As the formats have them, .xlsb's bits.
    pub flags: u16,
    pub printer: Option<String>,
}

impl Page {
    pub(super) fn xml(&self) -> String {
        let bit = |n: u16| self.flags >> n & 1 != 0;
        let mut out = String::from("<pageSetup");
        for (name, value, usual) in [
            ("paperSize", self.paper, 1),
            ("scale", self.scale, 100),
            ("fitToWidth", self.wide, 1),
            ("fitToHeight", self.tall, 1),
            ("copies", self.copies, 1),
        ] {
            if value != usual {
                out += &attr(name, value);
            }
        }
        if bit(7) {
            out += &attr("firstPageNumber", self.first_page);
            out += &attr("useFirstPageNumber", 1);
        }
        if bit(0) {
            out += &attr("pageOrder", "overThenDown");
        }
        if !bit(6) {
            out += &attr("orientation", if bit(1) { "landscape" } else { "portrait" });
        }
        out += &flag("blackAndWhite", bit(3));
        out += &flag("draft", bit(4));
        if bit(5) {
            out += &attr("cellComments", if bit(8) { "atEnd" } else { "asDisplayed" });
        }
        match self.flags >> 9 & 3 {
            1 => out += &attr("errors", "blank"),
            2 => out += &attr("errors", "dash"),
            3 => out += &attr("errors", "NA"),
            _ => {}
        }
        if let Some(printer) = &self.printer {
            out += &attr("r:id", printer);
        }
        out + "/>"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_that_go_back_do_not_repeat_the_text() {
        let text = "x".repeat(1000);
        let rich = Rich {
            text: text.clone(),
            runs: [(0, None), (900, None)].repeat(500),
        };
        let xml = rich.xml(&[]);
        assert_eq!(xml.matches('x').count(), 1000);
        let ordered = Rich {
            text: "abcd".into(),
            runs: vec![(1, None), (3, None)],
        };
        assert_eq!(
            ordered.xml(&[]),
            "<r><t>a</t></r><r><t>bc</t></r><r><t>d</t></r>"
        );
    }

    #[test]
    fn a_fonts_name_out_of_all_proportion_is_left_out() {
        let font = |len| Font {
            name: "n".repeat(len),
            ..Font::default()
        };
        assert!(font(255).xml("rPr", "rFont").contains("rFont"));
        assert!(!font(256).xml("rPr", "rFont").contains("rFont"));
    }

    #[test]
    fn an_attribute_keeps_its_line_breaks_and_is_always_xml() {
        assert_eq!(
            attr("a", "x\ny\tz\r<\u{B}\u{1}&\u{FFFF}é"),
            " a=\"x&#10;y&#9;z&#13;&lt;&amp;é\""
        );
        assert_eq!(attr("n", 7), " n=\"7\"");
    }
}
