//! What Review > Check Accessibility finds: what a person who does not
//! see the sheet, or not well, would miss. The rules are Excel 365's,
//! read from its own pane over workbooks made for each (2026-12-24); the
//! wording is zcel's.

use super::{Book, Drawing, DrawingId, DrawingKind, SheetVisibility};
use crate::shape::ObjectKind;
use crate::{CellRange, CellRef, CellStyle, Color, SheetId};

/// A rule, in the order the pane lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccessRule {
    Contrast,
    RedNumbers,
    AltText,
    TableHeader,
    MergedCells,
    SheetName,
}

impl AccessRule {
    pub const ALL: [Self; 6] = [
        Self::Contrast,
        Self::RedNumbers,
        Self::AltText,
        Self::TableHeader,
        Self::MergedCells,
        Self::SheetName,
    ];

    /// The heading the pane has the rule under.
    pub fn category(self) -> &'static str {
        match self {
            Self::Contrast | Self::RedNumbers => "Color and Contrast",
            Self::AltText => "Media and Illustrations",
            Self::TableHeader | Self::MergedCells => "Tables",
            Self::SheetName => "Document Structure",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Contrast => "Hard-to-read text contrast",
            Self::RedNumbers => "Avoid red formatting",
            Self::AltText => "Missing alt text",
            Self::TableHeader => "Missing table header",
            Self::MergedCells => "Use of merged cells",
            Self::SheetName => "Default sheet name",
        }
    }

    /// Why it matters and what to do, in a sentence or two.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Contrast => {
                "The text is too close in color to what is behind it. Choose a color that \
                 stands out."
            }
            Self::RedNumbers => {
                "Negative numbers are told apart by color alone. Show them in \
                 parentheses as well."
            }
            Self::AltText => {
                "Describe what the object shows, in a sentence or two, for someone who cannot \
                 see it, or mark it as decorative."
            }
            Self::TableHeader => {
                "The table has no header row, so nothing says what its columns hold."
            }
            Self::MergedCells => {
                "Merged cells inside a block of cells are hard to move through with the \
                 keyboard or a screen reader."
            }
            Self::SheetName => "A name that says what is on the sheet makes it easier to find.",
        }
    }
}

/// What an issue is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessPlace {
    /// Cells that share the fault, as ranges.
    Cells(Vec<CellRange>),
    Drawing(DrawingId),
    /// A table, by its name.
    Table(String, CellRange),
    /// The sheet itself.
    Sheet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessIssue {
    pub rule: AccessRule,
    pub sheet: SheetId,
    pub place: AccessPlace,
}

/// How bright a colour is, as the web's accessibility guidelines (WCAG 2)
/// reckon it, 0 to 1.
fn luminance(rgb: u32) -> f64 {
    let channel = |shift: u32| {
        let c = f64::from((rgb >> shift) & 0xff) / 255.;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

/// The contrast of two colours, 1 (the same) to 21 (black on white).
pub fn contrast(a: Color, b: Color) -> f64 {
    let (a, b) = (luminance(a.to_rgb()), luminance(b.to_rgb()));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

const WHITE: Color = Color::rgb(0xFF_FFFF);

/// The least contrast text of a size may have: less for large text, 18
/// points or 14 in bold.
fn least_contrast(points: f32, bold: bool) -> f64 {
    if points >= 18. || (bold && points >= 14.) {
        3.
    } else {
        4.5
    }
}

/// The colour of the text of a cell in `style`, and what is behind it.
fn text_on(style: &CellStyle) -> (Color, Color) {
    (
        style.font_color.unwrap_or(Color::BLACK),
        style.shown_fill().unwrap_or(WHITE),
    )
}

/// Up to four text colours that can be read on `behind`: black or white,
/// and shades of the colour the text has.
pub fn readable_colors(text: Color, behind: Color) -> Vec<Color> {
    let reads = |c: &Color| contrast(*c, behind) >= 4.5;
    let mut out: Vec<Color> = Vec::new();
    let mut add = |c: Color| {
        if reads(&c) && !out.iter().any(|o| o.to_rgb() == c.to_rgb()) {
            out.push(c);
        }
    };
    add(Color::BLACK);
    add(WHITE);
    for toward in [Color::BLACK, WHITE] {
        let shades = (1..20).map(|n| toward.blend(text, n as f32 / 20.));
        for shade in shades.filter(reads).take(2) {
            add(shade);
        }
    }
    out.truncate(4);
    out
}

/// Whether a number format has a colour tell negative numbers, and
/// nothing else: a colour in either of its first two sections, and no
/// brackets round the negative one. A minus sign alone does not do for
/// Excel, though it says it would.
fn colors_negatives(code: &str) -> bool {
    const COLORS: [&str; 8] = [
        "black", "blue", "cyan", "green", "magenta", "red", "white", "yellow",
    ];
    let mut section = 0;
    let (mut colored, mut brackets) = (false, false);
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                chars.by_ref().find(|c| *c == '"');
            }
            '\\' | '_' | '*' => match chars.next() {
                Some('(') if c == '\\' && section == 1 => brackets = true,
                _ => {}
            },
            '[' => {
                let word: String = chars.by_ref().take_while(|c| *c != ']').collect();
                let word = word.to_ascii_lowercase();
                if section < 2
                    && (COLORS.contains(&word.as_str())
                        || word.strip_prefix("color").is_some_and(|n| {
                            !n.trim().is_empty() && n.trim().chars().all(|c| c.is_ascii_digit())
                        }))
                {
                    colored = true;
                }
            }
            ';' => section += 1,
            '(' if section == 1 => brackets = true,
            _ => {}
        }
    }
    section > 0 && colored && !brackets
}

/// Whether a sheet is called what Excel calls a new one.
fn is_default_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["sheet", "chart"].iter().any(|word| {
        name.strip_prefix(word).is_some_and(|rest| {
            let digits = rest.strip_prefix(' ').unwrap_or(rest);
            !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
        })
    })
}

/// Whether an object's text says something: not when it is the name of
/// the picture's file.
fn describes(text: Option<&str>) -> bool {
    let text = text.unwrap_or_default().trim().to_ascii_lowercase();
    let file = [
        ".png", ".jpg", ".jpeg", ".gif", ".bmp", ".tif", ".tiff", ".svg", ".emf", ".wmf", ".webp",
    ];
    !text.is_empty() && !file.iter().any(|end| text.ends_with(end))
}

/// Whether an object needs words: a picture or a chart, or a group with
/// one in it. Excel asks none of a shape, a line or a text box.
fn needs_text(drawing: &Drawing) -> bool {
    let xml = drawing.source.as_ref().map_or("", |(xml, _)| xml);
    let chart = xml.contains("/chart");
    let holds = chart || xml.contains(":pic>") || xml.contains("<pic>");
    match &drawing.kind {
        DrawingKind::Picture(_) | DrawingKind::Chart(_) | DrawingKind::Signature(_) => true,
        DrawingKind::Shape(object) => matches!(object.kind, ObjectKind::Group { .. }) && holds,
        DrawingKind::Control(_)
        | DrawingKind::Slicer(_)
        | DrawingKind::Timeline(_)
        | DrawingKind::Diagram(_)
        | DrawingKind::Embedded(_) => false,
        DrawingKind::Other(kind) => match &**kind {
            "pic" => true,
            "grpSp" => holds,
            "graphicFrame" => chart,
            _ => false,
        },
    }
}

/// Cells in row order as ranges: runs along the rows, and like runs under
/// one another as one.
pub(super) fn as_ranges(cells: impl IntoIterator<Item = CellRef>) -> Vec<CellRange> {
    let mut runs: Vec<CellRange> = Vec::new();
    for at in cells {
        match runs.last_mut() {
            Some(run) if run.end.row == at.row && run.end.col + 1 == at.col => run.end = at,
            _ => runs.push(CellRange::single(at)),
        }
    }
    stack(runs.into_iter().map(|r| (r, ())))
        .into_iter()
        .map(|(r, ())| r)
        .collect()
}

/// Runs in row order with those of the same columns and kind right under
/// one another made one.
pub(super) fn stack<K: PartialEq + Copy + std::hash::Hash + Eq>(
    runs: impl Iterator<Item = (CellRange, K)>,
) -> Vec<(CellRange, K)> {
    let mut out: Vec<(CellRange, K)> = Vec::new();
    let mut last: std::collections::HashMap<(u32, u32, K), usize> = Default::default();
    for (run, kind) in runs {
        let key = (run.start.col, run.end.col, kind);
        if let Some(&i) = last.get(&key)
            && out[i].0.end.row + 1 == run.start.row
        {
            out[i].0.end.row = run.end.row;
            continue;
        }
        last.insert(key, out.len());
        out.push((run, kind));
    }
    out
}

impl Book {
    /// Everything the accessibility rules find on the sheets that show,
    /// rule by rule and sheet by sheet.
    pub fn accessibility(&self) -> Vec<AccessIssue> {
        let sheets: Vec<SheetId> = self
            .sheet_ids()
            .into_iter()
            .filter(|s| self.sheet_visibility(*s) == SheetVisibility::Visible)
            .collect();
        let mut out = Vec::new();
        for &sheet in &sheets {
            let mut add = |rule, place| out.push(AccessIssue { rule, sheet, place });
            self.check_cells(sheet, &mut add);
            for drawing in self.drawings(sheet) {
                if needs_text(drawing)
                    && !drawing.decorative
                    && !describes(drawing.description.as_deref())
                {
                    add(AccessRule::AltText, AccessPlace::Drawing(drawing.id));
                }
            }
            for table in self.tables_on(sheet) {
                let first = table.style.as_ref().is_some_and(|s| s.first_column);
                if table.header_rows == 0 && !first {
                    let place = AccessPlace::Table(table.name.clone(), table.range);
                    add(AccessRule::TableHeader, place);
                }
            }
            for merge in self.merges_in_the_way(sheet) {
                add(AccessRule::MergedCells, AccessPlace::Cells(vec![merge]));
            }
            let holds = self.len(sheet) > 0 || self.drawings(sheet).next().is_some();
            if sheets.len() > 1 && holds && is_default_name(self.sheet_name(sheet)) {
                add(AccessRule::SheetName, AccessPlace::Sheet);
            }
        }
        out.sort_by_key(|issue| issue.rule);
        out
    }

    /// The colours of the cells that hold something, in one pass.
    fn check_cells(&self, sheet: SheetId, add: &mut impl FnMut(AccessRule, AccessPlace)) {
        let Some(used) = self.used_range(sheet) else {
            return;
        };
        let default = self.default_font();
        // Cells whose text is alike are one issue, as in Excel's list.
        let mut faint: Vec<((u32, u32, bool), Vec<CellRef>)> = Vec::new();
        let mut red: Vec<CellRef> = Vec::new();
        let mut codes: std::collections::HashMap<String, bool> = Default::default();
        for (at, _) in self.values_in(sheet, used) {
            if self.is_row_hidden(sheet, at.row) || self.is_col_hidden(sheet, at.col) {
                continue;
            }
            let style = self.style_at(sheet, at);
            if style.font_color.is_some() || style.fill.is_some() || style.gradient.is_some() {
                let (text, behind) = text_on(&style);
                let least = least_contrast(default.points_of(style.font_size), style.bold);
                if style.gradient.is_none() && contrast(text, behind) < least {
                    let look = (text.to_rgb(), behind.to_rgb(), least < 4.);
                    match faint.iter_mut().find(|(l, _)| *l == look) {
                        Some((_, cells)) => cells.push(at),
                        None => faint.push((look, vec![at])),
                    }
                }
            }
            if let Some(format) = self.format_at(sheet, at) {
                let code = format.code();
                let bad = match codes.get(code) {
                    Some(bad) => *bad,
                    None => {
                        let bad = colors_negatives(code);
                        codes.insert(code.to_owned(), bad);
                        bad
                    }
                };
                if bad {
                    red.push(at);
                }
            }
        }
        for (_, cells) in faint {
            add(AccessRule::Contrast, AccessPlace::Cells(as_ranges(cells)));
        }
        if !red.is_empty() {
            add(AccessRule::RedNumbers, AccessPlace::Cells(as_ranges(red)));
        }
    }

    /// Merged cells inside a block of cells, but for those a heading has:
    /// along the block's first row or down its first column, or at its
    /// corner.
    fn merges_in_the_way(&self, sheet: SheetId) -> Vec<CellRange> {
        if self.merges(sheet).is_empty() {
            return Vec::new();
        }
        let blocks = self.cell_blocks(sheet);
        let mut out: Vec<CellRange> = self
            .merges(sheet)
            .iter()
            .filter(|m| {
                let Some(block) = blocks.iter().find(|b| b.intersection(m).is_some()) else {
                    return false;
                };
                let top = m.start.row <= block.start.row;
                let left = m.start.col <= block.start.col;
                !((top && left) || (top && m.rows() == 1) || (left && m.cols() == 1))
            })
            .copied()
            .collect();
        out.sort_unstable_by_key(|m| (m.start.row, m.start.col));
        out
    }

    /// The text and what is behind it in the first of an issue's cells.
    pub fn text_colors(&self, sheet: SheetId, at: CellRef) -> (Color, Color) {
        text_on(&self.style_at(sheet, at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Anchor, Marker, NumberFormat, StylePatch, Table, TableColumn};

    const S: SheetId = SheetId(0);

    fn range(s: &str) -> CellRange {
        let (a, b) = s.split_once(':').unwrap_or((s, s));
        CellRange::new(a.parse().unwrap(), b.parse().unwrap())
    }

    fn fill(book: &mut Book, cells: &str) {
        let r = range(cells);
        for row in r.start.row..=r.end.row {
            for col in r.start.col..=r.end.col {
                book.set_input(S, CellRef::new(row, col), "1").unwrap();
            }
        }
    }

    /// What `rule` finds, as the cells' addresses.
    fn found(book: &Book, rule: AccessRule) -> Vec<String> {
        book.accessibility()
            .into_iter()
            .filter(|i| i.rule == rule)
            .map(|i| match i.place {
                AccessPlace::Cells(ranges) => ranges
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(","),
                AccessPlace::Drawing(id) => {
                    book.drawing(i.sheet, id).map(|d| d.name.clone()).unwrap()
                }
                AccessPlace::Table(name, _) => name,
                AccessPlace::Sheet => book.sheet_name(i.sheet).to_owned(),
            })
            .collect()
    }

    fn colored(book: &mut Book, cell: &str, text: u32, size: Option<f32>, bold: bool) {
        book.set_input(S, cell.parse().unwrap(), "a").unwrap();
        let mut style = CellStyle {
            font_color: Some(Color::rgb(text)),
            bold,
            ..CellStyle::default()
        };
        style.font_size = size.map(crate::FontSize::from_points);
        book.set_cell_style(S, cell.parse().unwrap(), Some(style));
    }

    /// The cells Excel's pane listed, and those it left out.
    #[test]
    fn faint_text_is_found_as_excel_finds_it() {
        let mut book = Book::new();
        for (cell, grey, size, bold) in [
            ("A1", 0x76, None, false),
            ("A3", 0x77, None, false),
            ("A5", 0x94, None, false),
            ("A13", 0x77, Some(18.), false),
            ("A15", 0x95, Some(18.), false),
            ("A17", 0x77, Some(14.), true),
        ] {
            colored(&mut book, cell, grey * 0x01_0101, size, bold);
        }
        colored(&mut book, "F13", 0xFF0000, None, false);
        assert_eq!(
            found(&book, AccessRule::Contrast),
            ["A3", "A5", "F13", "A15"]
        );
        // Like cells are one issue; empty and hidden ones are none.
        let mut book = Book::new();
        fill(&mut book, "C1:D3");
        fill(&mut book, "H1:H4");
        let faint = StylePatch {
            font_color: Some(Some(Color::rgb(0xE0E0E0))),
            ..StylePatch::default()
        };
        book.set_style(S, range("A1:J20"), faint);
        assert_eq!(found(&book, AccessRule::Contrast), ["C1:D3,H1:H4"]);
        book.set_col_hidden(S, 7, true);
        assert_eq!(found(&book, AccessRule::Contrast), ["C1:D3"]);
        // A fill behind it counts, and text in the default colour is black.
        let mut book = Book::new();
        fill(&mut book, "A1:A2");
        let black = StylePatch {
            fill: Some(Some(Color::BLACK)),
            ..StylePatch::default()
        };
        book.set_style(S, range("A2"), black);
        assert_eq!(found(&book, AccessRule::Contrast), ["A2"]);
    }

    #[test]
    fn the_colours_offered_can_be_read() {
        for (text, behind) in [(0xE0E0E0, 0xFFFFFF), (0xFFFFFF, 0xFFFF00), (0, 0x101010)] {
            let (text, behind) = (Color::rgb(text), Color::rgb(behind));
            let colors = readable_colors(text, behind);
            assert!((1..=4).contains(&colors.len()));
            assert!(colors.iter().all(|c| contrast(*c, behind) >= 4.5));
        }
        assert!((contrast(Color::BLACK, WHITE) - 21.).abs() < 1e-9);
    }

    /// Each format as Excel's pane took it.
    #[test]
    fn formats_that_only_colour_negatives_are_known() {
        for code in [
            "0.00;[Red]0.00",
            "0.00;[Red]-0.00",
            "0;[Color3]0",
            "0;[Blue]0",
            "[Red][<0]0;0",
            "0;[Red]\"-\"0",
            "0;[Red]General",
            "[Red]0;0",
            "[Red](0);0",
            "0;[Red]0\" (x)\"",
            "0;[Red]\"(\"0\")\"",
            "0;[Red]0_)",
            "[Blue]0;-0",
            "0;[Red]",
            "[Red]0;[Blue]0;0;[Green]@",
        ] {
            assert!(colors_negatives(code), "{code}");
        }
        for code in [
            "#,##0_);[Red](#,##0)",
            "[Red]0",
            "0;0",
            "0;[Red](0)",
            "[Red]0;(0)",
            "0;[Red]\\(0\\)",
            "0;0;[Red]0",
            "[Red]0;[Red](0)",
        ] {
            assert!(!colors_negatives(code), "{code}");
        }
        let mut book = Book::new();
        fill(&mut book, "A1:A2");
        book.set_format(S, range("A1:A9"), NumberFormat::new("0;[Red]0"));
        assert_eq!(found(&book, AccessRule::RedNumbers), ["A1:A2"]);
    }

    #[test]
    fn merges_that_are_headings_are_left_alone() {
        let mut book = Book::new();
        for block in ["A1:B5", "D1:E5", "J1:K5", "M1:O5", "Q1:S5", "C10:F15"] {
            fill(&mut book, block);
        }
        // Along the first row, down the first column, at the corner.
        for merge in ["A1:B1", "J2:J4", "Q1:R1", "C10:D11"] {
            book.merge(S, range(merge)).unwrap();
        }
        assert!(found(&book, AccessRule::MergedCells).is_empty());
        for merge in ["A3:B3", "D5:E5", "N2:O2", "F10:F11"] {
            book.merge(S, range(merge)).unwrap();
        }
        assert_eq!(
            found(&book, AccessRule::MergedCells),
            ["N2:O2", "A3:B3", "D5:E5", "F10:F11"]
        );
        // One that stands alone is no part of a table.
        book.merge(S, range("Z40:AA41")).unwrap();
        assert_eq!(found(&book, AccessRule::MergedCells).len(), 4);
    }

    #[test]
    fn default_sheet_names_are_found_where_there_are_several() {
        for (name, plain) in [
            ("Sheet99", true),
            ("sheet 7", true),
            ("Chart1", true),
            ("Sheet", false),
            ("Sheet1 (2)", false),
            ("Sheets3", false),
            ("Sheet_4", false),
        ] {
            assert_eq!(is_default_name(name), plain, "{name}");
        }
        let mut book = Book::new();
        fill(&mut book, "A1");
        assert!(found(&book, AccessRule::SheetName).is_empty());
        let second = book.add_sheet(None, None).unwrap();
        // An empty sheet has no name to give yet.
        assert_eq!(found(&book, AccessRule::SheetName), ["Sheet1"]);
        book.set_input(second, CellRef::new(0, 0), "1").unwrap();
        assert_eq!(found(&book, AccessRule::SheetName), ["Sheet1", "Sheet2"]);
        // A hidden sheet is not checked, nor counted.
        book.set_sheet_visibility(second, SheetVisibility::Hidden)
            .unwrap();
        assert!(found(&book, AccessRule::SheetName).is_empty());
    }

    #[test]
    fn tables_without_a_header_are_found_unless_the_first_column_is_one() {
        let mut book = Book::new();
        fill(&mut book, "A1:B4");
        let column = |name: &str| TableColumn {
            name: name.to_owned(),
            ..TableColumn::default()
        };
        let mut table = Table::new(S, "T1", range("A1:B4"), vec![column("a"), column("b")]);
        book.set_tables(vec![table.clone()]);
        assert!(found(&book, AccessRule::TableHeader).is_empty());
        table.header_rows = 0;
        book.set_tables(vec![table.clone()]);
        assert_eq!(found(&book, AccessRule::TableHeader), ["T1"]);
        table.style = Some(crate::TableStyleInfo {
            name: "TableStyleMedium2".into(),
            first_column: true,
            last_column: false,
            row_stripes: true,
            column_stripes: false,
        });
        book.set_tables(vec![table]);
        assert!(found(&book, AccessRule::TableHeader).is_empty());
    }

    #[test]
    fn pictures_and_charts_need_words_and_shapes_do_not() {
        use crate::LoadedDrawing;
        let anchor = Anchor::OneCell {
            from: Marker::new(1, 0, 1, 0),
            size: (1, 1),
        };
        let loaded = |name: &str, kind: &str, text: Option<&str>, inside: &str| LoadedDrawing {
            name: name.into(),
            description: text.map(Into::into),
            anchor,
            kind: DrawingKind::Other(kind.into()),
            hidden: false,
            xml: format!("<a><xdr:cNvPr id=\"1\">{inside}</xdr:cNvPr></a>").into(),
        };
        let mut book = Book::new();
        let decorative = "<adec:decorative xmlns:adec=\"x\" val=\"1\"/>";
        book.load_drawings(
            S,
            vec![
                loaded("none", "pic", None, ""),
                loaded("file", "pic", Some("blue.PNG"), ""),
                loaded("blank", "pic", Some(" "), ""),
                loaded("said", "pic", Some("picture"), ""),
                loaded("decor", "pic", None, decorative),
                loaded("shape", "sp", None, ""),
                loaded("line", "cxnSp", None, ""),
                loaded("shapes", "grpSp", None, "<xdr:sp></xdr:sp>"),
                loaded("pictures", "grpSp", None, "<xdr:pic></xdr:pic>"),
            ],
        );
        assert_eq!(
            found(&book, AccessRule::AltText),
            ["none", "file", "blank", "pictures"]
        );
        // A group zcel draws is asked for words by what is in it too.
        let group = |inside: &str| LoadedDrawing {
            kind: DrawingKind::Shape(std::sync::Arc::new(crate::shape::Object {
                name: String::new(),
                description: None,
                hidden: false,
                place: crate::shape::Place::default(),
                kind: ObjectKind::Group {
                    space: [0.; 4],
                    fill: None,
                    members: Vec::new(),
                },
            })),
            ..loaded("group", "grpSp", None, inside)
        };
        let mut drawn = Book::new();
        drawn.load_drawings(S, vec![group("<xdr:sp></xdr:sp>")]);
        assert!(found(&drawn, AccessRule::AltText).is_empty());
        drawn.load_drawings(S, vec![group("<xdr:pic></xdr:pic>")]);
        assert_eq!(found(&drawn, AccessRule::AltText), ["group"]);
        let id = book.drawings(S).next().unwrap().id;
        assert!(book.set_alt_text(S, id, Some("A blue square".into()), false));
        assert_eq!(found(&book, AccessRule::AltText).len(), 3);
    }
}
