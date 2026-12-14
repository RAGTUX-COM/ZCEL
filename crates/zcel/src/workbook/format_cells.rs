//! The Format Cells dialog (Cmd/Ctrl+1), laid out as Excel's: a tab strip
//! over the pages Number, Alignment, Font, Border, Fill and Protection,
//! each with Excel's controls in Excel's order under its labels and
//! access keys (`docs/design.md` 3.13). What zcel has not is shown
//! disabled. Changes wait here until OK applies the ones that differ
//! from the active cell's style, as one undoable step.

use std::rc::Rc;

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    Border, BorderStyle, CellRange, CellStyle, CellValue, Color, Diagonal, FillPattern, FontFamily,
    FontSize, HAlign, NumberFormat, ReadingOrder, Rotation, Script, SheetId, Side, StylePatch,
    TextBuffer, Underline, VAlign, VertAlign, canonical_format,
};

use super::text_input::{Surface, TextTarget};
use super::{CONTEXT, Cancel, LINE_H, Workbook, colors, controls, dialog, primary, widgets};
use crate::state::MergeKind;
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [FormatCells]);

/// Opens Format Cells on `page`, as the dialog launchers of the ribbon's
/// Font and Alignment groups do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FormatCellsOn {
    pub page: Tab,
}

const DIALOG_CONTEXT: &str = "FormatCells";

/// The families the Font page lists where the system names none.
const FAMILIES: [&str; 7] = [
    "Arial",
    "Calibri",
    "Courier New",
    "Georgia",
    "Helvetica",
    "Times New Roman",
    "Verdana",
];
/// The sizes of the Font page's list, which are Excel's.
const SIZES: [f32; 16] = [
    8., 9., 10., 11., 12., 14., 16., 18., 20., 22., 24., 26., 28., 36., 48., 72.,
];

/// The palette: ten base colours, each in five shades, then ten standard
/// colours, as other spreadsheets lay them out.
pub(super) const BASES: [u32; 10] = [
    0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5,
    0x70AD47,
];
pub(super) const STANDARD: [u32; 10] = [
    0xC00000, 0xFF0000, 0xFFC000, 0xFFFF00, 0x92D050, 0x00B050, 0x00B0F0, 0x0070C0, 0x002060,
    0x7030A0,
];

/// A palette base colour in the shade of row `step`: light bases darken,
/// dark ones lighten, in five steps.
pub(super) fn shade(base: u32, step: usize) -> u32 {
    let luminance = {
        let (r, g, b) = ((base >> 16) & 0xff, (base >> 8) & 0xff, base & 0xff);
        (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.
    };
    let toward = if luminance > 0.5 {
        Color::BLACK
    } else {
        Color::rgb(0xFFFFFF)
    };
    let amount = 1. - 0.18 * step as f32;
    Color::rgb(base).blend(toward, amount).to_rgb()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Number,
    Alignment,
    Font,
    Border,
    Fill,
    Protection,
}

impl Tab {
    const ALL: [Self; 6] = [
        Self::Number,
        Self::Alignment,
        Self::Font,
        Self::Border,
        Self::Fill,
        Self::Protection,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Number => "Number",
            Self::Alignment => "Alignment",
            Self::Font => "Font",
            Self::Border => "Border",
            Self::Fill => "Fill",
            Self::Protection => "Protection",
        }
    }
}

/// A category of the Number page, in the order of its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    General,
    Number,
    Currency,
    Accounting,
    Date,
    Time,
    Percentage,
    Fraction,
    Scientific,
    Text,
    Special,
    Custom,
}

impl Category {
    const ALL: [Self; 12] = [
        Self::General,
        Self::Number,
        Self::Currency,
        Self::Accounting,
        Self::Date,
        Self::Time,
        Self::Percentage,
        Self::Fraction,
        Self::Scientific,
        Self::Text,
        Self::Special,
        Self::Custom,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Number => "Number",
            Self::Currency => "Currency",
            Self::Accounting => "Accounting",
            Self::Date => "Date",
            Self::Time => "Time",
            Self::Percentage => "Percentage",
            Self::Fraction => "Fraction",
            Self::Scientific => "Scientific",
            Self::Text => "Text",
            Self::Special => "Special",
            Self::Custom => "Custom",
        }
    }

    /// What the page says of the category, where Excel's says something.
    fn about(self) -> &'static str {
        match self {
            Self::General => "General format cells have no specific number format.",
            Self::Number => {
                "Number is used for general display of numbers.  Currency and Accounting offer \
                 specialized formatting for monetary value."
            }
            Self::Currency => {
                "Currency formats are used for general monetary values.  Use Accounting formats \
                 to align decimal points in a column."
            }
            Self::Accounting => {
                "Accounting formats line up the currency symbols and decimal points in a column."
            }
            Self::Date => "Date formats display date and time serial numbers as date values.",
            Self::Time => "Time formats display date and time serial numbers as date values.",
            Self::Percentage => {
                "Percentage formats multiply the cell value by 100 and display the result with a \
                 percent symbol."
            }
            Self::Text => {
                "Text format cells are treated as text even when a number is in the cell.  The \
                 cell is displayed exactly as entered."
            }
            Self::Special => "Special formats are useful for tracking list and database values.",
            Self::Custom => {
                "Type the number format code, using one of the existing codes as a starting point."
            }
            Self::Fraction | Self::Scientific => "",
        }
    }

    fn has_decimals(self) -> bool {
        matches!(
            self,
            Self::Number | Self::Currency | Self::Accounting | Self::Percentage | Self::Scientific
        )
    }

    /// The formats of the category's Type list: the name shown, or none
    /// where the list shows a date in the format, and the code, as Excel
    /// writes it to the cell and the file (its dialog shows the language
    /// by name, `[$-en-US]` for `[$-409]`).
    fn types(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Date => &[
                ("", "m/d/yyyy"),
                ("", "[$-F800]dddd, mmmm dd, yyyy"),
                ("", "yyyy-mm-dd;@"),
                ("", "m/d;@"),
                ("", "m/d/yy;@"),
                ("", "mm/dd/yy;@"),
                ("", "[$-409]d-mmm;@"),
                ("", "[$-409]d-mmm-yy;@"),
                ("", "[$-409]dd-mmm-yy;@"),
                ("", "[$-409]mmm-yy;@"),
                ("", "[$-409]mmmm-yy;@"),
                ("", "[$-409]mmmm d, yyyy;@"),
                ("", "[$-409]m/d/yy h:mm AM/PM;@"),
                ("", "m/d/yy h:mm;@"),
                ("", "[$-409]mmmmm;@"),
                ("", "[$-409]mmmmm-yy;@"),
                ("", "m/d/yyyy;@"),
                ("", "[$-409]d-mmm-yyyy;@"),
            ],
            Self::Time => &[
                ("", "[$-F400]h:mm:ss AM/PM"),
                ("", "h:mm;@"),
                ("", "[$-409]h:mm AM/PM;@"),
                ("", "h:mm:ss;@"),
                ("", "[$-409]h:mm:ss AM/PM;@"),
                ("", "mm:ss.0;@"),
                ("", "[h]:mm:ss;@"),
                ("", "[$-409]m/d/yy h:mm AM/PM;@"),
                ("", "m/d/yy h:mm;@"),
            ],
            Self::Fraction => &[
                ("Up to one digit (1/4)", "# ?/?"),
                ("Up to two digits (21/25)", "# ??/??"),
                ("Up to three digits (312/943)", "# ???/???"),
                ("As halves (1/2)", "# ?/2"),
                ("As quarters (2/4)", "# ?/4"),
                ("As eighths (4/8)", "# ?/8"),
                ("As sixteenths (8/16)", "# ??/16"),
                ("As tenths (3/10)", "# ?/10"),
                ("As hundredths (30/100)", "# ??/100"),
            ],
            Self::Special => &[
                ("ZIP Code", "00000"),
                ("ZIP Code + 4", "00000-0000"),
                ("Phone Number", "[<=9999999]###-####;(###) ###-####"),
                ("Social Security Number", "000-00-0000"),
            ],
            _ => &[],
        }
    }
}

/// How a currency symbol sits in its formats, as Excel's Format Cells
/// lays out each: before the number or after it, and negatives in
/// parentheses (as in the United States) or with a minus sign.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    /// `$1,234.10`, `($1,234.10)`.
    Before,
    /// `1,234.10 €`, `(1,234.10 €)`.
    After,
    /// `£1,234.10`, `-£1,234.10`.
    BeforeMinus,
    /// `1.234,10 €`, `-1.234,10 €`.
    AfterMinus,
    /// `¥1,234.10`, `¥-1,234.10`: the minus after the symbol.
    BeforeInnerMinus,
}

/// A currency symbol of the Symbol box: the name shown, what the format
/// code has for it (a language-tagged `[$€-407]` as Excel writes it) and
/// how it sits. Excel lists some 300; these are the common ones, in its
/// order.
struct Symbol {
    name: &'static str,
    code: &'static str,
    layout: Layout,
}

const SYMBOLS: [Symbol; 10] = [
    Symbol {
        name: "None",
        code: "",
        layout: Layout::Before,
    },
    Symbol {
        name: "$",
        code: "$",
        layout: Layout::Before,
    },
    Symbol {
        name: "$ English (United States)",
        code: "[$$-409]",
        layout: Layout::Before,
    },
    Symbol {
        name: "\u{a3} English (United Kingdom)",
        code: "[$\u{a3}-809]",
        layout: Layout::BeforeMinus,
    },
    Symbol {
        name: "\u{a5} Chinese (Simplified, Mainland China)",
        code: "[$\u{a5}-804]",
        layout: Layout::BeforeInnerMinus,
    },
    Symbol {
        name: "\u{a5} Japanese",
        code: "[$\u{a5}-411]",
        layout: Layout::BeforeMinus,
    },
    Symbol {
        name: "\u{20ac} Euro (\u{20ac} 123)",
        code: "[$\u{20ac}-2] ",
        layout: Layout::Before,
    },
    Symbol {
        name: "\u{20ac} Euro (123 \u{20ac})",
        code: "[$\u{20ac}-1]",
        layout: Layout::After,
    },
    Symbol {
        name: "\u{20ac} French (France)",
        code: "[$\u{20ac}-40C]",
        layout: Layout::AfterMinus,
    },
    Symbol {
        name: "\u{20ac} German (Germany)",
        code: "[$\u{20ac}-407]",
        layout: Layout::AfterMinus,
    },
];

/// The most decimal places a format has, as in Excel.
const MAX_DECIMALS: u8 = 30;
/// The deepest indent the dialog sets, as Excel's sets for an xlsx book
/// (15 was the limit of the old file format).
const MAX_INDENT: u8 = 250;

/// The codes the Custom category lists, as Excel's does in a new book.
const CUSTOM: [&str; 36] = [
    "General",
    "0",
    "0.00",
    "#,##0",
    "#,##0.00",
    "#,##0_);(#,##0)",
    "#,##0_);[Red](#,##0)",
    "#,##0.00_);(#,##0.00)",
    "#,##0.00_);[Red](#,##0.00)",
    "$#,##0_);($#,##0)",
    "$#,##0_);[Red]($#,##0)",
    "$#,##0.00_);($#,##0.00)",
    "$#,##0.00_);[Red]($#,##0.00)",
    "0%",
    "0.00%",
    "0.00E+00",
    "##0.0E+0",
    "# ?/?",
    "# ??/??",
    "m/d/yyyy",
    "d-mmm-yy",
    "d-mmm",
    "mmm-yy",
    "h:mm AM/PM",
    "h:mm:ss AM/PM",
    "h:mm",
    "h:mm:ss",
    "m/d/yyyy h:mm",
    "mm:ss",
    "mm:ss.0",
    "@",
    "[h]:mm:ss",
    r#"_($* #,##0_);_($* (#,##0);_($* "-"_);_(@_)"#,
    r#"_(* #,##0_);_(* (#,##0);_(* "-"_);_(@_)"#,
    r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#,
    r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#,
];

/// What the Number page's controls say, which the format code is made of
/// in every category but Custom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NumberChoice {
    category: Category,
    decimals: u8,
    /// Use 1000 Separator, of Number.
    thousands: bool,
    /// The place in [`SYMBOLS`], of Currency and Accounting.
    symbol: usize,
    /// The place in the Negative numbers list: with a minus sign, in red,
    /// in parentheses, in red parentheses.
    negative: usize,
    /// The place in the category's Type list.
    kind: usize,
}

impl Default for NumberChoice {
    fn default() -> Self {
        Self {
            category: Category::General,
            decimals: 2,
            thousands: false,
            symbol: 1,
            negative: 0,
            kind: 0,
        }
    }
}

impl NumberChoice {
    /// The format code the choice makes; none in Custom, whose code is
    /// typed.
    fn code(&self) -> Option<String> {
        let places = match self.decimals {
            0 => String::new(),
            n => format!(".{}", "0".repeat(usize::from(n))),
        };
        let symbol = &SYMBOLS[self.symbol.min(SYMBOLS.len() - 1)];
        let (s, layout) = (symbol.code, symbol.layout);
        // The negative forms, from the positive `p` and, for a minus
        // sign, the negative `m`.
        let negative = |p: String, m: String| match self.negative {
            1 => format!("{p};[Red]{p}"),
            2 if m.is_empty() => format!("{p}_);({p})"),
            3 if m.is_empty() => format!("{p}_);[Red]({p})"),
            2 => format!("{p};{m}"),
            3 => format!("{p};[Red]{m}"),
            _ => p,
        };
        let number = format!("#,##0{places}");
        Some(match self.category {
            Category::General => String::new(),
            Category::Number => {
                let digits = if self.thousands { "#,##0" } else { "0" };
                negative(format!("{digits}{places}"), String::new())
            }
            Category::Currency => match layout {
                Layout::Before => negative(format!("{s}{number}"), String::new()),
                Layout::After => negative(format!("{number} {s}"), String::new()),
                Layout::BeforeMinus => negative(format!("{s}{number}"), format!("-{s}{number}")),
                Layout::AfterMinus => negative(format!("{number} {s}"), format!("-{number} {s}")),
                Layout::BeforeInnerMinus => {
                    negative(format!("{s}{number}"), format!("{s}-{number}"))
                }
            },
            Category::Accounting => {
                let n = number;
                let d = "?".repeat(usize::from(self.decimals));
                match layout {
                    Layout::Before => {
                        format!("_({s}* {n}_);_({s}* ({n});_({s}* \"-\"{d}_);_(@_)")
                    }
                    Layout::After => {
                        format!("_ * {n}_) {s}_ ;_ * ({n}) {s}_ ;_ * \"-\"{d}_) {s}_ ;_ @_ ")
                    }
                    Layout::BeforeMinus => {
                        format!("_-{s}* {n}_-;-{s}* {n}_-;_-{s}* \"-\"{d}_-;_-@_-")
                    }
                    Layout::AfterMinus => {
                        format!("_-* {n} {s}_-;-* {n} {s}_-;_-* \"-\"{d} {s}_-;_-@_-")
                    }
                    Layout::BeforeInnerMinus => {
                        format!("_ {s}* {n}_ ;_ {s}* -{n}_ ;_ {s}* \"-\"{d}_ ;_ @_ ")
                    }
                }
            }
            Category::Percentage => format!("0{places}%"),
            Category::Scientific => format!("0{places}E+00"),
            Category::Text => "@".to_owned(),
            Category::Date | Category::Time | Category::Fraction | Category::Special => {
                let types = self.category.types();
                types[self.kind.min(types.len() - 1)].1.to_owned()
            }
            Category::Custom => return None,
        })
    }

    /// The choice that makes `code`, or Custom when no category does. A
    /// code read from a file, `#,##0.00\ [$€-407]`, or with its language
    /// named as Excel's dialog names it, `[$€-de-DE]`, is the code the
    /// choice makes.
    fn of(code: &str) -> Self {
        let code = canonical_format(code);
        let code = code.as_str();
        let start = Self::default();
        if code.is_empty() || code.eq_ignore_ascii_case("general") {
            return start;
        }
        if code == "@" {
            return Self {
                category: Category::Text,
                ..start
            };
        }
        // A type's code as it is, and then without its language and text
        // section, as the built-in `d-mmm-yy` is the Date type
        // `[$-409]d-mmm-yy;@` shows alike.
        let bare = |c: &'static str| {
            let c = c.strip_prefix("[$-409]").unwrap_or(c);
            c.strip_suffix(";@").unwrap_or(c)
        };
        for pass in [false, true] {
            for category in [
                Category::Date,
                Category::Time,
                Category::Fraction,
                Category::Special,
            ] {
                let types = category.types().iter();
                let at = match pass {
                    false => types.clone().position(|(_, c)| *c == code),
                    true => types.clone().position(|(_, c)| bare(c) == code),
                };
                if let Some(kind) = at {
                    return Self {
                        category,
                        kind,
                        ..start
                    };
                }
            }
        }
        // What a category makes of its boxes is tried until one is the
        // code: Number before Currency, whose code without a symbol is
        // Number's with the separator.
        for decimals in 0..=MAX_DECIMALS {
            for category in [Category::Percentage, Category::Scientific] {
                let choice = Self {
                    category,
                    decimals,
                    ..start
                };
                if choice.code().as_deref() == Some(code) {
                    return choice;
                }
            }
            for negative in 0..4 {
                for thousands in [false, true] {
                    let choice = Self {
                        category: Category::Number,
                        decimals,
                        thousands,
                        negative,
                        ..start
                    };
                    if choice.code().as_deref() == Some(code) {
                        return choice;
                    }
                }
            }
            for symbol in 1..SYMBOLS.len() {
                for negative in 0..4 {
                    let choice = Self {
                        category: Category::Currency,
                        decimals,
                        symbol,
                        negative,
                        ..start
                    };
                    if choice.code().as_deref() == Some(code) {
                        return choice;
                    }
                }
            }
            for symbol in 0..SYMBOLS.len() {
                let choice = Self {
                    category: Category::Accounting,
                    decimals,
                    symbol,
                    ..start
                };
                if choice.code().as_deref() == Some(code) {
                    return choice;
                }
            }
        }
        Self {
            category: Category::Custom,
            ..start
        }
    }
}

/// The format a code of the Number page makes; none typed is General.
fn code_format(code: &str) -> NumberFormat {
    match code.trim() {
        "" => NumberFormat::general(),
        _ => NumberFormat::new(code.to_owned()),
    }
}

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    /// The number format code, in the Custom category.
    Code,
    /// The decimal places of a number format.
    Decimals,
    /// The indent of the Alignment page.
    Indent,
    /// The degrees of the Alignment page's orientation.
    Degrees,
    /// A colour as `RRGGBB`, for the page's colour: what zcel has where
    /// Excel opens More Colors.
    Hex,
}

/// What the dialog's OK does with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    /// Format the selection.
    Selection,
    /// Hand the attributes set back as a conditional format's style.
    Conditional,
    /// Format the characters selected in the text being edited: the Font
    /// tab only, with super- and subscript, as Excel's dialog while a
    /// cell is edited.
    Characters,
}

/// The dialog, open on the selection.
pub(super) struct FormatDialog {
    sheet: SheetId,
    selection: CellRange,
    purpose: Purpose,
    tab: Tab,
    /// The style as it was when the dialog opened.
    original: CellStyle,
    /// The style being built.
    style: CellStyle,
    original_code: String,
    /// The number format's code: typed in Custom, made of `number`
    /// otherwise.
    code: TextBuffer,
    number: NumberChoice,
    decimals: TextBuffer,
    indent: TextBuffer,
    degrees: TextBuffer,
    hex: TextBuffer,
    /// The field with the caret, once Tab or a click has entered one.
    field: Option<Field>,
    /// The line the Border page's buttons draw; `None` takes a line away.
    border_style: Option<BorderStyle>,
    border_color: Option<Color>,
    /// The Fill page's colours and pattern, which the style's fill is
    /// made of.
    background: Option<Color>,
    pattern_color: Option<Color>,
    /// Whether the selection is one merged cell, as it was and as set.
    original_merged: bool,
    merged: bool,
    error: Option<String>,
    /// Characters raised or lowered, as they were and as set.
    original_script: VertAlign,
    script: VertAlign,
    /// The dialog has just opened, and its tab strip takes the focus.
    opening: bool,
}

impl FormatDialog {
    fn new(sheet: SheetId, selection: CellRange, style: CellStyle, code: &str) -> Self {
        let border_style = Side::ALL
            .iter()
            .find_map(|s| style.borders.get(*s))
            .map_or(BorderStyle::Thin, |b| b.style);
        let number = NumberChoice::of(code);
        let (background, pattern_color) = match style.fill_pattern {
            FillPattern::Solid => (style.fill, None),
            _ => (style.fill_background, style.fill),
        };
        let degrees = match style.rotation {
            Rotation::Degrees(d) => d,
            _ => 0,
        };
        Self {
            sheet,
            selection,
            purpose: Purpose::Selection,
            tab: Tab::Number,
            original: style,
            style,
            original_code: code.to_owned(),
            code: TextBuffer::new(code),
            number,
            decimals: TextBuffer::new(number.decimals.to_string()),
            indent: TextBuffer::new(style.indent.to_string()),
            degrees: TextBuffer::new(degrees.to_string()),
            hex: TextBuffer::default(),
            field: None,
            border_style: Some(border_style),
            border_color: None,
            background,
            pattern_color,
            original_merged: false,
            merged: false,
            error: None,
            original_script: VertAlign::Baseline,
            script: VertAlign::Baseline,
            opening: true,
        }
    }

    /// Turns to `tab`, its hex showing the colour it edits. No field has
    /// the caret until Tab or a click enters one, so Enter is OK.
    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.error = None;
        self.hex = TextBuffer::new(
            self.tab_color()
                .map_or_else(String::new, |c| format!("{:06X}", c.to_rgb())),
        );
        self.field = None;
    }

    /// Whether the page shown draws `field`.
    fn draws(&self, field: Field) -> bool {
        match field {
            Field::Code => self.tab == Tab::Number && self.number.category == Category::Custom,
            Field::Decimals => self.tab == Tab::Number && self.number.category.has_decimals(),
            Field::Indent | Field::Degrees => self.tab == Tab::Alignment,
            Field::Hex => matches!(self.tab, Tab::Font | Tab::Border | Tab::Fill),
        }
    }

    /// The field that takes what is typed: the current one, while the
    /// page draws it; a field another page draws takes nothing.
    fn typing(&self) -> Option<Field> {
        self.field.filter(|f| self.draws(*f))
    }

    fn text_of(&self, field: Field) -> &TextBuffer {
        match field {
            Field::Code => &self.code,
            Field::Decimals => &self.decimals,
            Field::Indent => &self.indent,
            Field::Degrees => &self.degrees,
            Field::Hex => &self.hex,
        }
    }

    /// The current field's text, while the page draws it.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        Some(match self.typing()? {
            Field::Code => &mut self.code,
            Field::Decimals => &mut self.decimals,
            Field::Indent => &mut self.indent,
            Field::Degrees => &mut self.degrees,
            Field::Hex => &mut self.hex,
        })
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.typing().map(|f| self.text_of(f))
    }

    /// Makes the format code of the Number page's boxes again, after one
    /// of them changed; in Custom the code stays as it is, to start from.
    fn recode(&mut self) {
        if let Some(code) = self.number.code() {
            self.code = TextBuffer::new(code);
        }
    }

    /// The degrees the text is turned by; none while it is stacked.
    fn turned(&self) -> i16 {
        match self.style.rotation {
            Rotation::Degrees(d) => d,
            _ => 0,
        }
    }

    /// Takes what is typed in the spin boxes as their values, once it
    /// reads as a number: the decimal places, the indent, the degrees.
    fn sync(&mut self) {
        if let Ok(n) = self.decimals.text().trim().parse::<u8>() {
            let n = n.min(MAX_DECIMALS);
            if n != self.number.decimals {
                self.number.decimals = n;
                self.recode();
            }
        }
        if let Ok(n) = self.indent.text().trim().parse::<u8>() {
            self.style.indent = n.min(MAX_INDENT);
        }
        // Six hex digits typed are the colour at once, as the sample
        // shows it; anything else waits for OK to say what is wrong.
        if self.typing() == Some(Field::Hex) {
            let text = self.hex.text().trim().trim_start_matches('#');
            if text.len() == 6
                && let Some(c) = Color::from_hex(text)
                && self.tab_color() != Some(c)
            {
                self.put_tab_color(Some(c));
            }
        }
        if let Ok(n) = self.degrees.text().trim().parse::<i16>() {
            let n = n.clamp(-90, 90);
            if n != self.turned() {
                self.style.rotation = match n {
                    0 => Rotation::None,
                    n => Rotation::Degrees(n),
                };
            }
        }
    }

    /// Steps the spin box `field` one up or down, within its range.
    fn step(&mut self, field: Field, up: bool) {
        self.sync();
        let by = |n: i16, (low, high): (i16, i16)| {
            (if up { n + 1 } else { n - 1 })
                .clamp(low, high)
                .to_string()
        };
        match field {
            Field::Decimals => {
                let range = (0, i16::from(MAX_DECIMALS));
                self.decimals = TextBuffer::new(by(i16::from(self.number.decimals), range));
            }
            Field::Indent => {
                let range = (0, i16::from(MAX_INDENT));
                self.indent = TextBuffer::new(by(i16::from(self.style.indent), range));
            }
            Field::Degrees => self.degrees = TextBuffer::new(by(self.turned(), (-90, 90))),
            Field::Code | Field::Hex => {}
        }
        self.sync();
    }

    /// The colour the current tab's hex edits.
    fn tab_color(&self) -> Option<Color> {
        match self.tab {
            Tab::Font => self.style.font_color,
            Tab::Fill => self.background,
            Tab::Border => self.border_color,
            _ => None,
        }
    }

    fn set_tab_color(&mut self, color: Option<Color>) {
        self.put_tab_color(color);
        self.hex =
            TextBuffer::new(color.map_or_else(String::new, |c| format!("{:06X}", c.to_rgb())));
        self.error = None;
    }

    /// Gives the current tab's colour `color`, leaving the hex as typed.
    fn put_tab_color(&mut self, color: Option<Color>) {
        match self.tab {
            Tab::Font => self.style.font_color = color,
            Tab::Fill => {
                self.background = color;
                self.fill();
            }
            // The colour is that of the lines drawn from now on, as the
            // style is.
            Tab::Border => self.border_color = color,
            _ => {}
        }
    }

    /// Makes the style's fill of the Fill page's colours and pattern: a
    /// solid fill is the background colour; a pattern is drawn in the
    /// pattern colour (black when automatic) over the background.
    fn fill(&mut self) {
        match self.style.fill_pattern {
            FillPattern::Solid => {
                self.style.fill = self.background;
                self.style.fill_background = None;
            }
            _ => {
                self.style.fill = Some(self.pattern_color.unwrap_or(Color::BLACK));
                self.style.fill_background = self.background;
            }
        }
    }

    /// Reads the hex field into the tab's colour.
    fn apply_hex(&mut self) {
        let text = self.hex.text().trim().trim_start_matches('#').to_owned();
        if text.is_empty() {
            self.set_tab_color(None);
            return;
        }
        match Color::from_hex(&text) {
            Some(c) => self.set_tab_color(Some(c)),
            None => {
                self.error = Some(format!(
                    "\u{201c}{text}\u{201d} is not a colour: type six hex digits, as in 1F75FE"
                ))
            }
        }
    }

    /// The line the Border page draws now, or none to take lines away.
    fn line(&self) -> Option<Border> {
        self.border_style.map(|style| Border {
            style,
            color: self.border_color,
        })
    }

    /// Toggles the border on `side`: off if it has the current line, else
    /// the current line.
    fn toggle_side(&mut self, side: Side) {
        let line = self.line();
        let now = self.style.borders.get(side);
        self.style
            .borders
            .set(side, if now == line { None } else { line });
    }

    /// Toggles the diagonal that goes up, or the one that goes down.
    fn toggle_diagonal(&mut self, up: bool) {
        let now = self.style.borders.diagonal;
        let (was_up, was_down) = now.map_or((false, false), |d| (d.up, d.down));
        let (up, down) = if up {
            (!was_up, was_down)
        } else {
            (was_up, !was_down)
        };
        let border = self.line().or(now.map(|d| d.border));
        self.style.borders.diagonal = match border {
            Some(border) if (up || down) && self.border_style.is_some() => {
                Some(Diagonal { border, up, down })
            }
            _ => None,
        };
    }

    /// Whether the font is the Normal style's, as the Normal font box
    /// says.
    fn normal_font(&self) -> bool {
        let s = &self.style;
        s.font_family.is_none()
            && s.font_size.is_none()
            && !s.bold
            && !s.italic
            && !s.strikethrough
            && s.underline == Underline::None
            && s.font_color.is_none()
            && s.script == Script::None
    }

    /// The style attributes that changed, as a patch.
    fn patch(&self) -> StylePatch {
        let (from, to) = (&self.original, &self.style);
        let mut p = StylePatch::default();
        macro_rules! diff {
            ($($f:ident),* $(,)?) => {
                $(if from.$f != to.$f { p.$f = Some(to.$f); })*
            };
        }
        diff!(
            font_family,
            font_size,
            bold,
            italic,
            underline,
            strikethrough,
            font_color,
            h_align,
            v_align,
            wrap,
            shrink,
            unlocked,
            formula_hidden,
            indent,
            rotation,
            script,
            reading_order,
        );
        if from.fill != to.fill
            || from.fill_pattern != to.fill_pattern
            || from.fill_background != to.fill_background
        {
            p.fill = Some(to.fill);
            p.fill_pattern = Some(to.fill_pattern);
            p.fill_background = Some(to.fill_background);
        }
        if from.borders.left != to.borders.left {
            p.left = Some(to.borders.left);
        }
        if from.borders.right != to.borders.right {
            p.right = Some(to.borders.right);
        }
        if from.borders.top != to.borders.top {
            p.top = Some(to.borders.top);
        }
        if from.borders.bottom != to.borders.bottom {
            p.bottom = Some(to.borders.bottom);
        }
        if from.borders.diagonal != to.borders.diagonal {
            p.diagonal = Some(to.borders.diagonal);
        }
        p
    }
}

pub(super) struct FormatCellsUi {
    pub(super) dialog: Option<FormatDialog>,
    pub(super) focus: FocusHandle,
    /// The fonts the Font page lists, by name.
    fonts: Rc<[SharedString]>,
}

impl FormatCellsUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            fonts: Rc::from([]),
        }
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(primary("1"), FormatCells, Some(CONTEXT))]
}

pub(super) fn menu_item() -> MenuItem {
    MenuItem::action("Format Cells…", FormatCells)
}

impl Workbook {
    /// Lists the fonts for the Font page: the system's, and the ones
    /// the book and `style` are in, by name.
    fn list_fonts(&mut self, style: &CellStyle, cx: &gpui::App) {
        let mut names: Vec<String> = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .filter(|n| !n.starts_with(['.', '@']))
            .collect();
        if names.is_empty() {
            names.extend(FAMILIES.map(str::to_owned));
        }
        names.sort_by_key(|n| n.to_lowercase());
        // The book's font and the cell's come first, as the theme's
        // fonts do in Excel's list, so the one selected is in sight.
        let first = [
            Some(self.state.book.default_font().family),
            style.font_family,
        ];
        for family in first.into_iter().flatten().rev() {
            names.insert(0, family.name().to_owned());
        }
        let mut seen = std::collections::HashSet::new();
        names.retain(|n| seen.insert(n.to_lowercase()));
        self.format_cells.fonts = names.into_iter().map(SharedString::from).collect();
    }

    pub(super) fn open_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // While text is edited the dialog formats its characters.
        if let Some(font) = self.state.entry_font() {
            let style = font.over(&self.state.style_at(self.state.active()));
            self.list_fonts(&style, cx);
            let mut d = FormatDialog::new(self.state.sheet(), self.state.selection(), style, "");
            d.purpose = Purpose::Characters;
            d.show(Tab::Font);
            d.original_script = font.vert_align;
            d.script = font.vert_align;
            self.format_cells.dialog = Some(d);
            window.focus(&self.format_cells.focus, cx);
            cx.notify();
            return;
        }
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let active = self.state.active();
        let style = self.state.style_at(active);
        let code = self
            .state
            .format_at(active)
            .map_or("", NumberFormat::code)
            .to_owned();
        self.list_fonts(&style, cx);
        let mut d = FormatDialog::new(self.state.sheet(), self.state.selection(), style, &code);
        d.original_merged = self.state.merge_at(active).is_some();
        d.merged = d.original_merged;
        self.format_cells.dialog = Some(d);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    /// Opens the dialog as [`FormatCells`] does, turned to `page`. While
    /// text is edited the dialog has its Font page alone and stays on it.
    pub(super) fn open_format_cells_on(
        &mut self,
        page: Tab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_format_cells(window, cx);
        if let Some(d) = &mut self.format_cells.dialog
            && d.purpose == Purpose::Selection
        {
            d.show(page);
        }
    }

    /// Opens the dialog to build a conditional format's style, starting
    /// from `initial`; OK hands the attributes set to
    /// [`Workbook::take_conditional_format`].
    pub(super) fn open_format_for_rule(
        &mut self,
        initial: &StylePatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut style = CellStyle::default();
        initial.apply(&mut style);
        self.list_fonts(&style, cx);
        let mut d = FormatDialog::new(self.state.sheet(), self.state.selection(), style, "");
        d.original = CellStyle::default();
        d.purpose = Purpose::Conditional;
        d.show(Tab::Font);
        self.format_cells.dialog = Some(d);
        window.focus(&self.format_cells.focus, cx);
        cx.notify();
    }

    fn close_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.format_cells.dialog = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// OK: applies what changed, style and number format together as
    /// one undo step.
    fn apply_format_cells(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut d) = self.format_cells.dialog.take() else {
            return;
        };
        d.sync();
        if d.typing() == Some(Field::Hex) {
            d.apply_hex();
            if d.error.is_some() {
                self.format_cells.dialog = Some(d);
                cx.notify();
                return;
            }
        }
        let patch = d.patch();
        if d.purpose == Purpose::Characters {
            let script = (d.script != d.original_script).then_some(d.script);
            self.close_format_cells(window, cx);
            self.update(cx, |s| {
                s.format_entry_characters(&patch, script);
            });
            return;
        }
        if d.purpose == Purpose::Conditional {
            self.close_format_cells(window, cx);
            self.take_conditional_format(patch, window, cx);
            return;
        }
        // The code is taken as it is: a trailing space can be part of it,
        // as in Excel's euro accounting format, which ends `_ `.
        let code = d.code.text().to_owned();
        let format = if code != d.original_code {
            Some(
                if code.trim().is_empty() || code.eq_ignore_ascii_case("general") {
                    NumberFormat::general()
                } else {
                    NumberFormat::new(code)
                },
            )
        } else {
            None
        };
        let merge = (d.merged != d.original_merged).then_some(d.merged);
        self.close_format_cells(window, cx);
        let mut merged = Ok(0);
        self.update(cx, |s| {
            let undo_len = s.undo_len();
            match merge {
                // A selection that cannot be merged stays as it is.
                Some(true) => merged = s.merge_cells(MergeKind::Merge),
                Some(false) => s.unmerge_cells(),
                None => {}
            }
            if !patch.is_empty() {
                s.set_style(patch);
            }
            if let Some(format) = format {
                s.set_number_format(format);
            }
            s.merge_changes_since(undo_len);
        });
        // What the merge discarded, or why it could not merge, is said as
        // the ribbon's Merge says it.
        if merge == Some(true) {
            self.notice = super::merges::merge_notice(merged);
        }
    }

    /// The Number page's Sample: the active cell's value as `code` shows
    /// it; an empty cell shows nothing, as in Excel.
    fn number_sample(&self, code: &str) -> String {
        match self.state.value(self.state.active()) {
            Some(CellValue::Number(n)) => {
                code_format(code).format_in(*n, self.state.book.date_system())
            }
            Some(CellValue::Text(t)) => t.clone(),
            _ => String::new(),
        }
    }

    fn edit_format_cells(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut FormatDialog)) {
        if let Some(d) = &mut self.format_cells.dialog {
            f(d);
            cx.notify();
        }
    }

    #[track_caller]
    fn fc_check(
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut FormatDialog) + 'static,
    ) -> Stateful<Div> {
        dialog::checkbox(label, checked, cx, move |this, _, cx| {
            this.edit_format_cells(cx, &toggle);
        })
    }

    /// A combo box of the dialog (see [`widgets::combo`]): `set` runs
    /// with the place of the option chosen.
    #[track_caller]
    fn fc_combo(
        name: &str,
        options: &[&'static str],
        selected: Option<usize>,
        unavailable: &[usize],
        width: f32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut FormatDialog, usize) + 'static,
    ) -> Stateful<Div> {
        let options: Vec<SharedString> = options.iter().map(|o| (*o).into()).collect();
        widgets::combo(
            name,
            &options,
            selected,
            unavailable,
            width,
            cx,
            move |this, i, _, cx| this.edit_format_cells(cx, |d| set(d, i)),
        )
    }

    /// A combo box that shows a colour and drops the palette under
    /// "Automatic": `set` runs with the colour chosen.
    #[track_caller]
    fn fc_color(
        name: &str,
        current: Option<Color>,
        width: f32,
        cx: &mut Context<Self>,
        set: impl Fn(&mut FormatDialog, Option<Color>) + 'static,
    ) -> Stateful<Div> {
        let palette = palette();
        let swatches: Vec<widgets::Swatch> = palette
            .iter()
            .map(|(name, rgb)| (name.clone(), gpui::rgb(*rgb)))
            .collect();
        let selected = match current {
            None => Some(0),
            Some(c) => palette
                .iter()
                .position(|(_, rgb)| *rgb == c.to_rgb())
                .map(|i| i + 1),
        };
        let other = current.map(|c| {
            let name = SharedString::from(format!("#{:06X}", c.to_rgb()));
            (name, super::styling::color(c))
        });
        widgets::color_combo(
            name,
            "Automatic",
            &swatches,
            selected,
            other,
            10,
            width,
            cx,
            move |this, i, _, cx| {
                let color = i.checked_sub(1).map(|i| Color::rgb(palette[i].1));
                this.edit_format_cells(cx, |d| set(d, color));
            },
        )
    }

    /// A list of the dialog named `name`, `height` high, with `rows` and
    /// the `selected` one lit; the rows at the places in `red` are shown
    /// in red, as negative numbers in red are. `pick` runs with the
    /// place of the row chosen.
    fn fc_list(
        name: &'static str,
        height: f32,
        rows: &[SharedString],
        selected: Option<usize>,
        red: &[usize],
        cx: &mut Context<Self>,
        pick: impl Fn(&mut FormatDialog, usize) + 'static,
    ) -> Stateful<Div> {
        let pick = Rc::new(pick);
        let list = widgets::list_box(name, height);
        let rows: Vec<Stateful<Div>> = rows
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let pick = pick.clone();
                let row = widgets::row(
                    i,
                    text.clone(),
                    selected == Some(i),
                    false,
                    cx,
                    move |this, _, cx| this.edit_format_cells(cx, |d| pick(d, i)),
                );
                if red.contains(&i) && selected != Some(i) {
                    row.text_color(colors::danger_fg())
                } else {
                    row
                }
            })
            .collect();
        list.children(rows)
    }

    /// The text of the field `field`, with the caret while it is the
    /// current one; a click enters it.
    fn fc_text(
        &self,
        field: Field,
        d: &FormatDialog,
        active: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let content = if active {
            self.text_view(Surface::Field(TextTarget::FormatCells), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.text_of(field).text().to_owned()))
        };
        div().w_full().child(content).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                window.focus(&this.format_cells.focus, cx);
                let same = this
                    .format_cells
                    .dialog
                    .as_ref()
                    .is_some_and(|d| d.field == Some(field));
                if same {
                    this.text_mouse_down(
                        Surface::Field(TextTarget::FormatCells),
                        event,
                        window,
                        cx,
                    );
                } else {
                    this.edit_format_cells(cx, |d| d.field = Some(field));
                }
            }),
        )
    }

    fn fc_active(&self, field: Field, d: &FormatDialog, window: &Window) -> bool {
        d.field == Some(field) && self.format_cells.focus.is_focused(window)
    }

    /// A text field of the dialog, named `name`.
    fn fc_field(
        &self,
        field: Field,
        name: &str,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.fc_active(field, d, window);
        let el = self.fc_text(field, d, active, window, cx);
        let el = dialog::field(
            el,
            name,
            d.text_of(field).text(),
            false,
            active,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = Some(field)),
        );
        controls::text_field(el, active, false)
    }

    /// A spin box of the dialog, named `name`: what is typed in it is its
    /// value, and the arrows step it.
    fn fc_spin(
        &self,
        field: Field,
        name: &str,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = self.fc_active(field, d, window);
        let content = self.fc_text(field, d, active, window, cx);
        widgets::spin(
            name,
            d.text_of(field).text(),
            content,
            active,
            SPIN_W,
            cx,
            move |this, _, cx| this.edit_format_cells(cx, |d| d.field = Some(field)),
            move |this, up, _, cx| this.edit_format_cells(cx, |d| d.step(field, up)),
        )
    }

    /// The hex of the page's colour with its label: what zcel has where
    /// Excel opens More Colors.
    fn fc_hex(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        row()
            .child(dialog::label("He&x:"))
            .child(self.fc_field(Field::Hex, "Hex", d, window, cx).w(px(HEX_W)))
    }

    fn fc_number_page(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let n = d.number;
        let category = n.category;
        let names: Vec<SharedString> = Category::ALL.iter().map(|c| c.label().into()).collect();
        let at = Category::ALL.iter().position(|c| *c == category);
        let categories = stack()
            .w(px(CATEGORY_W))
            .flex_none()
            .child(dialog::label("&Category:"))
            .child(Self::fc_list(
                "Category",
                CATEGORY_H,
                &names,
                at,
                &[],
                cx,
                |d, i| {
                    d.number.category = Category::ALL[i];
                    d.number.kind = 0;
                    d.recode();
                },
            ));
        let code = d.code.text().to_owned();
        let format = code_format;
        let system = self.state.book.date_system();
        let sample = self.number_sample(&code);
        let mut page = stack()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .mt(px(tokens::TYPE_BODY.line))
            .child(framed(
                "Sample",
                div()
                    .min_h(px(tokens::TYPE_BODY.line))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(SharedString::from(sample)),
            ));
        if category.has_decimals() {
            page = page.child(
                row()
                    .child(dialog::label("&Decimal places:"))
                    .child(self.fc_spin(Field::Decimals, "Decimal places", d, window, cx)),
            );
        }
        if category == Category::Number {
            page = page.child(Self::fc_check(
                "&Use 1000 Separator (,)",
                n.thousands,
                cx,
                |d| {
                    d.number.thousands ^= true;
                    d.recode();
                },
            ));
        }
        if matches!(category, Category::Currency | Category::Accounting) {
            let symbols = SYMBOLS.map(|s| s.name);
            page = page.child(row().child(dialog::label("&Symbol:")).child(Self::fc_combo(
                "Symbol",
                &symbols,
                Some(n.symbol),
                &[],
                SYMBOL_W,
                cx,
                |d, i| {
                    d.number.symbol = i;
                    d.recode();
                },
            )));
        }
        if matches!(category, Category::Number | Category::Currency) {
            let rows: Vec<SharedString> = (0..4)
                .map(|negative| {
                    let code = NumberChoice { negative, ..n }.code().unwrap_or_default();
                    format(&code).format_in(-1234.1, system).into()
                })
                .collect();
            page = page.child(stack().child(dialog::label("&Negative numbers:")).child(
                Self::fc_list(
                    "Negative numbers",
                    NEGATIVE_H,
                    &rows,
                    Some(n.negative),
                    &[1, 3],
                    cx,
                    |d, i| {
                        d.number.negative = i;
                        d.recode();
                    },
                ),
            ));
        }
        let types = category.types();
        if !types.is_empty() {
            let rows: Vec<SharedString> = types
                .iter()
                .map(|(name, code)| match *name {
                    "" => format(code).format_in(SAMPLE_DATE, system).into(),
                    name => name.into(),
                })
                .collect();
            page = page.child(stack().child(dialog::label("&Type:")).child(Self::fc_list(
                "Type",
                TYPE_H,
                &rows,
                Some(n.kind),
                &[],
                cx,
                |d, i| {
                    d.number.kind = i;
                    d.recode();
                },
            )));
        }
        if matches!(
            category,
            Category::Date | Category::Time | Category::Special
        ) {
            page = page.child(
                stack()
                    .child(widgets::disabled_label("&Locale (location):"))
                    .child(widgets::disabled_combo(
                        "Locale (location)",
                        "English (United States)",
                        LOCALE_W,
                    )),
            );
        }
        if category == Category::Custom {
            let rows: Vec<SharedString> = CUSTOM.iter().map(|c| (*c).into()).collect();
            let at = CUSTOM
                .iter()
                .position(|c| *c == code || (code.is_empty() && c.eq_ignore_ascii_case("general")));
            page = page
                .child(
                    stack()
                        .child(dialog::label("&Type:"))
                        .child(self.fc_field(Field::Code, "Type", d, window, cx))
                        .child(Self::fc_list(
                            "Format codes",
                            CUSTOM_H,
                            &rows,
                            at,
                            &[],
                            cx,
                            |d, i| d.code = TextBuffer::new(CUSTOM[i]),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .child(dialog::disabled_button("&Delete").min_w(px(controls::BUTTON_W))),
                );
        }
        // General and Text say what they are beside the list; the others
        // under it, the page's whole width.
        let beside = matches!(category, Category::General | Category::Text);
        if beside {
            page = page.child(div().child(category.about()));
        }
        stack()
            .gap_2()
            .child(div().flex().gap_2p5().child(categories).child(page))
            .when(!beside, |el| el.child(div().child(category.about())))
    }

    fn fc_alignment_page(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let style = &d.style;
        let h_at = H_ALIGNS.iter().position(|(_, a)| *a == Some(style.h_align));
        let v_at = V_ALIGNS.iter().position(|(_, a)| *a == Some(style.v_align));
        let missing = |options: &[bool]| -> Vec<usize> {
            (0..options.len()).filter(|i| options[*i]).collect()
        };
        let h_missing = missing(&H_ALIGNS.map(|(_, a)| a.is_none()));
        let v_missing = missing(&V_ALIGNS.map(|(_, a)| a.is_none()));
        // Made in the order Tab takes them in, which is Excel's.
        let horizontal = stack()
            .child(dialog::label("&Horizontal:"))
            .child(Self::fc_combo(
                "Horizontal",
                &H_ALIGNS.map(|(name, _)| name),
                h_at,
                &h_missing,
                ALIGN_W,
                cx,
                |d, i| {
                    if let Some(a) = H_ALIGNS[i].1 {
                        d.style.h_align = a;
                    }
                },
            ));
        let indent = stack().child(dialog::label("&Indent:")).child(self.fc_spin(
            Field::Indent,
            "Indent",
            d,
            window,
            cx,
        ));
        let vertical = stack()
            .child(dialog::label("&Vertical:"))
            .child(Self::fc_combo(
                "Vertical",
                &V_ALIGNS.map(|(name, _)| name),
                v_at,
                &v_missing,
                ALIGN_W,
                cx,
                |d, i| {
                    if let Some(a) = V_ALIGNS[i].1 {
                        d.style.v_align = a;
                    }
                },
            ));
        let wrap = Self::fc_check("&Wrap text", style.wrap, cx, |d| d.style.wrap ^= true);
        let shrink = Self::fc_check("Shrin&k to fit", style.shrink, cx, |d| {
            d.style.shrink ^= true
        });
        let merge = match d.purpose {
            Purpose::Selection => {
                Self::fc_check("&Merge cells", d.merged, cx, |d| d.merged ^= true)
            }
            _ => dialog::disabled_checkbox("&Merge cells", false),
        };
        let direction_at = DIRECTIONS
            .iter()
            .position(|(_, o)| *o == style.reading_order);
        let direction_label = dialog::label("&Text direction:");
        let direction = Self::fc_combo(
            "Text direction",
            &DIRECTIONS.map(|(name, _)| name),
            direction_at,
            &[],
            DIRECTION_W,
            cx,
            |d, i| d.style.reading_order = DIRECTIONS[i].1,
        );
        let degrees_label = dialog::label("&Degrees");
        let degrees = self.fc_spin(Field::Degrees, "Degrees", d, window, cx);
        let stacked = style.rotation == Rotation::Stacked;
        let vertical_text = widgets::toggle(
            "Vertical Text",
            stacked,
            stack()
                .items_center()
                .gap_0()
                .children(["T", "e", "x", "t"]),
            cx,
            |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    d.style.rotation = match d.style.rotation {
                        Rotation::Stacked => Rotation::None,
                        _ => Rotation::Stacked,
                    };
                    d.degrees = TextBuffer::new("0");
                });
            },
        )
        .w(px(STACKED_W))
        .h(px(STACKED_H));
        let left = stack()
            .flex_1()
            .gap_1p5()
            .child(heading("Text alignment"))
            .child(
                stack()
                    .ml_2p5()
                    .gap_1p5()
                    .child(div().flex().gap_2p5().child(horizontal).child(indent))
                    .child(vertical)
                    .child(dialog::disabled_checkbox("Justify distribut&ed", false)),
            )
            .child(heading("Text control"))
            .child(
                stack()
                    .ml_2p5()
                    .gap_1()
                    .child(wrap)
                    .child(shrink)
                    .child(merge),
            )
            .child(heading("Right-to-left"))
            .child(stack().ml_2p5().child(direction_label).child(direction));
        let orientation = framed(
            "Orientation",
            stack()
                .gap_2()
                .child(vertical_text)
                .child(row().child(degrees).child(degrees_label)),
        )
        .w(px(ORIENTATION_W))
        .flex_none();
        div().flex().gap_2p5().child(left).child(orientation)
    }

    fn fc_font_page(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let style = &d.style;
        let default = self.state.book.default_font();
        let fonts = self.format_cells.fonts.clone();
        let shown = style.font_family.unwrap_or(default.family).name();
        let font_at = fonts.iter().position(|f| f.eq_ignore_ascii_case(shown));
        let default_name = default.family.name();
        let font = stack()
            .w(px(FONT_W))
            .flex_none()
            .child(dialog::label("&Font:"))
            .child({
                let fonts = fonts.clone();
                Self::fc_list(
                    "Font",
                    FONT_LIST_H,
                    &self.format_cells.fonts,
                    font_at,
                    &[],
                    cx,
                    move |d, i| {
                        let name = &fonts[i];
                        d.style.font_family = (!name.eq_ignore_ascii_case(default_name))
                            .then(|| FontFamily::named(name));
                    },
                )
            });
        let styles: Vec<SharedString> = FONT_STYLES.iter().map(|s| (*s).into()).collect();
        let style_at = usize::from(style.italic) + 2 * usize::from(style.bold);
        let font_style = stack()
            .w(px(FONT_STYLE_W))
            .flex_none()
            .child(dialog::label("F&ont style:"))
            .child(Self::fc_list(
                "Font style",
                FONT_LIST_H,
                &styles,
                Some(style_at),
                &[],
                cx,
                |d, i| {
                    d.style.italic = i % 2 == 1;
                    d.style.bold = i >= 2;
                },
            ));
        let default_points = default.size.points();
        let points = style.font_size.map_or(default_points, FontSize::points);
        let sizes: Vec<SharedString> = SIZES.iter().map(|s| s.to_string().into()).collect();
        let size = stack()
            .flex_1()
            .min_w_0()
            .child(dialog::label("&Size:"))
            .child(Self::fc_list(
                "Size",
                FONT_LIST_H,
                &sizes,
                SIZES.iter().position(|s| *s == points),
                &[],
                cx,
                move |d, i| {
                    let points = SIZES[i];
                    d.style.font_size =
                        (points != default_points).then(|| FontSize::from_points(points));
                },
            ));
        // Excel's order: the effects come before the row over them.
        let strike = Self::fc_check("Stri&kethrough", style.strikethrough, cx, |d| {
            d.style.strikethrough ^= true
        });
        let mut script = |label: &'static str, v: VertAlign| match d.purpose {
            Purpose::Characters => Self::fc_check(label, d.script == v, cx, move |d| {
                d.script = if d.script == v {
                    VertAlign::Baseline
                } else {
                    v
                };
            }),
            // A whole cell is raised or lowered as its characters are;
            // the two boxes are one choice, as in Excel.
            Purpose::Selection => {
                let to = match v {
                    VertAlign::Superscript => Script::Superscript,
                    _ => Script::Subscript,
                };
                Self::fc_check(label, d.style.script == to, cx, move |d| {
                    d.style.script = if d.style.script == to {
                        Script::None
                    } else {
                        to
                    };
                })
            }
            // A conditional format neither raises nor lowers, as Excel's.
            Purpose::Conditional => dialog::disabled_checkbox(label, false),
        };
        let superscript = script("Sup&erscript", VertAlign::Superscript);
        let subscript = script("Su&bscript", VertAlign::Subscript);
        let underline_at = UNDERLINES
            .iter()
            .position(|(_, u)| *u == Some(style.underline));
        let underline = stack()
            .w(px(FONT_W))
            .flex_none()
            .child(dialog::label("&Underline:"))
            .child(Self::fc_combo(
                "Underline",
                &UNDERLINES.map(|(name, _)| name),
                underline_at,
                &[],
                FONT_W,
                cx,
                |d, i| {
                    if let Some(u) = UNDERLINES[i].1 {
                        d.style.underline = u;
                    }
                },
            ));
        let color = stack()
            .w(px(FONT_STYLE_W))
            .flex_none()
            .child(dialog::label("&Color:"))
            .child(Self::fc_color(
                "Color",
                style.font_color,
                FONT_STYLE_W,
                cx,
                |d, color| d.style.font_color = color,
            ));
        let normal = Self::fc_check("&Normal font", d.normal_font(), cx, |d| {
            let s = &mut d.style;
            s.font_family = None;
            s.font_size = None;
            s.bold = false;
            s.italic = false;
            s.strikethrough = false;
            s.underline = Underline::None;
            s.font_color = None;
            s.script = Script::None;
        });
        let hex = self.fc_hex(d, window, cx);
        let preview = div()
            .h(px(PREVIEW_H))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(super::styling::styled_text(div(), style).child("AaBbCcYyZz"));
        stack()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2p5()
                    .child(font)
                    .child(font_style)
                    .child(size),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2p5()
                    .child(underline)
                    .child(color)
                    .child(normal),
            )
            .child(
                div()
                    .flex()
                    .gap_2p5()
                    .child(
                        framed(
                            "Effects",
                            stack()
                                .gap_1()
                                .child(strike)
                                .child(superscript)
                                .child(subscript),
                        )
                        .w(px(FONT_W))
                        .flex_none(),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .min_w_0()
                            .gap_1p5()
                            .child(hex)
                            .child(framed("Preview", preview)),
                    ),
            )
    }

    fn fc_border_page(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let borders = d.style.borders;
        // Made in the order Tab takes them in, which is Excel's: the
        // line, its colour, the presets, then the sides.
        let style_label = dialog::label("&Style:");
        let mut lines: Vec<Stateful<Div>> = LINES
            .iter()
            .map(|(name, style)| {
                let style = *style;
                widgets::radio_cell(
                    *name,
                    d.border_style == style,
                    line_sample(style),
                    cx,
                    move |this, _, cx| this.edit_format_cells(cx, |d| d.border_style = style),
                )
                .w(px(LINE_W))
                .h(px(LINE_H_CELL))
            })
            .collect();
        let ids: Vec<gpui::ElementId> = lines
            .iter_mut()
            .filter_map(|l| l.interactivity().element_id.clone())
            .collect();
        dialog::join_radios(&ids);
        let right = lines.split_off(LINES.len() / 2);
        let color = stack()
            .child(dialog::label("&Color:"))
            .child(Self::fc_color(
                "Color",
                d.border_color,
                LINE_COLOR_W,
                cx,
                |d, color| {
                    d.border_color = color;
                    d.hex = TextBuffer::new(
                        color.map_or_else(String::new, |c| format!("{:06X}", c.to_rgb())),
                    );
                },
            ));
        let hex = self.fc_hex(d, window, cx);
        let none = dialog::button("&None", cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| {
                for side in Side::ALL {
                    d.style.borders.set(side, None);
                }
                d.style.borders.diagonal = None;
            });
        });
        let outline = dialog::button("&Outline", cx, |this, _, cx| {
            this.edit_format_cells(cx, |d| {
                let line = d.line();
                for side in Side::ALL {
                    d.style.borders.set(side, line);
                }
            });
        });
        let mut side = |label: &'static str, side: Side| {
            let on = borders.get(side).is_some();
            widgets::toggle(
                label,
                on,
                side_picture(Some(side)),
                cx,
                move |this, _, cx| {
                    this.edit_format_cells(cx, |d| d.toggle_side(side));
                },
            )
            .size(px(SIDE))
        };
        let left = side("&Left", Side::Left);
        let top = side("&Top", Side::Top);
        let bottom = side("&Bottom", Side::Bottom);
        let right_side = side("&Right", Side::Right);
        let diagonal = borders.diagonal;
        let mut slanted = |label: &'static str, up: bool, picture: &'static str| {
            let on = diagonal.is_some_and(|d| if up { d.up } else { d.down });
            widgets::toggle(label, on, picture, cx, move |this, _, cx| {
                this.edit_format_cells(cx, |d| d.toggle_diagonal(up));
            })
            .size(px(SIDE))
        };
        let down = slanted("&Diagonal Down", false, "\u{2572}");
        let up = slanted("Diagonal &Up", true, "\u{2571}");
        let off = |label: &'static str| {
            widgets::disabled_toggle(label, side_picture(None)).size(px(SIDE))
        };
        let edge = |side: Side| {
            borders.get(side).map(|b| {
                let thick = match b.style {
                    BorderStyle::Thick => 3.,
                    BorderStyle::Medium
                    | BorderStyle::MediumDashed
                    | BorderStyle::MediumDashDot
                    | BorderStyle::MediumDashDotDot
                    | BorderStyle::SlantDashDot
                    | BorderStyle::Double => 2.,
                    _ => 1.,
                };
                let el = div().absolute();
                let el = match b.color {
                    Some(c) => el.bg(super::styling::color(c)),
                    None => el.bg(colors::fg1()),
                };
                match side {
                    Side::Top => el.top_0().left_0().right_0().h(px(thick)),
                    Side::Bottom => el.bottom_0().left_0().right_0().h(px(thick)),
                    Side::Left => el.left_0().top_0().bottom_0().w(px(thick)),
                    Side::Right => el.right_0().top_0().bottom_0().w(px(thick)),
                }
            })
        };
        let preview = div()
            .w(px(BORDER_PREVIEW_W))
            .h(px(BORDER_PREVIEW_H))
            .flex_none()
            .p_2p5()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors::fg3())
                    .child("Text")
                    .children(Side::ALL.into_iter().filter_map(edge)),
            );
        let line = framed(
            "Line",
            stack()
                .gap_1p5()
                .child(style_label)
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(stack().gap_0().children(lines))
                        .child(stack().gap_0().children(right)),
                )
                .child(color)
                .child(hex),
        )
        .flex_none();
        let presets = div()
            .flex()
            .ml_2p5()
            .gap(px(controls::BUTTON_GAP))
            .children(
                [none, outline, dialog::disabled_button("&Inside")]
                    .map(|b| b.min_w(px(controls::BUTTON_W))),
            );
        let sides = stack()
            .ml_2p5()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        stack()
                            .h(px(BORDER_PREVIEW_H))
                            .justify_between()
                            .child(top)
                            .child(off("&Horizontal"))
                            .child(bottom),
                    )
                    .child(preview),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(up)
                    .child(
                        div()
                            .w(px(BORDER_PREVIEW_W))
                            .flex()
                            .justify_between()
                            .child(left)
                            .child(off("&Vertical"))
                            .child(right_side),
                    )
                    .child(down),
            );
        stack()
            .gap_2()
            .child(
                div().flex().gap_2p5().child(line).child(
                    stack()
                        .flex_1()
                        .gap_1p5()
                        .child(heading("Presets"))
                        .child(presets)
                        .child(heading("Border"))
                        .child(sides),
                ),
            )
            .child(
                "The selected border style can be applied by clicking the presets or the buttons \
                 above.",
            )
    }

    fn fc_fill_page(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let background = d.background;
        // Made before the label, whose key is the palette's.
        let no_color = widgets::toggle(
            "No Color",
            background.is_none(),
            "No Color",
            cx,
            |this, _, cx| {
                this.edit_format_cells(cx, |d| {
                    d.show(Tab::Fill);
                    d.set_tab_color(None);
                });
            },
        )
        .w(px(PALETTE_W));
        let label = dialog::label("Background &Color:");
        let swatches = widgets::swatches("Background Color", 10, || {
            palette()
                .into_iter()
                .map(|(name, rgb)| {
                    let chosen = background.is_some_and(|c| c.to_rgb() == rgb);
                    widgets::swatch(
                        name,
                        Some(gpui::rgb(rgb)),
                        chosen,
                        10,
                        cx,
                        move |this, _, cx| {
                            this.edit_format_cells(cx, |d| {
                                d.set_tab_color(Some(Color::rgb(rgb)));
                            });
                        },
                    )
                })
                .collect()
        });
        let effects = dialog::disabled_button("F&ill Effects\u{2026}");
        let hex = self.fc_hex(d, window, cx);
        let pattern_color = stack()
            .child(dialog::label("P&attern Color:"))
            .child(Self::fc_color(
                "Pattern Color",
                d.pattern_color,
                PATTERN_W,
                cx,
                |d, color| {
                    d.pattern_color = color;
                    d.fill();
                },
            ));
        let pattern_at = PATTERNS
            .iter()
            .position(|(p, _)| *p == d.style.fill_pattern);
        let pattern = stack()
            .child(dialog::label("&Pattern Style:"))
            .child(Self::fc_combo(
                "Pattern Style",
                &PATTERNS.map(|(_, name)| name),
                pattern_at,
                &[],
                PATTERN_W,
                cx,
                |d, i| {
                    d.style.fill_pattern = PATTERNS[i].0;
                    d.fill();
                },
            ));
        let sample = div()
            .h(px(FILL_SAMPLE_H))
            .when_some(d.style.shown_fill(), |el, c| {
                el.bg(super::styling::color(c))
            });
        stack()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_8()
                    .child(
                        stack()
                            .gap_1()
                            .child(label)
                            .child(no_color)
                            .child(swatches)
                            .child(row().mt_1().child(effects).child(hex)),
                    )
                    .child(stack().gap_1p5().child(pattern_color).child(pattern)),
            )
            .child(framed("Sample", sample))
    }

    fn fc_protection_page(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        stack()
            .gap_1()
            .child(Self::fc_check("&Locked", !d.style.unlocked, cx, |d| {
                d.style.unlocked ^= true
            }))
            .child(Self::fc_check("H&idden", d.style.formula_hidden, cx, |d| {
                d.style.formula_hidden ^= true
            }))
            .child(
                "Locking cells or hiding formulas has no effect until you protect the worksheet \
                 (Sheet menu, Protect Sheet).",
            )
    }

    pub(super) fn render_format_cells(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let still_open = self.format_cells.dialog.as_ref().is_some_and(|d| {
            d.sheet == self.state.sheet() && d.selection == self.state.selection()
        });
        if !still_open {
            self.format_cells.dialog = None;
            return None;
        }
        if let Some(d) = &mut self.format_cells.dialog {
            d.sync();
        }
        let d = self.format_cells.dialog.as_ref()?;
        let shown: &[Tab] = match d.purpose {
            Purpose::Selection => &Tab::ALL,
            Purpose::Conditional => &[Tab::Font, Tab::Border, Tab::Fill],
            Purpose::Characters => &[Tab::Font],
        };
        let mut tabs: Vec<Stateful<Div>> = shown
            .iter()
            .copied()
            .map(|tab| {
                widgets::tab(tab.label(), tab == d.tab, cx, move |this, _, cx| {
                    this.edit_format_cells(cx, |d| d.show(tab))
                })
            })
            .collect();
        let on_tab = shown
            .iter()
            .position(|t| *t == d.tab)
            .and_then(|i| tabs[i].interactivity().element_id.clone());
        let strip = widgets::tabs("Format Cells", tabs);
        let body = match d.tab {
            Tab::Number => self.fc_number_page(d, window, cx),
            Tab::Alignment => self.fc_alignment_page(d, window, cx),
            Tab::Font => self.fc_font_page(d, window, cx),
            Tab::Border => self.fc_border_page(d, window, cx),
            Tab::Fill => self.fc_fill_page(d, window, cx),
            Tab::Protection => self.fc_protection_page(d, cx),
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_format_cells),
            dialog::button("Cancel", cx, Self::close_format_cells),
        ]);
        let title = match d.purpose {
            Purpose::Selection | Purpose::Characters => "Format Cells",
            Purpose::Conditional => "Format for the Rule",
        };
        let error = d.error.clone();
        let opening = d.opening;
        let panel = self.text_keys(
            dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.format_cells.focus)
                .child(strip)
                .child(widgets::page().h(px(PAGE_H)).p_2p5().child(body))
                .children(error.map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::danger_fg())
                        .child(SharedString::from(e))
                }))
                .child(buttons)
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_format_cells(window, cx)),
                ),
            TextTarget::FormatCells,
            cx,
        );
        // The dialog opens with the focus on its tab strip, as Excel's.
        if opening {
            if let Some(d) = &mut self.format_cells.dialog {
                d.opening = false;
            }
            if let Some(id) = on_tab {
                self.dialog_keys.start_on(id);
                // Drawn again, with the focus where it now is.
                let this = cx.entity();
                cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
            }
        }
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }
}

const DIALOG_W: f32 = 522.;
const PAGE_H: f32 = 420.;
const SPIN_W: f32 = 61.;
const HEX_W: f32 = 72.;
const CATEGORY_W: f32 = 127.;
const CATEGORY_H: f32 = 288.;
const SYMBOL_W: f32 = 200.;
const NEGATIVE_H: f32 = 4. * controls::LIST_ROW_H + 2.;
const TYPE_H: f32 = 7. * controls::LIST_ROW_H + 2.;
const CUSTOM_H: f32 = 10. * controls::LIST_ROW_H + 2.;
const LOCALE_W: f32 = 240.;
const ALIGN_W: f32 = 143.;
const DIRECTION_W: f32 = 95.;
const ORIENTATION_W: f32 = 134.;
const STACKED_W: f32 = 25.;
const STACKED_H: f32 = 90.;
const FONT_W: f32 = 243.;
const FONT_STYLE_W: f32 = 119.;
const FONT_LIST_H: f32 = 6. * controls::LIST_ROW_H + 2.;
const PREVIEW_H: f32 = 60.;
const LINE_W: f32 = 54.;
const LINE_H_CELL: f32 = 18.;
const LINE_COLOR_W: f32 = 119.;
const SIDE: f32 = 25.;
const BORDER_PREVIEW_W: f32 = 158.;
const BORDER_PREVIEW_H: f32 = 107.;
const PALETTE_W: f32 = 10. * (controls::SWATCH + controls::SWATCH_GAP) - controls::SWATCH_GAP;
const PATTERN_W: f32 = 182.;
const FILL_SAMPLE_H: f32 = 54.;

/// The moment the Type lists show dates and times of: 14 March 2012,
/// 1:30:55 in the afternoon, as Excel's do.
const SAMPLE_DATE: f64 = 40_982.563_252_314_8;

const H_ALIGNS: [(&str, Option<HAlign>); 8] = [
    ("General", Some(HAlign::General)),
    ("Left (Indent)", Some(HAlign::Left)),
    ("Center", Some(HAlign::Center)),
    ("Right (Indent)", Some(HAlign::Right)),
    ("Fill", Some(HAlign::Fill)),
    ("Justify", Some(HAlign::Justify)),
    ("Center Across Selection", Some(HAlign::CenterAcross)),
    ("Distributed (Indent)", Some(HAlign::Distributed)),
];
const V_ALIGNS: [(&str, Option<VAlign>); 5] = [
    ("Top", Some(VAlign::Top)),
    ("Center", Some(VAlign::Center)),
    ("Bottom", Some(VAlign::Bottom)),
    ("Justify", None),
    ("Distributed", None),
];
const UNDERLINES: [(&str, Option<Underline>); 5] = [
    ("None", Some(Underline::None)),
    ("Single", Some(Underline::Single)),
    ("Double", Some(Underline::Double)),
    ("Single Accounting", Some(Underline::SingleAccounting)),
    ("Double Accounting", Some(Underline::DoubleAccounting)),
];
/// The Alignment page's text directions, as Excel names them.
const DIRECTIONS: [(&str, ReadingOrder); 3] = [
    ("Context", ReadingOrder::Context),
    ("Left-to-Right", ReadingOrder::LeftToRight),
    ("Right-to-Left", ReadingOrder::RightToLeft),
];
const FONT_STYLES: [&str; 4] = ["Regular", "Italic", "Bold", "Bold Italic"];

/// The Border page's lines, as Excel lays them out: down its first
/// column, then down its second.
const LINES: [(&str, Option<BorderStyle>); 14] = [
    ("None", None),
    ("Hair", Some(BorderStyle::Hair)),
    ("Dotted", Some(BorderStyle::Dotted)),
    ("Dash Dot Dot", Some(BorderStyle::DashDotDot)),
    ("Dash Dot", Some(BorderStyle::DashDot)),
    ("Dashed", Some(BorderStyle::Dashed)),
    ("Thin", Some(BorderStyle::Thin)),
    ("Medium Dash Dot Dot", Some(BorderStyle::MediumDashDotDot)),
    ("Slanted Dash Dot", Some(BorderStyle::SlantDashDot)),
    ("Medium Dash Dot", Some(BorderStyle::MediumDashDot)),
    ("Medium Dashed", Some(BorderStyle::MediumDashed)),
    ("Medium", Some(BorderStyle::Medium)),
    ("Thick", Some(BorderStyle::Thick)),
    ("Double", Some(BorderStyle::Double)),
];

/// The Fill page's patterns, by Excel's names and in its order.
const PATTERNS: [(FillPattern, &str); 18] = [
    (FillPattern::Solid, "Solid"),
    (FillPattern::DarkGray, "75% Gray"),
    (FillPattern::MediumGray, "50% Gray"),
    (FillPattern::LightGray, "25% Gray"),
    (FillPattern::Gray125, "12.5% Gray"),
    (FillPattern::Gray0625, "6.25% Gray"),
    (FillPattern::DarkHorizontal, "Horizontal Stripe"),
    (FillPattern::DarkVertical, "Vertical Stripe"),
    (FillPattern::DarkDown, "Reverse Diagonal Stripe"),
    (FillPattern::DarkUp, "Diagonal Stripe"),
    (FillPattern::DarkGrid, "Diagonal Crosshatch"),
    (FillPattern::DarkTrellis, "Thick Diagonal Crosshatch"),
    (FillPattern::LightHorizontal, "Thin Horizontal Stripe"),
    (FillPattern::LightVertical, "Thin Vertical Stripe"),
    (FillPattern::LightDown, "Thin Reverse Diagonal Stripe"),
    (FillPattern::LightUp, "Thin Diagonal Stripe"),
    (FillPattern::LightGrid, "Thin Horizontal Crosshatch"),
    (FillPattern::LightTrellis, "Thin Diagonal Crosshatch"),
];

const BASE_NAMES: [&str; 10] = [
    "White, Background 1",
    "Black, Text 1",
    "Light Gray, Background 2",
    "Blue-Gray, Text 2",
    "Blue, Accent 1",
    "Orange, Accent 2",
    "Gray, Accent 3",
    "Gold, Accent 4",
    "Light Blue, Accent 5",
    "Green, Accent 6",
];
const STANDARD_NAMES: [&str; 10] = [
    "Dark Red",
    "Red",
    "Orange",
    "Yellow",
    "Light Green",
    "Green",
    "Light Blue",
    "Blue",
    "Dark Blue",
    "Purple",
];

/// The palette by rows of ten, each colour with its name: the base
/// colours, five rows of their shades, then the standard colours.
fn palette() -> Vec<(SharedString, u32)> {
    let mut all = Vec::with_capacity(70);
    for (name, base) in BASE_NAMES.iter().zip(BASES) {
        all.push((SharedString::from(*name), base));
    }
    for step in 1..=5 {
        for (name, base) in BASE_NAMES.iter().zip(BASES) {
            all.push((
                SharedString::from(format!("{name}, Shade {step}")),
                shade(base, step),
            ));
        }
    }
    for (name, rgb) in STANDARD_NAMES.iter().zip(STANDARD) {
        all.push((SharedString::from(*name), rgb));
    }
    all
}

/// Things one under another, a label over its control.
fn stack() -> Div {
    div().flex().flex_col().gap_0p5()
}

/// A label beside its control.
fn row() -> Div {
    div().flex().items_center().gap_2()
}

/// A group of a page: its caption over a frame round `content`.
fn framed(caption: &'static str, content: impl IntoElement) -> Div {
    stack().child(caption).child(
        div()
            .p_1p5()
            .border_1()
            .border_color(colors::stroke1())
            .radius_medium()
            .child(content),
    )
}

/// The heading of a part of a page, with a line to the page's edge.
fn heading(text: &'static str) -> Div {
    div().flex().items_center().gap_2().child(text).child(
        div()
            .flex_1()
            .h(px(tokens::STROKE_THIN))
            .bg(colors::stroke1()),
    )
}

/// A line of the Border page drawn as it is: its weight, and its dashes.
fn line_sample(style: Option<BorderStyle>) -> gpui::AnyElement {
    let Some(style) = style else {
        return "None".into_any_element();
    };
    let (thick, dashes): (f32, &'static [f32]) = match style {
        BorderStyle::Hair => (1., &[1., 1.]),
        BorderStyle::Dotted => (1., &[2., 2.]),
        BorderStyle::DashDotDot => (1., &[8., 2., 2., 2., 2., 2.]),
        BorderStyle::DashDot => (1., &[8., 2., 2., 2.]),
        BorderStyle::Dashed => (1., &[4., 2.]),
        BorderStyle::Thin | BorderStyle::Double => (1., &[]),
        BorderStyle::MediumDashDotDot => (2., &[8., 2., 2., 2., 2., 2.]),
        BorderStyle::SlantDashDot => (2., &[10., 2., 4., 2.]),
        BorderStyle::MediumDashDot => (2., &[8., 2., 2., 2.]),
        BorderStyle::MediumDashed => (2., &[6., 3.]),
        BorderStyle::Medium => (2., &[]),
        BorderStyle::Thick => (3., &[]),
    };
    let double = style == BorderStyle::Double;
    gpui::canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let color = window.text_style().color;
            let middle = (f32::from(bounds.origin.y) + f32::from(bounds.size.height) / 2.).floor();
            let (left, width) = (f32::from(bounds.origin.x), f32::from(bounds.size.width));
            let tops: &[f32] = if double { &[-2., 1.] } else { &[0.] };
            for top in tops {
                let y = middle + top - (thick / 2.).floor();
                let mut paint = |x: f32, w: f32| {
                    let at = gpui::point(px(left + x), px(y));
                    let size = gpui::size(px(w), px(thick));
                    window.paint_quad(gpui::fill(gpui::Bounds::new(at, size), color));
                };
                if dashes.is_empty() {
                    paint(0., width);
                    continue;
                }
                let (mut x, mut i) = (0., 0);
                while x < width {
                    let len = dashes[i % dashes.len()].min(width - x);
                    if i % 2 == 0 {
                        paint(x, len);
                    }
                    x += len;
                    i += 1;
                }
            }
        },
    )
    .w(px(LINE_W - 12.))
    .h(px(tokens::SPACE_10))
    .into_any_element()
}

/// The picture on a button of the Border page: a cell with the `side`
/// it draws heavy, or with no side for a line between cells, which zcel
/// has not.
fn side_picture(side: Option<Side>) -> Div {
    let bar = div().absolute().bg(colors::fg1());
    let bar = match side {
        Some(Side::Top) => bar.top_0().left_0().right_0().h(px(tokens::STROKE_THICK)),
        Some(Side::Bottom) => bar
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(tokens::STROKE_THICK)),
        Some(Side::Left) => bar.left_0().top_0().bottom_0().w(px(tokens::STROKE_THICK)),
        Some(Side::Right) => bar.right_0().top_0().bottom_0().w(px(tokens::STROKE_THICK)),
        None => bar.size_0(),
    };
    div()
        .relative()
        .size(px(tokens::SPACE_12))
        .border_1()
        .border_color(colors::stroke1())
        .child(bar)
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::{Role, Toggled};
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};
    use crate::workbook::key_bindings;

    /// A workbook in a headless window with Format Cells open on its
    /// Number page.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(FormatCells);
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn find(name: &str) -> Option<Access> {
        seen::last_frame().into_iter().find(|a| a.label == name)
    }

    fn of(role: Role, name: &str) -> Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    /// The name of the control the keyboard is on.
    fn current() -> String {
        seen::last_frame()
            .into_iter()
            .find(|a| a.current)
            .map(|a| a.label.to_string())
            .unwrap_or_default()
    }

    fn dialog<T>(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        f: impl FnOnce(&FormatDialog) -> T,
    ) -> T {
        vcx.update(|_, cx| f(wb.read(cx).format_cells.dialog.as_ref().unwrap()))
    }

    fn turn(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, tab: Tab) {
        wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, |d| d.show(tab)));
        vcx.run_until_parked();
    }

    #[test]
    fn the_number_pages_boxes_make_the_format_code_and_a_code_finds_its_boxes() {
        let choice = |category| NumberChoice {
            category,
            ..NumberChoice::default()
        };
        let code = |c: NumberChoice| c.code().unwrap();
        assert_eq!(code(choice(Category::General)), "");
        assert_eq!(code(choice(Category::Number)), "0.00");
        let number = NumberChoice {
            thousands: true,
            negative: 3,
            decimals: 1,
            ..choice(Category::Number)
        };
        assert_eq!(code(number), "#,##0.0_);[Red](#,##0.0)");
        assert_eq!(code(choice(Category::Currency)), "$#,##0.00");
        assert_eq!(
            code(choice(Category::Accounting)),
            r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#
        );
        assert_eq!(code(choice(Category::Percentage)), "0.00%");
        assert_eq!(code(choice(Category::Scientific)), "0.00E+00");
        assert_eq!(code(choice(Category::Text)), "@");
        assert_eq!(code(choice(Category::Date)), "m/d/yyyy");
        assert_eq!(choice(Category::Custom).code(), None);
        // Every code a category makes is found again as that category's.
        let mut all = vec![number, choice(Category::General)];
        for category in Category::ALL {
            for kind in 0..category.types().len().max(1) {
                all.push(NumberChoice {
                    kind,
                    ..choice(category)
                });
            }
        }
        // The two Time formats with a date in them are Date's too, and
        // Excel opens them as dates.
        let date = |c: &str| Category::Date.types().iter().any(|(_, d)| *d == c);
        for c in all.into_iter().filter(|c| c.category != Category::Custom) {
            let found = NumberChoice::of(&code(c));
            let category = match c.category {
                Category::Time if date(&code(c)) => Category::Date,
                category => category,
            };
            assert_eq!((found.category, code(found)), (category, code(c)));
        }
        // The codes of Excel's own formats are the categories' too, and
        // what no category makes is Custom.
        assert_eq!(NumberChoice::of(CUSTOM[34]).category, Category::Accounting);
        assert_eq!(NumberChoice::of("0.0").decimals, 1);
        assert_eq!(NumberChoice::of("0.0 \"kg\"").category, Category::Custom);
        // Each code formats a number without failing to parse.
        for code in CUSTOM {
            let shown = NumberFormat::new(code.to_owned())
                .format_in(1234.5, zcel_core::DateSystem::default());
            assert!(!shown.is_empty(), "{code}");
        }
    }

    /// The codes Excel 365's Format Cells writes for each symbol, read
    /// back from the cell over COM (the dialog names the languages,
    /// `[$€-de-DE]`; the cell and the file have their ids).
    #[test]
    fn the_number_pages_codes_are_the_ones_excel_writes() {
        let symbol = |name: &str| SYMBOLS.iter().position(|s| s.name == name).unwrap();
        let currency = |name: &str, negative| NumberChoice {
            category: Category::Currency,
            symbol: symbol(name),
            negative,
            ..NumberChoice::default()
        };
        let accounting = |name: &str, decimals| NumberChoice {
            category: Category::Accounting,
            symbol: symbol(name),
            decimals,
            ..NumberChoice::default()
        };
        let cases = [
            (currency("None", 2), "#,##0.00_);(#,##0.00)"),
            (currency("$", 3), "$#,##0.00_);[Red]($#,##0.00)"),
            (
                currency("$ English (United States)", 1),
                "[$$-409]#,##0.00;[Red][$$-409]#,##0.00",
            ),
            (
                currency("€ Euro (€ 123)", 2),
                "[$€-2] #,##0.00_);([$€-2] #,##0.00)",
            ),
            (currency("€ Euro (123 €)", 0), "#,##0.00 [$€-1]"),
            (
                currency("€ German (Germany)", 3),
                "#,##0.00 [$€-407];[Red]-#,##0.00 [$€-407]",
            ),
            (
                currency("€ French (France)", 2),
                "#,##0.00 [$€-40C];-#,##0.00 [$€-40C]",
            ),
            (
                currency("£ English (United Kingdom)", 2),
                "[$£-809]#,##0.00;-[$£-809]#,##0.00",
            ),
            (
                currency("¥ Japanese", 1),
                "[$¥-411]#,##0.00;[Red][$¥-411]#,##0.00",
            ),
            (
                currency("¥ Chinese (Simplified, Mainland China)", 3),
                "[$¥-804]#,##0.00;[Red][$¥-804]-#,##0.00",
            ),
            (
                accounting("None", 2),
                r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#,
            ),
            (
                accounting("$ English (United States)", 0),
                r#"_([$$-409]* #,##0_);_([$$-409]* (#,##0);_([$$-409]* "-"_);_(@_)"#,
            ),
            (
                accounting("€ Euro (€ 123)", 2),
                r#"_([$€-2] * #,##0.00_);_([$€-2] * (#,##0.00);_([$€-2] * "-"??_);_(@_)"#,
            ),
            (
                accounting("€ Euro (123 €)", 2),
                r#"_ * #,##0.00_) [$€-1]_ ;_ * (#,##0.00) [$€-1]_ ;_ * "-"??_) [$€-1]_ ;_ @_ "#,
            ),
            (
                accounting("€ German (Germany)", 0),
                r#"_-* #,##0 [$€-407]_-;-* #,##0 [$€-407]_-;_-* "-" [$€-407]_-;_-@_-"#,
            ),
            (
                accounting("£ English (United Kingdom)", 2),
                r#"_-[$£-809]* #,##0.00_-;-[$£-809]* #,##0.00_-;_-[$£-809]* "-"??_-;_-@_-"#,
            ),
            (
                accounting("¥ Chinese (Simplified, Mainland China)", 2),
                r#"_ [$¥-804]* #,##0.00_ ;_ [$¥-804]* -#,##0.00_ ;_ [$¥-804]* "-"??_ ;_ @_ "#,
            ),
        ];
        for (choice, code) in cases {
            assert_eq!(choice.code().as_deref(), Some(code));
            // The code finds its boxes again, also as a file writes it and
            // as Excel's dialog names its language.
            let file = match choice.category {
                Category::Currency => code.replace(" [$", "\\ [$").replace("] #", "]\\ #"),
                _ => code.to_owned(),
            };
            let named = code.replace("-407]", "-de-DE]").replace("-2]", "-x-euro2]");
            for spelt in [code, &file, &named] {
                let found = NumberChoice::of(spelt);
                assert_eq!(found.code().as_deref(), Some(code), "{spelt}");
            }
        }
        // The Date and Time lists are Excel's, with its system formats.
        let date = Category::Date.types();
        assert_eq!(date.len(), 18);
        assert_eq!(date[1].1, "[$-F800]dddd, mmmm dd, yyyy");
        assert_eq!(date[7].1, "[$-409]d-mmm-yy;@");
        let time = Category::Time.types();
        assert_eq!(time.len(), 9);
        assert_eq!(time[0].1, "[$-F400]h:mm:ss AM/PM");
        // A built-in code opens as the type that shows alike.
        assert_eq!(
            (
                NumberChoice::of("d-mmm-yy").category,
                NumberChoice::of("d-mmm-yy").kind
            ),
            (Category::Date, 7)
        );
        assert_eq!(NumberChoice::of("h:mm AM/PM").category, Category::Time);
        assert_eq!(
            NumberChoice::of("[$-en-US]d\\-mmm\\-yy;@"),
            NumberChoice {
                category: Category::Date,
                kind: 7,
                ..NumberChoice::default()
            }
        );
    }

    /// A workbook whose A1 holds `value` in the format `code`, with
    /// Format Cells open on it.
    fn open_on<'a>(
        cx: &'a mut TestAppContext,
        value: Option<&str>,
        code: &str,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let a1: zcel_core::CellRef = "A1".parse().unwrap();
        if let Some(value) = value {
            book.set_input(sheet, a1, value).unwrap();
        }
        book.set_format(
            sheet,
            CellRange::new(a1, a1),
            NumberFormat::new(code.to_owned()),
        );
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.dispatch_action(FormatCells);
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn ok_with_nothing_changed_changes_nothing_on_a_code_from_a_file(cx: &mut TestAppContext) {
        // Excel's euro accounting format ends in a space; a file escapes
        // the spaces of a currency code.
        for code in [
            r#"_ * #,##0.00_) [$€-1]_ ;_ * (#,##0.00) [$€-1]_ ;_ * "-"??_) [$€-1]_ ;_ @_ "#,
            "#,##0.00\\ [$€-407]",
        ] {
            let (wb, vcx) = open_on(cx, Some("1234.5"), code);
            let category = dialog(&wb, vcx, |d| d.number.category);
            assert_ne!(category, Category::Custom, "{code}");
            let undo = vcx.update(|_, cx| wb.read(cx).state.undo_len());
            vcx.simulate_keystrokes("enter");
            vcx.run_until_parked();
            vcx.update(|_, cx| {
                let wb = wb.read(cx);
                assert!(wb.format_cells.dialog.is_none());
                assert_eq!(wb.state.undo_len(), undo, "{code}");
                let a1 = "A1".parse().unwrap();
                assert_eq!(
                    wb.state
                        .format_at(a1)
                        .map(|f| f.code().to_owned())
                        .as_deref(),
                    Some(code)
                );
            });
        }
    }

    #[gpui::test]
    fn a_merge_from_the_dialog_says_what_it_discarded(cx: &mut TestAppContext) {
        let (wb, vcx) = open_on(cx, Some("1"), "General");
        vcx.simulate_keystrokes("escape");
        wb.update(vcx, |wb, cx| {
            let b1 = "B1".parse().unwrap();
            wb.update(cx, |s| {
                s.set_cell(b1, "2").unwrap();
                s.select(b1, true);
            });
        });
        vcx.dispatch_action(FormatCells);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, |d| d.merged = true));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let notice = wb.read_with(vcx, |wb, _| wb.notice.as_ref().map(|n| n.text.clone()));
        assert!(
            notice
                .as_deref()
                .is_some_and(|n| n.contains("1 other value was discarded")),
            "{notice:?}"
        );
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.display("B1".parse().unwrap())),
            None
        );
    }

    #[gpui::test]
    fn the_sample_of_an_empty_cell_is_empty_as_in_excel(cx: &mut TestAppContext) {
        let (wb, vcx) = open_on(cx, None, "0.00");
        vcx.update(|_, cx| assert_eq!(wb.read(cx).number_sample("0.00"), ""));
        let (wb, vcx) = open_on(cx, Some("2"), "0.00");
        vcx.update(|_, cx| assert_eq!(wb.read(cx).number_sample("0.00"), "2.00"));
    }

    #[gpui::test]
    fn the_dialog_opens_on_its_tab_strip_and_tab_goes_round_as_in_excel(cx: &mut TestAppContext) {
        let (_wb, vcx) = open(cx);
        // Real tabs in a tab list, the page shown selected and focused.
        of(Role::TabList, "Format Cells");
        let number = of(Role::Tab, "Number");
        assert!(number.selected == Some(true) && number.current);
        assert_eq!(of(Role::Tab, "Font").selected, Some(false));
        // The round on a General cell: the category list, OK, Cancel,
        // and the strip again.
        let mut round = Vec::new();
        for _ in 0..4 {
            vcx.simulate_keystrokes("tab");
            round.push(current());
        }
        assert_eq!(round, ["General", "OK", "Cancel", "Number"]);
        // What zcel has of Excel's page is there by Excel's names.
        of(Role::ListBox, "Category");
        // Alt+C, the list's label's key, goes to its selected row.
        vcx.simulate_keystrokes("alt-c");
        assert_eq!(current(), "General");
    }

    #[gpui::test]
    fn a_category_shows_its_boxes_and_they_make_the_code(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // Down in the category list: Number, with its boxes.
        vcx.simulate_keystrokes("tab down");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.00");
        of(Role::CheckBox, "Use 1000 Separator (,)");
        of(Role::ListBox, "Negative numbers");
        let places = of(Role::SpinButton, "Decimal places");
        assert_eq!(places.value.as_deref(), Some("2"));
        assert_eq!(places.shortcut.as_deref(), Some("Alt+D"));
        // Tab enters the spin box with its text selected: what is typed
        // is its value, and the arrows step it.
        vcx.simulate_keystrokes("tab");
        assert!(of(Role::SpinButton, "Decimal places").current);
        vcx.simulate_input("3");
        vcx.run_until_parked();
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.000");
        vcx.simulate_keystrokes("up");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0000");
        vcx.simulate_keystrokes("down down");
        assert_eq!(dialog(&wb, vcx, |d| d.number.decimals), 2);
        // Alt with a label's letter goes to its control and presses a box.
        vcx.simulate_keystrokes("alt-u");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "#,##0.00");
        vcx.simulate_keystrokes("alt-n down");
        assert_eq!(
            dialog(&wb, vcx, |d| d.code.text().to_owned()),
            "#,##0.00;[Red]#,##0.00"
        );
        // OK gives the cell the format.
        vcx.simulate_keystrokes("enter");
        vcx.update(|_, cx| {
            let wb = wb.read(cx);
            assert!(wb.format_cells.dialog.is_none());
            let format = wb
                .state
                .format_at(wb.state.active())
                .map(NumberFormat::code);
            assert_eq!(format, Some("#,##0.00;[Red]#,##0.00"));
        });
    }

    #[gpui::test]
    fn custom_takes_a_typed_code_and_lists_excels(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("tab");
        for _ in 1..Category::ALL.len() {
            vcx.simulate_keystrokes("down");
        }
        assert_eq!(dialog(&wb, vcx, |d| d.number.category), Category::Custom);
        assert!(of(Role::Button, "Delete").disabled);
        of(Role::ListBox, "Format codes");
        // Tab enters the code; what is typed is the format.
        vcx.simulate_keystrokes("tab");
        assert!(of(Role::TextInput, "Type").current);
        vcx.simulate_input("0.0 \"kg\"");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0 \"kg\"");
        // Nothing typed reaches a field of another page.
        turn(&wb, vcx, Tab::Protection);
        vcx.simulate_input("9");
        assert_eq!(dialog(&wb, vcx, |d| d.code.text().to_owned()), "0.0 \"kg\"");
    }

    #[gpui::test]
    fn the_alignment_page_has_excels_controls_in_excels_order(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        turn(&wb, vcx, Tab::Alignment);
        let horizontal = of(Role::ComboBox, "Horizontal");
        assert_eq!(horizontal.value.as_deref(), Some("General"));
        assert_eq!(horizontal.shortcut.as_deref(), Some("Alt+H"));
        assert_eq!(
            of(Role::ComboBox, "Vertical").value.as_deref(),
            Some("Bottom")
        );
        let direction = of(Role::ComboBox, "Text direction");
        assert_eq!(direction.value.as_deref(), Some("Context"));
        assert_eq!(direction.shortcut.as_deref(), Some("Alt+T"));
        assert!(of(Role::CheckBox, "Justify distributed").disabled);
        // Tab's order is Excel's.
        let mut round = Vec::new();
        for _ in 0..10 {
            vcx.simulate_keystrokes("tab");
            round.push(current());
        }
        assert_eq!(
            round,
            [
                "Horizontal",
                "Indent",
                "Vertical",
                "Wrap text",
                "Shrink to fit",
                "Merge cells",
                "Text direction",
                "Degrees",
                "Vertical Text",
                "OK"
            ]
        );
        // Alt+H goes to the box; Down steps through Excel's eight, Fill
        // and Center Across Selection among them.
        vcx.simulate_keystrokes("alt-h down");
        assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Left);
        vcx.simulate_keystrokes("down down down");
        assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Fill);
        vcx.simulate_keystrokes("down");
        assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Justify);
        let listed = || {
            seen::last_frame()
                .iter()
                .any(|a| a.role == Role::ListBoxOption && a.label == "Fill")
        };
        // Its list opens with Space, Alt+Down or F4; Alt+Down and F4 in
        // the open list choose the lit item.
        for key in ["space", "alt-down", "f4"] {
            vcx.simulate_keystrokes(key);
            assert!(!of(Role::ListBoxOption, "Fill").disabled, "{key}");
            vcx.simulate_keystrokes("escape");
            assert!(!listed(), "{key}");
            assert!(dialog(&wb, vcx, |_| true));
        }
        vcx.simulate_keystrokes("f4 up alt-down");
        assert!(!listed());
        assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::Fill);
        vcx.simulate_keystrokes("f4 down down f4");
        assert_eq!(dialog(&wb, vcx, |d| d.style.h_align), HAlign::CenterAcross);
        // The text direction is Excel's three.
        vcx.simulate_keystrokes("alt-t down down");
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.reading_order),
            ReadingOrder::RightToLeft
        );
        // Alt+W ticks Wrap text; the spin boxes step.
        vcx.simulate_keystrokes("alt-w");
        assert!(dialog(&wb, vcx, |d| d.style.wrap));
        vcx.simulate_keystrokes("alt-i up up");
        assert_eq!(dialog(&wb, vcx, |d| d.style.indent), 2);
        // The indent goes up to 250, as Excel's does in an xlsx book.
        wb.update(vcx, |wb, cx| {
            wb.edit_format_cells(cx, |d| {
                d.indent = TextBuffer::new("249");
                d.step(Field::Indent, true);
                d.step(Field::Indent, true);
            })
        });
        assert_eq!(dialog(&wb, vcx, |d| d.style.indent), 250);
        wb.update(vcx, |wb, cx| {
            wb.edit_format_cells(cx, |d| d.indent = TextBuffer::new("2"))
        });
        wb.update(vcx, |wb, cx| wb.edit_format_cells(cx, FormatDialog::sync));
        vcx.simulate_keystrokes("alt-d down");
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.rotation),
            Rotation::Degrees(-1)
        );
    }

    #[gpui::test]
    fn the_font_page_lists_fonts_styles_and_sizes(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        turn(&wb, vcx, Tab::Font);
        for list in ["Font", "Font style", "Size"] {
            of(Role::ListBox, list);
        }
        assert_eq!(
            of(Role::CheckBox, "Normal font").toggled,
            Some(Toggled::True)
        );
        // A whole cell is raised or lowered, one or the other.
        vcx.simulate_keystrokes("alt-e");
        assert_eq!(dialog(&wb, vcx, |d| d.style.script), Script::Superscript);
        vcx.simulate_keystrokes("alt-b");
        assert_eq!(dialog(&wb, vcx, |d| d.style.script), Script::Subscript);
        assert_eq!(
            of(Role::CheckBox, "Superscript").toggled,
            Some(Toggled::False)
        );
        // The accounting underlines are the last two of the box.
        vcx.simulate_keystrokes("alt-u down down down down");
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.underline),
            Underline::DoubleAccounting
        );
        // The style list: Down from Regular is Italic, then Bold.
        vcx.simulate_keystrokes("alt-o down down");
        assert_eq!(
            dialog(&wb, vcx, |d| (d.style.bold, d.style.italic)),
            (true, false)
        );
        assert_eq!(
            of(Role::CheckBox, "Normal font").toggled,
            Some(Toggled::False)
        );
        vcx.simulate_keystrokes("alt-s");
        for _ in 0..SIZES.len() {
            vcx.simulate_keystrokes("down");
        }
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.font_size.map(FontSize::points)),
            Some(72.)
        );
        vcx.simulate_keystrokes("alt-k");
        assert!(dialog(&wb, vcx, |d| d.style.strikethrough));
        // The colour box drops the palette: Down to its first row, Right
        // along it, Enter chooses.
        vcx.simulate_keystrokes("alt-c space down right enter");
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.font_color.map(|c| c.to_rgb())),
            Some(BASES[1])
        );
        // Normal font puts it all back.
        vcx.simulate_keystrokes("alt-n");
        assert!(dialog(&wb, vcx, |d| d.normal_font()));
    }

    #[gpui::test]
    fn the_border_page_draws_the_line_chosen_on_the_sides_pressed(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        turn(&wb, vcx, Tab::Border);
        assert_eq!(of(Role::RadioButton, "Thin").toggled, Some(Toggled::True));
        assert!(of(Role::Button, "Inside").disabled);
        assert!(of(Role::CheckBox, "Vertical").disabled);
        // Alt+S goes to the line chosen; the arrows choose another.
        vcx.simulate_keystrokes("alt-s");
        assert!(of(Role::RadioButton, "Thin").current);
        vcx.simulate_keystrokes("down down down down down");
        assert_eq!(
            dialog(&wb, vcx, |d| d.border_style),
            Some(BorderStyle::Medium)
        );
        vcx.simulate_keystrokes("alt-t alt-o");
        let sides = dialog(&wb, vcx, |d| {
            Side::ALL.map(|s| d.style.borders.get(s).map(|b| b.style))
        });
        assert_eq!(sides, [Some(BorderStyle::Medium); 4]);
        assert_eq!(of(Role::CheckBox, "Top").toggled, Some(Toggled::True));
        // As in Excel, a line style chosen afterwards is for the lines
        // drawn from then on: those drawn keep theirs.
        vcx.simulate_keystrokes("alt-s up");
        let top = |vcx: &mut VisualTestContext| {
            dialog(&wb, vcx, |d| {
                d.style.borders.get(Side::Top).map(|b| b.style)
            })
        };
        assert_ne!(
            dialog(&wb, vcx, |d| d.border_style),
            Some(BorderStyle::Medium)
        );
        assert_eq!(top(vcx), Some(BorderStyle::Medium));
        vcx.simulate_keystrokes("down");
        vcx.simulate_keystrokes("alt-l alt-u");
        dialog(&wb, vcx, |d| {
            assert_eq!(d.style.borders.get(Side::Left), None);
            assert!(d.style.borders.diagonal.is_some_and(|d| d.up && !d.down));
        });
        vcx.simulate_keystrokes("alt-n");
        dialog(&wb, vcx, |d| {
            assert_eq!(d.style.borders, zcel_core::Borders::default())
        });
    }

    #[gpui::test]
    fn the_fill_page_has_a_palette_the_arrows_cross_and_a_hex(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        turn(&wb, vcx, Tab::Fill);
        assert_eq!(of(Role::CheckBox, "No Color").toggled, Some(Toggled::True));
        assert!(of(Role::Button, "Fill Effects\u{2026}").disabled);
        // No field is current, so keys typed reach no hex.
        vcx.simulate_input("12");
        assert_eq!(dialog(&wb, vcx, |d| d.hex.text().to_owned()), "");
        // Alt+C goes to the palette; the arrows cross it and Space
        // chooses the swatch they are on.
        vcx.simulate_keystrokes("alt-c");
        assert!(of(Role::ListBoxOption, BASE_NAMES[0]).current);
        vcx.simulate_keystrokes("right down space");
        assert_eq!(
            dialog(&wb, vcx, |d| d.style.fill.map(|c| c.to_rgb())),
            Some(shade(BASES[1], 1))
        );
        // A pattern is drawn in its colour over the background.
        vcx.simulate_keystrokes("alt-p down");
        dialog(&wb, vcx, |d| {
            assert_eq!(d.style.fill_pattern, FillPattern::DarkGray);
            assert_eq!(d.style.fill, Some(Color::BLACK));
            assert_eq!(
                d.style.fill_background.map(|c| c.to_rgb()),
                Some(shade(BASES[1], 1))
            );
        });
        // Alt+X enters the hex; six digits typed are the colour, and
        // Enter there is OK's, as everywhere in the dialog.
        vcx.simulate_keystrokes("alt-x");
        assert!(find("Hex").unwrap().current);
        vcx.simulate_input("FF0000");
        assert_eq!(
            dialog(&wb, vcx, |d| d.background.map(|c| c.to_rgb())),
            Some(0xFF0000)
        );
        vcx.simulate_keystrokes("enter");
        vcx.update(|_, cx| {
            let wb = wb.read(cx);
            assert!(wb.format_cells.dialog.is_none());
            let style = wb.state.style_at(wb.state.active());
            assert_eq!(style.fill_background.map(|c| c.to_rgb()), Some(0xFF0000));
        });
    }

    #[gpui::test]
    fn ok_writes_the_formats_the_model_holds_and_keeps_the_style_and_checkbox(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        let a1: zcel_core::CellRef = "A1".parse().unwrap();
        let good = zcel_core::StyleName::named("Good");
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.set_style(StylePatch {
                    named_style: Some(Some(good)),
                    checkbox: Some(true),
                    ..StylePatch::default()
                });
            });
        });
        vcx.dispatch_action(FormatCells);
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.edit_format_cells(cx, |d| {
                d.style.h_align = HAlign::CenterAcross;
                d.style.underline = Underline::SingleAccounting;
                d.style.script = Script::Subscript;
                d.style.reading_order = ReadingOrder::RightToLeft;
            });
        });
        dialog(&wb, vcx, |d| {
            let p = d.patch();
            assert_eq!((p.named_style, p.checkbox), (None, None));
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let style = wb.read_with(vcx, |wb, _| wb.state.style_at(a1));
        assert_eq!(
            (
                style.h_align,
                style.underline,
                style.script,
                style.reading_order
            ),
            (
                HAlign::CenterAcross,
                Underline::SingleAccounting,
                Script::Subscript,
                ReadingOrder::RightToLeft
            )
        );
        assert_eq!((style.named_style, style.checkbox), (Some(good), true));
        // One step undoes it all.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        let style = wb.read_with(vcx, |wb, _| wb.state.style_at(a1));
        assert_eq!(style.h_align, HAlign::General);
        assert_eq!(style.named_style, Some(good));
    }

    #[gpui::test]
    fn the_dialog_opens_on_the_page_asked_for(cx: &mut TestAppContext) {
        // `open` leaves it on Number; close that one first.
        let (wb, vcx) = open(cx);
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Number);
        for page in Tab::ALL {
            vcx.simulate_keystrokes("escape");
            assert!(vcx.update(|_, cx| wb.read(cx).format_cells.dialog.is_none()));
            vcx.dispatch_action(FormatCellsOn { page });
            vcx.run_until_parked();
            assert_eq!(dialog(&wb, vcx, |d| d.tab), page);
            assert_eq!(of(Role::Tab, page.label()).selected, Some(true));
            // The page asked for is the one drawn: only a page with a
            // colour has the hex field, only Number the categories.
            assert_eq!(
                find("Hex").is_some(),
                matches!(page, Tab::Font | Tab::Border | Tab::Fill),
                "{page:?}"
            );
            assert_eq!(find("Category").is_some(), page == Tab::Number);
        }
    }

    #[gpui::test]
    fn while_text_is_edited_the_dialog_stays_on_its_font_page(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        vcx.simulate_input("abc");
        vcx.dispatch_action(FormatCellsOn {
            page: Tab::Alignment,
        });
        vcx.run_until_parked();
        assert_eq!(
            dialog(&wb, vcx, |d| (d.tab, d.purpose)),
            (Tab::Font, Purpose::Characters)
        );
        // Characters can be raised and lowered.
        assert!(!of(Role::CheckBox, "Superscript").disabled);
    }

    #[gpui::test]
    fn the_arrows_turn_the_pages_from_the_tab_strip(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("right");
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Alignment);
        assert!(of(Role::Tab, "Alignment").current);
        vcx.simulate_keystrokes("left left");
        assert_eq!(dialog(&wb, vcx, |d| d.tab), Tab::Protection);
        // Tab from the strip goes into the page: its first box.
        vcx.simulate_keystrokes("tab");
        assert!(of(Role::CheckBox, "Locked").current);
        assert_eq!(
            of(Role::CheckBox, "Hidden").shortcut.as_deref(),
            Some("Alt+I")
        );
        vcx.simulate_keystrokes("space");
        assert!(dialog(&wb, vcx, |d| d.style.unlocked));
    }
}
