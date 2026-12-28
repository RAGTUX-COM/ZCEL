//! The Number page of Format Cells.

use super::*;

/// A category of the Number page, in the order of its list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Category {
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
    pub const ALL: [Self; 12] = [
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

    pub fn has_decimals(self) -> bool {
        matches!(
            self,
            Self::Number | Self::Currency | Self::Accounting | Self::Percentage | Self::Scientific
        )
    }

    /// The formats of the category's Type list: the name shown, or none
    /// where the list shows a date in the format, and the code, as Excel
    /// writes it to the cell and the file (its dialog shows the language
    /// by name, `[$-en-US]` for `[$-409]`).
    pub fn types(self) -> &'static [(&'static str, &'static str)] {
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
pub(super) struct Symbol {
    pub name: &'static str,
    code: &'static str,
    layout: Layout,
}

pub(super) const SYMBOLS: [Symbol; 10] = [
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
pub(super) const MAX_DECIMALS: u8 = 30;
/// The deepest indent the dialog sets, as Excel's sets for an xlsx book
/// (15 was the limit of the old file format).
pub(super) const MAX_INDENT: u8 = 250;

/// The codes the Custom category lists, as Excel's does in a new book.
pub(super) const CUSTOM: [&str; 36] = [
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
pub(super) struct NumberChoice {
    pub category: Category,
    pub decimals: u8,
    /// Use 1000 Separator, of Number.
    pub thousands: bool,
    /// The place in [`SYMBOLS`], of Currency and Accounting.
    pub symbol: usize,
    /// The place in the Negative numbers list: with a minus sign, in red,
    /// in parentheses, in red parentheses.
    pub negative: usize,
    /// The place in the category's Type list.
    pub kind: usize,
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
    pub fn code(&self) -> Option<String> {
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
    pub fn of(code: &str) -> Self {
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

impl FormatDialog {
    /// Takes the code in the box out of the list; OK takes it out of the
    /// book, where the cells that have it are General then.
    fn delete_code(&mut self) {
        let code = self.code.text().to_owned();
        self.own_codes.retain(|c| *c != code);
        if self.original_code == code {
            self.original_code.clear();
        }
        self.deleted.push(code);
        self.code = TextBuffer::new("");
        self.field = None;
    }
}

/// The format a code of the Number page makes; none typed is General.
fn code_format(code: &str) -> NumberFormat {
    match code.trim() {
        "" => NumberFormat::general(),
        _ => NumberFormat::new(code.to_owned()),
    }
}

const CATEGORY_W: f32 = 127.;
const CATEGORY_H: f32 = 288.;
const SYMBOL_W: f32 = 200.;
const NEGATIVE_H: f32 = 4. * controls::LIST_ROW_H + 2.;
const TYPE_H: f32 = 7. * controls::LIST_ROW_H + 2.;
pub(super) const CUSTOM_H: f32 = 10. * controls::LIST_ROW_H + 2.;
const LOCALE_W: f32 = 240.;
/// The moment the Type lists show dates and times of: 14 March 2012,
/// 1:30:55 in the afternoon, as Excel's do.
const SAMPLE_DATE: f64 = 40_982.563_252_314_8;

impl Workbook {
    /// The Number page's Sample: the active cell's value as `code` shows
    /// it; an empty cell shows nothing, as in Excel.
    pub(super) fn number_sample(&self, code: &str) -> String {
        match self.state.value(self.state.active()) {
            Some(CellValue::Number(n)) => {
                code_format(code).format_in(*n, self.state.book.date_system())
            }
            Some(CellValue::Text(t)) => t.clone(),
            _ => String::new(),
        }
    }

    pub(super) fn fc_number_page(
        &self,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let category = d.number.category;
        let categories = Self::fc_categories(d, cx);
        let mut page = stack()
            .flex_1()
            .min_w_0()
            .gap_1p5()
            .mt(px(tokens::TYPE_BODY.line))
            .child(self.fc_number_sample(d))
            .children(self.fc_number_boxes(d, window, cx))
            .children(self.fc_negatives(d, cx))
            .children(self.fc_types(d, cx));
        if category == Category::Custom {
            page = page.child(self.fc_custom(d, window, cx));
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

    fn fc_categories(d: &FormatDialog, cx: &mut Context<Self>) -> Div {
        let names: Vec<SharedString> = Category::ALL.iter().map(|c| c.label().into()).collect();
        let at = Category::ALL.iter().position(|c| *c == d.number.category);
        let label = dialog::label("&Category:");
        let list = Self::fc_list("Category", CATEGORY_H, &names, at, &[], cx, |d, i| {
            d.number.category = Category::ALL[i];
            d.number.kind = 0;
            d.recode();
        });
        stack()
            .w(px(CATEGORY_W))
            .flex_none()
            .child(label)
            .child(list)
    }

    fn fc_number_sample(&self, d: &FormatDialog) -> Div {
        let sample = self.number_sample(d.code.text());
        framed(
            "Sample",
            div()
                .min_h(px(tokens::TYPE_BODY.line))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(SharedString::from(sample)),
        )
    }

    /// The category's decimal places, separator and symbol.
    fn fc_number_boxes(
        &self,
        d: &FormatDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        let category = d.number.category;
        let mut boxes = Vec::new();
        if category.has_decimals() {
            let label = dialog::label("&Decimal places:");
            let places = self.fc_spin(Field::Decimals, "Decimal places", d, window, cx);
            boxes.push(row().child(label).child(places));
        }
        if category == Category::Number {
            let label = "&Use 1000 Separator (,)";
            let thousands = Self::fc_check(label, d.number.thousands, cx, |d| {
                d.number.thousands ^= true;
                d.recode();
            });
            boxes.push(div().child(thousands));
        }
        if matches!(category, Category::Currency | Category::Accounting) {
            let names = SYMBOLS.map(|s| s.name);
            let at = Some(d.number.symbol);
            let label = dialog::label("&Symbol:");
            let symbol = Self::fc_combo("Symbol", &names, at, &[], SYMBOL_W, cx, |d, i| {
                d.number.symbol = i;
                d.recode();
            });
            boxes.push(row().child(label).child(symbol));
        }
        boxes
    }

    /// How negative numbers look, of Number and Currency.
    fn fc_negatives(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Option<Div> {
        let n = d.number;
        if !matches!(n.category, Category::Number | Category::Currency) {
            return None;
        }
        let system = self.state.book.date_system();
        let rows: Vec<SharedString> = (0..4)
            .map(|negative| {
                let code = NumberChoice { negative, ..n }.code().unwrap_or_default();
                code_format(&code).format_in(-1234.1, system).into()
            })
            .collect();
        let (name, at) = ("Negative numbers", Some(n.negative));
        let label = dialog::label("&Negative numbers:");
        let list = Self::fc_list(name, NEGATIVE_H, &rows, at, &[1, 3], cx, |d, i| {
            d.number.negative = i;
            d.recode();
        });
        Some(stack().child(label).child(list))
    }

    /// The Type list of a category that has one, and the language of its
    /// formats, which zcel does not choose.
    fn fc_types(&self, d: &FormatDialog, cx: &mut Context<Self>) -> Vec<Div> {
        let category = d.number.category;
        let types = category.types();
        if types.is_empty() {
            return Vec::new();
        }
        let system = self.state.book.date_system();
        let rows: Vec<SharedString> = types
            .iter()
            .map(|(name, code)| match *name {
                "" => code_format(code).format_in(SAMPLE_DATE, system).into(),
                name => name.into(),
            })
            .collect();
        let label = dialog::label("&Type:");
        let at = Some(d.number.kind);
        let list = Self::fc_list("Type", TYPE_H, &rows, at, &[], cx, |d, i| {
            d.number.kind = i;
            d.recode();
        });
        let mut parts = vec![stack().child(label).child(list)];
        if category != Category::Fraction {
            let label = widgets::disabled_label("&Locale (location):");
            let locale = "English (United States)";
            let locale = widgets::disabled_combo("Locale (location)", locale, LOCALE_W);
            parts.push(stack().child(label).child(locale));
        }
        parts
    }

    /// The code of Custom over the codes there are: Excel's, then the
    /// book's own, which alone can be deleted.
    fn fc_custom(&self, d: &FormatDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let code = d.code.text();
        let codes: Vec<SharedString> = CUSTOM
            .iter()
            .map(|c| SharedString::from(*c))
            .chain(d.own_codes.iter().cloned().map(SharedString::from))
            .collect();
        let at = codes.iter().position(|c| {
            c.as_ref() == code || (code.is_empty() && c.eq_ignore_ascii_case("general"))
        });
        let label = dialog::label("&Type:");
        let typed = self.fc_field(Field::Code, "Type", d, window, cx);
        // The code comes into sight when it is another: the book's own are
        // at the end of the list.
        if let Some(row) = at
            && self.format_cells.code_row.replace(at) != at
        {
            // The handle's own way to a row needs a frame drawn before.
            let shown = CUSTOM_H - 4.;
            let row = row as f32 * controls::LIST_ROW_H;
            let from = -f32::from(self.format_cells.codes.offset().y);
            let from = from.clamp((row + controls::LIST_ROW_H - shown).max(0.), row);
            let to = gpui::point(px(0.), px(-from));
            self.format_cells.codes.set_offset(to);
        }
        let picked = codes.clone();
        let list = Self::fc_list(
            "Format codes",
            CUSTOM_H,
            &codes,
            at,
            &[],
            cx,
            move |d, i| {
                d.code = TextBuffer::new(picked[i].to_string());
            },
        )
        .track_scroll(&self.format_cells.codes);
        let delete = if at.is_some_and(|i| i >= CUSTOM.len()) {
            dialog::button("&Delete", cx, |this, _, cx| {
                this.edit_format_cells(cx, FormatDialog::delete_code);
            })
        } else {
            dialog::disabled_button("&Delete")
        };
        let delete = div()
            .flex()
            .justify_end()
            .child(delete.min_w(px(controls::BUTTON_W)));
        stack()
            .gap_1p5()
            .child(stack().child(label).child(typed).child(list))
            .child(delete)
    }
}
