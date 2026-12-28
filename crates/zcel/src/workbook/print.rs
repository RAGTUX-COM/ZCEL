//! Printing: the Page Setup dialog (paper, orientation, scaling, margins,
//! centring, headers and footers, print area, titles, gridlines and
//! headings, page order), the print area and page break commands, PDF
//! export, and handing pages to the system to print. The preview the
//! pages are looked at in is `preview.rs`.
//!
//! Printing writes the pages as a PDF and gives it to the system: on
//! macOS Preview opens it with its print dialog up; on Linux `lp` sends
//! it to the default printer (CUPS), or the desktop's viewer opens it
//! when there is no `lp`. On Windows zcel prints by itself (`printing.rs`),
//! and only where there is no printer the PDF is opened.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use gpui::accesskit::Role;
use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, MenuItem, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::formula::FormulaLocale;
use zcel_core::print::{
    HeaderContext, HeaderPages, HeaderPicture, HeaderSlot, Orientation, PageOrder, PageSetup,
    PrintErrors, absolute_range, cols_of, cols_range, join_sections, paper_size, parse_range,
    parse_ranges, render_section, rows_of, rows_range, split_sections,
};
use zcel_core::{Axis, SheetId, TextBuffer};
use zcel_io::Exported;

use super::a11y_shell::Access;
use super::dialog_field::{column, error_line, heading, row};
use super::document::Notice;
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, controls, dialog, primary, widgets};
use crate::state::{BoxStyle, Writing};

actions!(
    zcel,
    [
        OpenPageSetup,
        PrintPreview,
        ExportPdf,
        SetPrintArea,
        AddToPrintArea,
        ClearPrintArea,
        InsertPageBreak,
        RemovePageBreak,
        ResetPageBreaks,
    ]
);

/// Opens Page Setup on `page`, as the ribbon's Margins, Size, Print
/// Titles and Header & Footer commands and the launchers of its Page
/// Layout groups do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PageSetupOn {
    pub page: Tab,
}

/// Excel's dialog is 521 wide with its frame, and its page 389 high.
const DIALOG_W: f32 = 521.;
const PAGE_H: f32 = 389.;
/// The Header and Footer dialogs: 702 wide, their three boxes 95 high.
const CUSTOM_W: f32 = 702.;
const SECTION_H: f32 = 95.;
/// Excel's two widths of spin box.
const SPIN_W: f32 = 49.;
const SPIN_WIDE: f32 = 61.;
/// The combo boxes of the Page page reach its right edge from 86.
const PAPER_W: f32 = 405.;
const DIALOG_CONTEXT: &str = "PageSetup";
/// The papers offered first; the sheet's own joins them when it is
/// another.
pub(super) const OFFERED_PAPERS: [u32; 9] = [1, 5, 3, 7, 8, 9, 11, 12, 13];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Page,
    Margins,
    HeaderFooter,
    Sheet,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Page, Self::Margins, Self::HeaderFooter, Self::Sheet];

    fn label(self) -> &'static str {
        match self {
            Self::Page => "Page",
            Self::Margins => "Margins",
            Self::HeaderFooter => "Header/Footer",
            Self::Sheet => "Sheet",
        }
    }

    /// The text fields on the tab, in Tab order.
    fn fields(self) -> &'static [Field] {
        use Field::*;
        match self {
            Self::Page => &[Scale, FitWide, FitTall, FirstPage],
            Self::Margins => &[
                MarginTop,
                MarginBottom,
                MarginLeft,
                MarginRight,
                MarginHeader,
                MarginFooter,
            ],
            Self::HeaderFooter => &[
                HeaderLeft,
                HeaderCenter,
                HeaderRight,
                FooterLeft,
                FooterCenter,
                FooterRight,
            ],
            Self::Sheet => &[PrintArea, TitleRows, TitleCols],
        }
    }
}

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Scale,
    FitWide,
    FitTall,
    FirstPage,
    MarginTop,
    MarginBottom,
    MarginLeft,
    MarginRight,
    MarginHeader,
    MarginFooter,
    HeaderLeft,
    HeaderCenter,
    HeaderRight,
    FooterLeft,
    FooterCenter,
    FooterRight,
    PrintArea,
    TitleRows,
    TitleCols,
}

const FIELDS: usize = 19;

impl Field {
    fn index(self) -> usize {
        self as usize
    }

    /// How it takes cells picked on the sheet, if it does.
    fn takes_cells(self) -> Option<BoxStyle> {
        let lines = match self {
            Self::PrintArea => None,
            Self::TitleRows => Some(Axis::Rows),
            Self::TitleCols => Some(Axis::Cols),
            _ => return None,
        };
        Some(BoxStyle {
            lines,
            ..BoxStyle::CELLS
        })
    }

    /// The field's name, as Excel's dialog names it to a screen reader.
    fn label(self) -> &'static str {
        match self {
            Self::Scale => "Percent normal size",
            Self::FitWide => "page wide",
            Self::FitTall => "tall",
            Self::FirstPage => "First page number",
            Self::MarginTop => "Top",
            Self::MarginBottom => "Bottom",
            Self::MarginLeft => "Left",
            Self::MarginRight => "Right",
            Self::MarginHeader => "Header",
            Self::MarginFooter => "Footer",
            Self::HeaderLeft | Self::FooterLeft => "Left section",
            Self::HeaderCenter | Self::FooterCenter => "Center section",
            Self::HeaderRight | Self::FooterRight => "Right section",
            Self::PrintArea => "Print area",
            Self::TitleRows => "Rows to repeat at top",
            Self::TitleCols => "Columns to repeat at left",
        }
    }
}

/// The dialog, open on a sheet: the setup being built, and the text of
/// each field.
pub(super) struct PageSetupDialog {
    sheet: SheetId,
    sheet_name: String,
    setup: PageSetup,
    tab: Tab,
    texts: Vec<TextBuffer>,
    field: Field,
    error: Option<String>,
    /// Which pages' header and footer the fields edit.
    hf_pages: HfPages,
    /// The Header or Footer dialog over this one.
    custom: Option<Custom>,
    /// How the ranges are shown and typed.
    writing: Writing,
}

/// The Header or Footer dialog (Custom Header, Custom Footer), and what
/// Cancel puts back: the sections as they were and the pages they were
/// for.
struct Custom {
    footer: bool,
    before: (PageSetup, Vec<TextBuffer>, HfPages),
}

/// The pages a header and footer are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HfPages {
    /// Odd pages, or every page when the others share them.
    Odd,
    First,
    Even,
}

impl PageSetupDialog {
    /// The header and footer strings of `pages`, to edit.
    fn hf_strings(&self, pages: HfPages) -> (String, String) {
        let h = &self.setup.header_footer;
        match pages {
            HfPages::Odd => (h.odd_header.clone(), h.odd_footer.clone()),
            HfPages::First => (h.first_header.clone(), h.first_footer.clone()),
            HfPages::Even => (h.even_header.clone(), h.even_footer.clone()),
        }
    }

    /// The header and footer the fields hold now.
    fn hf_fields(&self) -> (String, String) {
        let sections = |a: Field, b: Field, c: Field| {
            join_sections(&[
                self.texts[a.index()].text().to_owned(),
                self.texts[b.index()].text().to_owned(),
                self.texts[c.index()].text().to_owned(),
            ])
        };
        (
            sections(Field::HeaderLeft, Field::HeaderCenter, Field::HeaderRight),
            sections(Field::FooterLeft, Field::FooterCenter, Field::FooterRight),
        )
    }

    fn set_hf(setup: &mut PageSetup, pages: HfPages, (header, footer): (String, String)) {
        let h = &mut setup.header_footer;
        let (into_header, into_footer) = match pages {
            HfPages::Odd => (&mut h.odd_header, &mut h.odd_footer),
            HfPages::First => (&mut h.first_header, &mut h.first_footer),
            HfPages::Even => (&mut h.even_header, &mut h.even_footer),
        };
        *into_header = header;
        *into_footer = footer;
    }

    /// Edits the header and footer of `pages`, keeping what the fields
    /// held for the pages edited until now.
    fn edit_hf(&mut self, pages: HfPages) {
        let now = self.hf_fields();
        Self::set_hf(&mut self.setup, self.hf_pages, now);
        self.hf_pages = pages;
        let (header, footer) = self.hf_strings(pages);
        let fields = [
            (
                Field::HeaderLeft,
                Field::HeaderCenter,
                Field::HeaderRight,
                header,
            ),
            (
                Field::FooterLeft,
                Field::FooterCenter,
                Field::FooterRight,
                footer,
            ),
        ];
        for (a, b, c, text) in fields {
            let [l, m, r] = split_sections(&text);
            self.texts[a.index()] = TextBuffer::new(&l);
            self.texts[b.index()] = TextBuffer::new(&m);
            self.texts[c.index()] = TextBuffer::new(&r);
        }
    }
}

/// A number as a field shows it.
fn shown(v: f64) -> String {
    zcel_core::format_general(v)
}

impl PageSetupDialog {
    fn new(sheet: SheetId, sheet_name: &str, setup: PageSetup) -> Self {
        let mut texts = vec![TextBuffer::default(); FIELDS];
        let mut set = |f: Field, text: String| texts[f.index()] = TextBuffer::new(&text);
        set(Field::Scale, setup.scale.to_string());
        set(Field::FitWide, setup.fit_width.to_string());
        set(Field::FitTall, setup.fit_height.to_string());
        set(
            Field::FirstPage,
            setup
                .first_page_number
                .map_or_else(|| "Auto".to_owned(), |n| n.to_string()),
        );
        let m = setup.margins;
        set(Field::MarginTop, shown(m.top));
        set(Field::MarginBottom, shown(m.bottom));
        set(Field::MarginLeft, shown(m.left));
        set(Field::MarginRight, shown(m.right));
        set(Field::MarginHeader, shown(m.header));
        set(Field::MarginFooter, shown(m.footer));
        let [hl, hc, hr] = split_sections(&setup.header_footer.odd_header);
        set(Field::HeaderLeft, hl);
        set(Field::HeaderCenter, hc);
        set(Field::HeaderRight, hr);
        let [fl, fc, fr] = split_sections(&setup.header_footer.odd_footer);
        set(Field::FooterLeft, fl);
        set(Field::FooterCenter, fc);
        set(Field::FooterRight, fr);
        set(
            Field::PrintArea,
            setup
                .print_area
                .iter()
                .map(|r| absolute_range(*r))
                .collect::<Vec<_>>()
                .join(","),
        );
        set(
            Field::TitleRows,
            setup
                .title_rows
                .map_or_else(String::new, |r| absolute_range(rows_range(r))),
        );
        set(
            Field::TitleCols,
            setup
                .title_cols
                .map_or_else(String::new, |c| absolute_range(cols_range(c))),
        );
        Self {
            sheet,
            sheet_name: sheet_name.to_owned(),
            setup,
            tab: Tab::Page,
            texts,
            field: Field::Scale,
            error: None,
            hf_pages: HfPages::Odd,
            custom: None,
            writing: Writing::a1(FormulaLocale::EnUs),
        }
    }

    /// Shows the ranges as the workbook writes references.
    fn write_as(&mut self, writing: Writing) {
        self.writing = writing;
        for field in [Field::PrintArea, Field::TitleRows, Field::TitleCols] {
            let shown = writing.shown(self.texts[field.index()].text());
            self.texts[field.index()] = TextBuffer::new(&shown);
        }
    }

    /// The fields that can be typed in now: those of the page shown, less
    /// the ones Excel greys (the scale or the pages to fit, whichever is
    /// not chosen), or those of the Header or Footer dialog over it.
    fn open_fields(&self) -> &'static [Field] {
        use Field::*;
        match (&self.custom, self.tab) {
            (Some(c), _) if c.footer => &[FooterLeft, FooterCenter, FooterRight],
            (Some(_), _) => &[HeaderLeft, HeaderCenter, HeaderRight],
            (None, Tab::Page) if self.setup.fit_to_page => &[FitWide, FitTall, FirstPage],
            (None, Tab::Page) => &[Scale, FirstPage],
            (None, Tab::HeaderFooter) => &[],
            (None, tab) => tab.fields(),
        }
    }

    /// The field typing goes to: the current one, while it is open.
    fn typing(&self) -> Option<Field> {
        self.open_fields()
            .contains(&self.field)
            .then_some(self.field)
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let field = self.typing()?;
        Some(&mut self.texts[field.index()])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let field = self.typing()?;
        Some(&self.texts[field.index()])
    }

    /// Turns to the page `tab`; its first field is the current one.
    fn show(&mut self, tab: Tab) {
        self.tab = tab;
        self.field = tab.fields()[0];
    }

    /// Steps the number in the spin box `field` up or down, as its
    /// arrows do: the scale by 5, pages by 1, a margin by a quarter inch.
    fn step(&mut self, field: Field, up: bool) {
        let text = self.texts[field.index()].text().trim().to_owned();
        let stepped = match field {
            Field::Scale | Field::FitWide | Field::FitTall => {
                let (by, lo, hi) = if field == Field::Scale {
                    (5, 10, 400)
                } else {
                    (1, 0, 9999)
                };
                let now: i64 = text.parse().unwrap_or(lo);
                let to = if up { now + by } else { now - by };
                to.clamp(lo, hi).to_string()
            }
            _ => {
                let now: f64 = text.parse().unwrap_or(0.);
                let to = if up { now + 0.25 } else { now - 0.25 };
                shown(to.clamp(0., 20.))
            }
        };
        self.texts[field.index()] = TextBuffer::new(&stepped);
        self.texts[field.index()].select_all();
    }

    /// Opens the Header or the Footer dialog on the pages being edited.
    fn open_custom(&mut self, footer: bool) {
        self.custom = Some(Custom {
            footer,
            before: (self.setup.clone(), self.texts.clone(), self.hf_pages),
        });
        self.field = self.open_fields()[0];
    }

    /// Closes the Header or Footer dialog; without `keep`, what it had
    /// when it opened is put back.
    fn close_custom(&mut self, keep: bool) {
        if let Some(custom) = self.custom.take()
            && !keep
        {
            (self.setup, self.texts, self.hf_pages) = custom.before;
        }
    }

    /// The header (or footer) of the pages edited, as the fields have it.
    fn hf_now(&self, footer: bool) -> String {
        let (header, footer_text) = self.hf_fields();
        if footer { footer_text } else { header }
    }

    /// Where the picture of the section typed in goes, in the Header or
    /// Footer dialog.
    pub(super) fn section_slot(&self) -> Option<HeaderSlot> {
        let footer = self.custom.as_ref()?.footer;
        let field = self.typing()?;
        let section = self.open_fields().iter().position(|f| *f == field)?;
        let pages = match self.hf_pages {
            HfPages::Odd => HeaderPages::Odd,
            HfPages::First => HeaderPages::First,
            HfPages::Even => HeaderPages::Even,
        };
        Some(HeaderSlot {
            pages,
            footer,
            section,
        })
    }

    /// Whether the text of the section typed in shows a picture.
    fn shows_picture(&self) -> bool {
        let text = self.buffer_ref().map(TextBuffer::text);
        text.is_some_and(|text| {
            let lines = render_section(text, &HeaderContext::default());
            lines.iter().flatten().any(|run| run.picture)
        })
    }

    /// The picture the section typed in shows, for Format Picture.
    pub(super) fn section_picture(&self) -> Option<(HeaderSlot, &HeaderPicture)> {
        let slot = self.section_slot().filter(|_| self.shows_picture())?;
        Some((slot, self.setup.header_footer.picture(slot)?))
    }

    pub(super) fn set_picture(&mut self, slot: HeaderSlot, picture: HeaderPicture) {
        self.setup.header_footer.pictures.insert(slot, picture);
    }

    /// Puts a picture chosen for the section at `slot` there, with its code
    /// at the caret when the text has none; not if another section is typed
    /// in by now.
    pub(super) fn put_picture(&mut self, slot: HeaderSlot, picture: HeaderPicture) {
        if self.section_slot() != Some(slot) {
            return;
        }
        self.set_picture(slot, picture);
        if !self.shows_picture()
            && let Some(buffer) = self.buffer()
        {
            buffer.insert("&G");
        }
    }

    /// Makes `text` the header (or footer) of the pages edited.
    fn set_hf_now(&mut self, footer: bool, text: &str) {
        use Field::*;
        let fields = if footer {
            [FooterLeft, FooterCenter, FooterRight]
        } else {
            [HeaderLeft, HeaderCenter, HeaderRight]
        };
        for (field, section) in fields.into_iter().zip(split_sections(text)) {
            self.texts[field.index()] = TextBuffer::new(&section);
        }
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field.index()].text().trim()
    }

    /// The setup with the fields read into it, or why one cannot be.
    fn result(&self) -> Result<PageSetup, String> {
        let mut s = self.setup.clone();
        let whole = |f: Field, what: &str, lo: u32, hi: u32| -> Result<u32, String> {
            let text = self.text(f);
            if text.is_empty() && lo == 0 {
                return Ok(0);
            }
            text.parse::<u32>()
                .ok()
                .filter(|n| (lo..=hi).contains(n))
                .ok_or_else(|| format!("{what} must be a whole number from {lo} to {hi}"))
        };
        s.scale = whole(Field::Scale, "The scale", 10, 400)? as u16;
        s.fit_width = whole(Field::FitWide, "Pages wide", 0, 9999)?;
        s.fit_height = whole(Field::FitTall, "Pages tall", 0, 9999)?;
        s.first_page_number = match self.text(Field::FirstPage) {
            "" => None,
            t if t.eq_ignore_ascii_case("auto") => None,
            t => Some(
                t.parse::<i32>()
                    .map_err(|_| "The first page number must be a whole number".to_owned())?,
            ),
        };
        let inches = |f: Field, what: &str| -> Result<f64, String> {
            self.text(f)
                .trim_end_matches('"')
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (0. ..=20.).contains(v))
                .ok_or_else(|| format!("The {what} margin must be a number of inches"))
        };
        s.margins.top = inches(Field::MarginTop, "top")?;
        s.margins.bottom = inches(Field::MarginBottom, "bottom")?;
        s.margins.left = inches(Field::MarginLeft, "left")?;
        s.margins.right = inches(Field::MarginRight, "right")?;
        s.margins.header = inches(Field::MarginHeader, "header")?;
        s.margins.footer = inches(Field::MarginFooter, "footer")?;
        let (w, h) = s.paper_points();
        let m = s.margins;
        if (m.left + m.right) * 72. >= f64::from(w) - 36.
            || (m.top + m.bottom) * 72. >= f64::from(h) - 36.
        {
            return Err("The margins leave no room on the page".to_owned());
        }
        Self::set_hf(&mut s, self.hf_pages, self.hf_fields());
        let name = self.sheet_name.clone();
        let own = |sheet: &str| sheet.eq_ignore_ascii_case(&name);
        let range = |f: Field| {
            let typed = self.text(f);
            self.writing.typed(typed.strip_prefix('=').unwrap_or(typed))
        };
        s.print_area = match range(Field::PrintArea).as_str() {
            "" => Vec::new(),
            t => parse_ranges(t, own)
                .ok_or_else(|| format!("\u{201c}{t}\u{201d} is not a range on this sheet"))?,
        };
        s.title_rows = match range(Field::TitleRows).as_str() {
            "" => None,
            t => Some(
                strip_sheet(t)
                    .and_then(parse_range)
                    .and_then(rows_of)
                    .ok_or_else(|| {
                        format!("Rows to repeat: type rows such as $1:$2, not \u{201c}{t}\u{201d}")
                    })?,
            ),
        };
        s.title_cols = match range(Field::TitleCols).as_str() {
            "" => None,
            t => Some(
                strip_sheet(t)
                    .and_then(parse_range)
                    .and_then(cols_of)
                    .ok_or_else(|| {
                        format!(
                            "Columns to repeat: type columns such as $A:$B, not \u{201c}{t}\u{201d}"
                        )
                    })?,
            ),
        };
        // What the sheet does not take (a header too long for Excel) is
        // said here, where it can be mended.
        match crate::state::too_much(&self.setup, &s) {
            Some(reason) => Err(reason.to_owned()),
            None => Ok(s),
        }
    }
}

/// A range typed with or without its sheet's name.
fn strip_sheet(text: &str) -> Option<&str> {
    Some(text.rsplit_once('!').map_or(text, |(_, r)| r))
}

pub(super) struct PrintUi {
    pub(super) dialog: Option<PageSetupDialog>,
    pub(super) focus: FocusHandle,
    /// The backstage's Print page, while it is shown (see `preview.rs`).
    pub(super) preview: Option<super::preview::Preview>,
    /// Whether the start-up checks (`ZCEL_PRINT_PREVIEW`,
    /// `ZCEL_EXPORT_PDF`) have run.
    pub(super) started: bool,
    /// The dialog was opened from the preview, which it returns to.
    from_preview: bool,
    /// The pages being laid out for a file or the printer.
    running: Option<Exporting>,
    /// The Print page's settings of the printer.
    pub(super) printing: super::printing::Settings,
}

/// An export or a printing under way on another thread.
struct Exporting {
    print: bool,
    progress: Arc<Progress>,
    /// It has gone on long enough to show how far it is.
    slow: bool,
}

/// What the thread that lays the pages out and the window tell each other.
#[derive(Default)]
pub(super) struct Progress {
    done: AtomicUsize,
    pages: AtomicUsize,
    stop: AtomicBool,
}

impl Progress {
    /// Says how many pages are done, and hears whether to go on.
    pub(super) fn go_on(&self, done: usize, of: usize) -> bool {
        self.pages.store(of, Ordering::Relaxed);
        self.done.store(done, Ordering::Relaxed);
        !self.stop.load(Ordering::Relaxed)
    }
}

impl Exporting {
    fn is_stopped(&self) -> bool {
        self.progress.stop.load(Ordering::Relaxed)
    }

    /// Whether its dialog is up. Not once a printing is cancelled: a
    /// printer's driver may take long to hear of it, or never come back,
    /// and the workbook is not to wait for that.
    fn is_shown(&self) -> bool {
        self.slow && !(self.print && self.is_stopped())
    }
}

impl Drop for Exporting {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

/// How often the dialog of an export under way shows how far it is, and
/// how long it waits to be seen at all.
const SHOWN_EVERY: std::time::Duration = std::time::Duration::from_millis(300);

impl PrintUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            preview: None,
            started: false,
            from_preview: false,
            running: None,
            printing: Default::default(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some() || self.preview.is_some() || self.is_exporting()
    }

    /// Whether the dialog that shows how far an export is is up.
    pub(super) fn is_exporting(&self) -> bool {
        self.running.as_ref().is_some_and(Exporting::is_shown)
    }

    /// Whether pages are on their way to a printer and nobody has said
    /// Cancel.
    pub(super) fn is_printing(&self) -> bool {
        let running = self.running.as_ref();
        running.is_some_and(|e| e.print && !e.is_stopped())
    }
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new(primary("p"), PrintPreview, Some(CONTEXT))]
}

/// The File menu's printing commands.
pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        MenuItem::action("Page Setup…", OpenPageSetup),
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: "Print Area".into(),
            items: vec![
                MenuItem::action("Set Print Area", SetPrintArea),
                MenuItem::action("Add to Print Area", AddToPrintArea),
                MenuItem::action("Clear Print Area", ClearPrintArea),
            ],
        }),
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: "Page Breaks".into(),
            items: vec![
                MenuItem::action("Insert Page Break", InsertPageBreak),
                MenuItem::action("Remove Page Break", RemovePageBreak),
                MenuItem::action("Reset All Page Breaks", ResetPageBreaks),
            ],
        }),
        MenuItem::action("Print…", PrintPreview),
        MenuItem::action("Export as PDF…", ExportPdf),
    ]
}

/// The header fields for printing `sheet` of the window's book now.
pub(super) fn header_context(wb: &Workbook, sheet: SheetId) -> HeaderContext {
    HeaderContext::now(wb.state.book.sheet_name(sheet), wb.path.as_deref())
}

impl Workbook {
    /// The printing commands' handlers.
    pub(super) fn print_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &OpenPageSetup, window, cx| {
            this.open_page_setup(window, cx);
        }))
        .on_action(cx.listener(|this, on: &PageSetupOn, window, cx| {
            this.open_page_setup(window, cx);
            let page = on.page;
            this.edit_page_setup(cx, |d| {
                d.show(page);
            });
        }))
        .on_action(cx.listener(|this, _: &PrintPreview, window, cx| {
            this.open_preview(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ExportPdf, window, cx| {
            this.export_pdf(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SetPrintArea, _, cx| {
            this.update(cx, |s| s.set_print_area());
        }))
        .on_action(cx.listener(|this, _: &AddToPrintArea, _, cx| {
            this.update(cx, |s| s.add_to_print_area());
        }))
        .on_action(cx.listener(|this, _: &ClearPrintArea, _, cx| {
            this.update(cx, |s| s.clear_print_area());
        }))
        .on_action(cx.listener(|this, _: &InsertPageBreak, _, cx| {
            this.update(cx, |s| s.insert_page_break());
        }))
        .on_action(cx.listener(|this, _: &RemovePageBreak, _, cx| {
            this.update(cx, |s| s.remove_page_break());
        }))
        .on_action(cx.listener(|this, _: &ResetPageBreaks, _, cx| {
            this.update(cx, |s| s.reset_page_breaks());
        }))
    }

    /// Debug start-up checks, once the book is in: `ZCEL_PRINT_PREVIEW=1`
    /// opens the preview and `ZCEL_EXPORT_PDF=file.pdf` writes the sheet's
    /// pages there, so both can be looked at without input.
    pub(super) fn print_start_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.print_ui.started || self.loading.is_some() {
            return;
        }
        self.print_ui.started = true;
        if !cfg!(debug_assertions) {
            return;
        }
        if let Some(path) = std::env::var_os("ZCEL_EXPORT_PDF") {
            self.export_to(PathBuf::from(path), None, window, cx);
        }
        if std::env::var_os("ZCEL_PRINT_PREVIEW").is_some_and(|v| v == "1") {
            self.open_preview(window, cx);
            // `ZCEL_PRINT_WHAT=workbook` (or `selection`) picks what prints.
            match std::env::var("ZCEL_PRINT_WHAT").as_deref() {
                Ok("workbook") => self.print_what(zcel_core::print::PrintWhat::Workbook, cx),
                Ok("selection") => {
                    let areas = self.state.areas();
                    self.print_what(zcel_core::print::PrintWhat::Selection(areas), cx);
                }
                _ => {}
            }
        }
        // `ZCEL_BACKSTAGE=open` (an item of File's navigation, in lower
        // case without spaces): the backstage view on that page.
        if let Ok(word) = std::env::var("ZCEL_BACKSTAGE")
            && let Some(item) = super::backstage::Item::from_word(&word)
        {
            self.backstage_press(item, window, cx);
        }
        // `ZCEL_OPTIONS=formulas`: the Options dialog on that category.
        if let Ok(word) = std::env::var("ZCEL_OPTIONS") {
            self.open_options_on(&word, window, cx);
        }
        // `ZCEL_TASK_PANE=comments` (or several, `comments,formatchartarea`):
        // those panes docked at the right.
        let panes = std::env::var("ZCEL_TASK_PANE").unwrap_or_default();
        for pane in panes
            .split(',')
            .filter_map(super::task_pane::PaneId::from_word)
        {
            if pane == super::task_pane::PaneId::PivotFields {
                // Its pane is the fields of the table the active cell is
                // in: the first table of the sheet shown.
                let sheet = self.state.sheet();
                let at = self
                    .state
                    .book
                    .pivot_tables()
                    .iter()
                    .find(|p| p.sheet == sheet)
                    .map(|p| p.range.start);
                if let Some(at) = at {
                    self.apply(cx, |s| s.select(at, false));
                    self.show_field_list(cx);
                }
            } else {
                if pane == super::task_pane::PaneId::FormatShape {
                    // Of the first drawing of the sheet shown.
                    let first = self.state.drawings().next().map(|d| d.id);
                    self.apply(cx, |s| s.select_drawing(first));
                    self.format_start_up();
                }
                self.open_task_pane(pane, window, cx);
            }
        }
        // `ZCEL_TEST_CRASH=20`: a panic in the window 20 seconds on, to
        // see a crash keep the unsaved changes (`recovery.rs`).
        if let Some(secs) = std::env::var("ZCEL_TEST_CRASH")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
        {
            let timer = cx.background_executor().clone();
            cx.spawn_in(window, async move |this, cx| {
                timer.timer(std::time::Duration::from_secs(secs)).await;
                let _ = this.update(cx, |_, _| panic!("ZCEL_TEST_CRASH"));
            })
            .detach();
        }
        // `ZCEL_PAGE_BREAKS=1`: View > Page Breaks on.
        if std::env::var_os("ZCEL_PAGE_BREAKS").is_some_and(|v| v == "1") {
            self.page_breaks.shown = true;
            // This frame's grid is already built: draw again after it.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        // `ZCEL_NEW_WINDOW=1`: a second window on the book.
        if std::env::var_os("ZCEL_NEW_WINDOW").is_some_and(|v| v == "1") {
            self.open_sibling(window, cx);
        }
        if let Some(tab) = std::env::var_os("ZCEL_PAGE_SETUP") {
            self.open_page_setup(window, cx);
            let tab = match tab.to_str() {
                Some("margins") => Tab::Margins,
                Some("header") => Tab::HeaderFooter,
                Some("sheet") => Tab::Sheet,
                _ => Tab::Page,
            };
            self.edit_page_setup(cx, |d| {
                d.tab = tab;
                d.field = tab.fields()[0];
            });
        }
    }

    pub(super) fn open_page_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let sheet = self.state.sheet();
        self.print_ui.from_preview = self.print_ui.preview.is_some();
        let mut dialog = PageSetupDialog::new(
            sheet,
            self.state.book.sheet_name(sheet),
            self.state.print_setup().into_owned(),
        );
        dialog.write_as(self.state.writing());
        self.print_ui.dialog = Some(dialog);
        window.focus(&self.print_ui.focus, cx);
        cx.notify();
    }

    fn close_page_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.print_ui.dialog = None;
        self.focus_under_print_dialog(window, cx);
        cx.notify();
    }

    /// Gives the keyboard back to what a dialog of this file was over.
    fn focus_under_print_dialog(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backstage_open() {
            window.focus(&self.backstage.focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
    }

    fn edit_page_setup(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut PageSetupDialog)) {
        if let Some(d) = &mut self.print_ui.dialog {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    fn apply_page_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.print_ui.dialog.as_ref() else {
            return;
        };
        match d.result() {
            Ok(setup) => {
                self.apply(cx, |s| s.set_print_setup(setup));
                self.close_page_setup(window, cx);
                self.refresh_preview(cx);
            }
            Err(e) => {
                if let Some(d) = &mut self.print_ui.dialog {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    /// File > Export as PDF: asks where, then writes the sheet's pages.
    pub(super) fn export_pdf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let directory = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        let stem = self.stem();
        let suggested = format!("{stem}.pdf");
        let chosen = cx.prompt_for_new_path(&directory, Some(&suggested));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let path = if path.extension().is_none() {
                path.with_extension("pdf")
            } else {
                path
            };
            let _ = this.update_in(cx, |wb, window, cx| wb.export_to(path, None, window, cx));
        })
        .detach();
    }

    /// Writes the pages to `path` off the UI thread, then with `print`
    /// hands them to the system, to print or to show: what the preview
    /// has chosen to print when it is open, else the active sheets.
    pub(super) fn export_to(
        &mut self,
        path: PathBuf,
        print: Option<Handed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_print = print.is_some();
        // One at a time.
        let Some(progress) = self.start_progress(is_print, window, cx) else {
            return;
        };
        self.state.redraw_all_linked_pictures();
        let book = self.state.book.clone();
        let sheet = self.state.sheet();
        let context = header_context(self, sheet);
        let what = self
            .print_ui
            .preview
            .as_ref()
            .map_or_else(|| self.active_sheets(), |p| p.what.clone());
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // Of a workbook under a password too: only its own file has one.
        let open = if self.is_encrypted() {
            " A PDF can't be encrypted: the file opens without the password."
        } else {
            ""
        };
        self.notice = Some(Notice::info(if is_print {
            "Preparing the pages to print\u{2026}".to_owned()
        } else {
            format!("Exporting {name}\u{2026}")
        }));
        cx.notify();
        let write = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                let mut going = |done: usize, of: usize| progress.go_on(done, of);
                let pages = zcel_io::export_job(&book, sheet, what, &context, &path, &mut going);
                let printed = match (&pages, print) {
                    (Ok(Exported::Pages(_)), Some(how)) => Some(hand_over(&path, &how)),
                    _ => None,
                };
                (pages, printed)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (pages, printed) = write.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.end_progress(window, cx);
                wb.notice = Some(match (pages, printed) {
                    (Ok(Exported::Nothing), _) => {
                        Notice::warning("There is nothing on this sheet to print")
                    }
                    (Ok(Exported::Stopped), _) if is_print => {
                        Notice::info("Printing was cancelled. Nothing was printed.")
                    }
                    (Ok(Exported::Stopped), _) => {
                        Notice::info(format!("Cancelled. {name} was not written."))
                    }
                    (Ok(Exported::TooMany(n)), _) => Notice::error(too_many_pages(n)),
                    (Ok(_), Some(Ok(how))) => Notice::info(how),
                    (Ok(_), Some(Err(e))) => Notice::error(format!("Couldn't print: {e}")),
                    (Ok(Exported::Pages(n)), None) => Notice::info(format!(
                        "Exported {n} page{} to {name}.{open}",
                        if n == 1 { "" } else { "s" }
                    )),
                    (Err(e), _) => Notice::error(format!("Couldn't export {name}: {e}")),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Begins what lays pages out on another thread and is cancelled there;
    /// `None` when something does already.
    pub(super) fn start_progress(
        &mut self,
        print: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Arc<Progress>> {
        if self.print_ui.running.is_some() {
            return None;
        }
        let progress = Arc::new(Progress::default());
        self.print_ui.running = Some(Exporting {
            print,
            progress: progress.clone(),
            slow: false,
        });
        self.show_export_progress(progress.clone(), window, cx);
        Some(progress)
    }

    pub(super) fn end_progress(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.print_ui.is_exporting() {
            self.focus_under_print_dialog(window, cx);
        }
        self.print_ui.running = None;
    }

    /// Whether zcel is printing by itself, which the window is kept open
    /// for: a job whose window closes is taken back. Shows how far it is
    /// at once, with its Cancel.
    pub(super) fn waits_for_printing(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.print_ui.is_printing() || super::printers::of(cx).is_none() {
            return false;
        }
        if let Some(running) = &mut self.print_ui.running {
            running.slow = true;
        }
        window.focus(&self.print_ui.focus, cx);
        self.notice = Some(Notice::warning(
            "The workbook can be closed when it is printed, or printing is cancelled",
        ));
        cx.notify();
        true
    }

    /// Shows how far the export that tells `progress` is, once it has taken
    /// a while, for as long as it goes on.
    fn show_export_progress(
        &mut self,
        progress: Arc<Progress>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let timer = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            loop {
                timer.timer(SHOWN_EVERY).await;
                let going = this.update_in(cx, |wb, window, cx| {
                    let Some(running) = wb
                        .print_ui
                        .running
                        .as_mut()
                        .filter(|e| Arc::ptr_eq(&e.progress, &progress))
                    else {
                        return false;
                    };
                    if !running.slow {
                        running.slow = true;
                        if running.is_shown() {
                            window.focus(&wb.print_ui.focus, cx);
                        }
                    }
                    cx.notify();
                    true
                });
                if !going.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Cancel of an export: it stops before its next page, and the file is
    /// not written.
    pub(super) fn stop_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was_shown = self.print_ui.is_exporting();
        if let Some(running) = &self.print_ui.running {
            running.progress.stop.store(true, Ordering::Relaxed);
        }
        if was_shown && !self.print_ui.is_exporting() {
            self.focus_under_print_dialog(window, cx);
            self.notice = Some(Notice::info("Cancelling the printing\u{2026}"));
        }
        cx.notify();
    }

    fn render_exporting(&self, e: &Exporting, window: &Window, cx: &mut Context<Self>) -> Div {
        let read = |n: &AtomicUsize| n.load(Ordering::Relaxed);
        let (done, pages) = (read(&e.progress.done), read(&e.progress.pages));
        let said: SharedString = if pages == 0 {
            "Counting the pages\u{2026}".into()
        } else {
            let page = grouped((done + 1).min(pages));
            format!("Page {page} of {}", grouped(pages)).into()
        };
        let cancel = if e.is_stopped() {
            dialog::disabled_button("Cancel")
        } else {
            dialog::default_button("Cancel", cx, Self::stop_export)
        };
        let title = if e.print { "Printing" } else { "Export as PDF" };
        let panel = dialog::panel(title, EXPORTING_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.print_ui.focus)
            .child(
                Access::new(Role::ProgressIndicator, said.clone())
                    .apply(div().id("export-progress"))
                    .child(said),
            )
            .child(dialog::buttons([cancel]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.stop_export(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.stop_export(window, cx);
            }));
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(panel)
    }

    /// Print where zcel does not print by itself: the pages go to a PDF in
    /// the temporary folder, which the system prints, or shows when there
    /// is no printer, for the reason `instead`.
    pub(super) fn print_pages(
        &mut self,
        instead: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        clear_printed();
        let stem = self.stem();
        let folder = printed_folder();
        let _ = std::fs::create_dir_all(&folder);
        let path = folder.join(printed_name(
            &stem,
            self.state.book.sheet_name(self.state.sheet()),
        ));
        let how = instead.map_or(Handed::ToPrint, Handed::ToSee);
        self.export_to(path, Some(how), window, cx);
    }

    #[track_caller]
    fn ps_choice<T: PartialEq + Copy + 'static>(
        label: impl Into<SharedString>,
        value: T,
        current: T,
        cx: &mut Context<Self>,
        set: impl Fn(&mut PageSetup, T) + 'static,
    ) -> Stateful<Div> {
        dialog::choice(label, value == current, cx, move |this, _, cx| {
            this.edit_page_setup(cx, |d| set(&mut d.setup, value));
        })
    }

    #[track_caller]
    fn ps_check(
        label: &'static str,
        checked: bool,
        cx: &mut Context<Self>,
        toggle: impl Fn(&mut PageSetup) + 'static,
    ) -> Stateful<Div> {
        dialog::checkbox(label, checked, cx, move |this, _, cx| {
            this.edit_page_setup(cx, |d| toggle(&mut d.setup));
        })
    }

    /// A text field of the dialog, named as Excel names it.
    #[track_caller]
    fn ps_field(
        &self,
        field: Field,
        d: &PageSetupDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_ref_field(
            TextTarget::PageSetup,
            field.label(),
            d.texts[field.index()].text(),
            d.typing() == Some(field),
            // Opened from the backstage, it has no sheet to pick on.
            field.takes_cells().filter(|_| !self.print_ui.from_preview),
            window,
            cx,
            move |this, _, cx| this.edit_page_setup(cx, |d| d.field = field),
        )
    }

    /// A spin box of the dialog, `width` wide; one Excel greys is shown
    /// disabled.
    #[track_caller]
    fn ps_spin(
        &self,
        field: Field,
        width: f32,
        d: &PageSetupDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let text = d.texts[field.index()].text();
        if !d.open_fields().contains(&field) {
            return widgets::disabled_spin(field.label(), text.to_owned(), width);
        }
        self.dialog_spin(
            TextTarget::PageSetup,
            field.label(),
            text,
            d.typing() == Some(field),
            width,
            window,
            cx,
            move |this, _, cx| this.edit_page_setup(cx, |d| d.field = field),
            move |this, up, _, cx| this.edit_page_setup(cx, |d| d.step(field, up)),
        )
    }

    fn page_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        // The controls are made in the order they are drawn, which is the
        // order Tab takes them in.
        let orientation = dialog::group(
            "Orientation",
            [
                Self::ps_choice(
                    "Por&trait",
                    Orientation::Portrait,
                    s.orientation,
                    cx,
                    |s, v| s.orientation = v,
                ),
                Self::ps_choice(
                    "&Landscape",
                    Orientation::Landscape,
                    s.orientation,
                    cx,
                    |s, v| s.orientation = v,
                ),
            ],
        )
        .gap_x_8();
        let mut adjust_to = Self::ps_choice("&Adjust to:", false, s.fit_to_page, cx, |s, v| {
            s.fit_to_page = v
        });
        let scale = self.ps_spin(Field::Scale, SPIN_W, d, window, cx);
        let mut fit_to = Self::ps_choice("&Fit to:", true, s.fit_to_page, cx, |s, v| {
            s.fit_to_page = v
        });
        dialog::join([&mut adjust_to, &mut fit_to]);
        let adjust = row()
            .child(adjust_to.w(px(RADIO_W)))
            .child(scale)
            .child("% normal size");
        let fit = row()
            .child(fit_to.w(px(RADIO_W)))
            .child(self.ps_spin(Field::FitWide, SPIN_WIDE, d, window, cx))
            .child("page(s) wide by")
            .child(self.ps_spin(Field::FitTall, SPIN_WIDE, d, window, cx))
            .child("tall");
        let mut papers: Vec<u32> = OFFERED_PAPERS.to_vec();
        if !papers.contains(&s.paper) {
            papers.push(s.paper);
        }
        let names: Vec<SharedString> = papers
            .iter()
            .map(|code| {
                paper_size(*code).map_or_else(
                    || SharedString::from(format!("Paper {code}")),
                    |p| SharedString::new_static(p.name),
                )
            })
            .collect();
        let at = papers.iter().position(|code| *code == s.paper);
        let paper_label = dialog::label("Paper si&ze:").w(px(LABEL_W));
        let paper = widgets::combo("Paper size", &names, at, &[], PAPER_W, cx, {
            move |this, at, _, cx| this.edit_page_setup(cx, |d| d.setup.paper = papers[at])
        });
        let first_label = dialog::label("Fi&rst page number:");
        let first = self.ps_field(Field::FirstPage, d, window, cx).w(px(44.));
        column()
            .gap_2()
            .child(heading("Orientation"))
            .child(orientation.pl_2p5().pb_3())
            .child(heading("Scaling"))
            .child(column().pl_2p5().gap_1().child(adjust).child(fit))
            .child(
                div()
                    .mt_3()
                    .h(px(crate::workbook::tokens::STROKE_THIN))
                    .bg(colors::stroke1()),
            )
            .child(row().child(paper_label).child(paper))
            .child(
                row()
                    .child(widgets::disabled_label("Print &quality:").w(px(LABEL_W)))
                    .child(widgets::disabled_combo("Print quality", "", PAPER_W)),
            )
            .child(row().mt_2().child(first_label).child(first))
    }

    fn margins_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        // Excel stands the six round a picture of the page: Top and
        // Header over it, Left and Right beside it, Bottom and Footer
        // under it. They are made, and so tabbed, row by row.
        let placed = |written: &'static str,
                      field: Field,
                      (x, y): (f32, f32),
                      this: &Self,
                      cx: &mut Context<Self>| {
            column()
                .absolute()
                .left(px(x))
                .top(px(y))
                .child(dialog::label(written))
                .child(this.ps_spin(field, SPIN_W, d, window, cx))
        };
        let around = div()
            .relative()
            .h(px(250.))
            .child(placed("&Top:", Field::MarginTop, (213., 0.), self, cx))
            .child(placed(
                "He&ader:",
                Field::MarginHeader,
                (318., 0.),
                self,
                cx,
            ))
            .child(placed("&Left:", Field::MarginLeft, (108., 105.), self, cx))
            .child(placed(
                "&Right:",
                Field::MarginRight,
                (318., 105.),
                self,
                cx,
            ))
            .child(placed(
                "&Bottom:",
                Field::MarginBottom,
                (213., 210.),
                self,
                cx,
            ))
            .child(placed(
                "&Footer:",
                Field::MarginFooter,
                (318., 210.),
                self,
                cx,
            ))
            .child(
                // The page, with its margins marked.
                div()
                    .absolute()
                    .left(px(167.))
                    .top(px(43.))
                    .w(px(142.))
                    .h(px(165.))
                    .p_3()
                    .bg(colors::bg1())
                    .border_1()
                    .border_color(colors::stroke_control())
                    .child(
                        div()
                            .size_full()
                            .border_1()
                            .border_dashed()
                            .border_color(colors::stroke1()),
                    ),
            );
        column()
            .gap_1()
            .child(around)
            .child(heading("Center on page"))
            .child(
                column()
                    .pl_2p5()
                    .gap_1()
                    .child(Self::ps_check(
                        "Hori&zontally",
                        s.center_horizontally,
                        cx,
                        |s| s.center_horizontally ^= true,
                    ))
                    .child(Self::ps_check(
                        "&Vertically",
                        s.center_vertically,
                        cx,
                        |s| s.center_vertically ^= true,
                    )),
            )
    }

    /// The headers (or footers) Excel offers ready made, as the combo
    /// box lists them and as they are written.
    fn hf_presets(&self, d: &PageSetupDialog) -> Vec<(SharedString, String)> {
        let ctx = header_context(self, d.sheet);
        vec![
            ("(none)".into(), String::new()),
            ("Page 1".into(), "&CPage &P".to_owned()),
            ("Page 1 of ?".into(), "&CPage &P of &N".to_owned()),
            (ctx.sheet.clone().into(), "&C&A".to_owned()),
            (ctx.file.clone().into(), "&C&F".to_owned()),
            (
                format!("{}, Page 1", ctx.sheet).into(),
                "&C&A&RPage &P".to_owned(),
            ),
            (
                format!("{}, Page 1", ctx.file).into(),
                "&C&F&RPage &P".to_owned(),
            ),
        ]
    }

    /// What a header or footer prints on the first page, section by
    /// section: the picture over the Header combo box and under Footer's.
    fn hf_sample(&self, d: &PageSetupDialog, footer: bool) -> Div {
        let mut ctx = header_context(self, d.sheet);
        (ctx.page, ctx.pages) = (1, 1);
        let sections = split_sections(&d.hf_now(footer)).map(|section| {
            let lines: Vec<SharedString> = zcel_core::print::render_section(&section, &ctx)
                .into_iter()
                .map(|runs| {
                    let line: String = runs
                        .into_iter()
                        .map(|run| match run.picture {
                            true => "[Picture]".to_owned(),
                            false => run.text,
                        })
                        .collect();
                    SharedString::from(line)
                })
                .collect();
            div()
                .flex_1()
                .overflow_hidden()
                .flex()
                .flex_col()
                .children(lines)
        });
        let [left, center, right] = sections;
        div()
            .h(px(54.))
            .px_2()
            .flex()
            .gap_2()
            .when(footer, |d| d.items_end())
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .overflow_hidden()
            .child(left)
            .child(center.items_center())
            .child(right.items_end())
    }

    /// The combo box of ready-made headers (or footers); one typed in the
    /// Header dialog is listed after them, as Excel lists it.
    #[track_caller]
    fn hf_combo(&self, d: &PageSetupDialog, footer: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut presets = self.hf_presets(d);
        let now = d.hf_now(footer);
        let at = presets.iter().position(|(_, written)| *written == now);
        let at = at.unwrap_or_else(|| {
            let shown = split_sections(&now)
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ");
            presets.push((shown.into(), now));
            presets.len() - 1
        });
        let labels: Vec<SharedString> = presets.iter().map(|(label, _)| label.clone()).collect();
        let name = if footer { "Footer" } else { "Header" };
        widgets::combo(
            name,
            &labels,
            Some(at),
            &[],
            HF_W,
            cx,
            move |this, at, _, cx| {
                let written = presets[at].1.clone();
                this.edit_page_setup(cx, |d| d.set_hf_now(footer, &written));
            },
        )
    }

    fn header_tab(&self, d: &PageSetupDialog, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let h = &s.header_footer;
        let header_label = dialog::label("He&ader:");
        let header = self.hf_combo(d, false, cx);
        let custom = row()
            .justify_center()
            .gap(px(controls::BUTTON_GAP))
            .child(dialog::button(
                "&Custom Header\u{2026}",
                cx,
                |this, _, cx| {
                    this.dialog_keys.enter_field();
                    this.edit_page_setup(cx, |d| d.open_custom(false));
                },
            ))
            .child(dialog::button(
                "C&ustom Footer\u{2026}",
                cx,
                |this, _, cx| {
                    this.dialog_keys.enter_field();
                    this.edit_page_setup(cx, |d| d.open_custom(true));
                },
            ));
        let footer_label = dialog::label("&Footer:");
        let footer = self.hf_combo(d, true, cx);
        let boxes = column()
            .gap_1()
            .child(dialog::checkbox(
                "&Different odd and even pages",
                h.different_odd_even,
                cx,
                |this, _, cx| {
                    this.edit_page_setup(cx, |d| {
                        d.setup.header_footer.different_odd_even ^= true;
                        if !d.setup.header_footer.different_odd_even && d.hf_pages == HfPages::Even
                        {
                            d.edit_hf(HfPages::Odd);
                        }
                    });
                },
            ))
            .child(dialog::checkbox(
                "Different f&irst page",
                h.different_first,
                cx,
                |this, _, cx| {
                    this.edit_page_setup(cx, |d| {
                        d.setup.header_footer.different_first ^= true;
                        if !d.setup.header_footer.different_first && d.hf_pages == HfPages::First {
                            d.edit_hf(HfPages::Odd);
                        }
                    });
                },
            ))
            .child(Self::ps_check(
                "Sca&le with document",
                h.scale_with_doc,
                cx,
                |s| s.header_footer.scale_with_doc ^= true,
            ))
            .child(Self::ps_check(
                "Align with page &margins",
                h.align_with_margins,
                cx,
                |s| s.header_footer.align_with_margins ^= true,
            ));
        column()
            .gap_1()
            .child(self.hf_sample(d, false))
            .child(column().child(header_label).child(header))
            .child(custom.my_2())
            .child(column().child(footer_label).child(footer))
            .child(self.hf_sample(d, true).mt_2())
            .child(boxes.mt_1())
    }

    fn sheet_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let area_label = dialog::label("Print &area:");
        let area = self.ps_field(Field::PrintArea, d, window, cx).flex_1();
        let rows_label = dialog::label("&Rows to repeat at top:").w(px(TITLES_W));
        let rows = self.ps_field(Field::TitleRows, d, window, cx).flex_1();
        let cols_label = dialog::label("&Columns to repeat at left:").w(px(TITLES_W));
        let cols = self.ps_field(Field::TitleCols, d, window, cx).flex_1();
        let checks = column()
            .gap_1()
            .child(Self::ps_check("&Gridlines", s.gridlines, cx, |s| {
                s.gridlines ^= true
            }))
            .child(Self::ps_check(
                "&Black and white",
                s.black_and_white,
                cx,
                |s| s.black_and_white ^= true,
            ))
            .child(Self::ps_check("Draft &quality", s.draft, cx, |s| {
                s.draft ^= true
            }))
            .child(Self::ps_check(
                "Row and co&lumn headings",
                s.headings,
                cx,
                |s| s.headings ^= true,
            ));
        const ERRORS: [(&str, PrintErrors); 4] = [
            ("displayed", PrintErrors::Displayed),
            ("<blank>", PrintErrors::Blank),
            ("--", PrintErrors::Dash),
            ("#N/A", PrintErrors::NotAvailable),
        ];
        let comments = row()
            .child(widgets::disabled_label("Co&mments and notes:").w(px(COMBO_LABEL_W)))
            .child(widgets::disabled_combo(
                "Comments and notes",
                "(None)",
                SHEET_COMBO_W,
            ));
        let errors_label = dialog::label("Cell &errors as:").w(px(COMBO_LABEL_W));
        let errors = widgets::combo(
            "Cell errors as",
            &ERRORS.map(|(label, _)| SharedString::new_static(label)),
            ERRORS.iter().position(|(_, v)| *v == s.errors),
            &[],
            SHEET_COMBO_W,
            cx,
            |this, at, _, cx| this.edit_page_setup(cx, |d| d.setup.errors = ERRORS[at].1),
        );
        let order = dialog::group(
            "Page order",
            [
                Self::ps_choice(
                    "&Down, then over",
                    PageOrder::DownThenOver,
                    s.page_order,
                    cx,
                    |s, v| s.page_order = v,
                ),
                Self::ps_choice(
                    "O&ver, then down",
                    PageOrder::OverThenDown,
                    s.page_order,
                    cx,
                    |s, v| s.page_order = v,
                ),
            ],
        )
        .flex_col()
        .items_start();
        column()
            .gap_2()
            .child(row().child(area_label).child(area))
            .child(heading("Print titles"))
            .child(
                column()
                    .pl_2p5()
                    .gap_1()
                    .child(row().child(rows_label).child(rows))
                    .child(row().child(cols_label).child(cols)),
            )
            .child(heading("Print"))
            .child(
                div()
                    .pl_2p5()
                    .flex()
                    .items_start()
                    .justify_between()
                    .child(checks)
                    .child(
                        column()
                            .gap_1()
                            .child(comments)
                            .child(row().child(errors_label).child(errors)),
                    ),
            )
            .child(heading("Page order"))
            .child(order.pl_2p5())
    }

    /// The Header or the Footer dialog, over Page Setup: the three
    /// sections of the pages chosen on its tab strip, and the buttons
    /// that write a code where the caret is.
    fn render_custom_hf(
        &self,
        d: &PageSetupDialog,
        footer: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let what = if footer { "Footer" } else { "Header" };
        let h = &d.setup.header_footer;
        // A page for each kind of page that has a header of its own.
        let mut pages = vec![(
            match (h.different_odd_even, footer) {
                (true, false) => "Odd Page Header",
                (true, true) => "Odd Page Footer",
                (false, false) => "Header",
                (false, true) => "Footer",
            },
            HfPages::Odd,
        )];
        if h.different_odd_even {
            let label = if footer {
                "Even Page Footer"
            } else {
                "Even Page Header"
            };
            pages.push((label, HfPages::Even));
        }
        if h.different_first {
            let label = if footer {
                "First Page Footer"
            } else {
                "First Page Header"
            };
            pages.push((label, HfPages::First));
        }
        let tabs: Vec<Stateful<Div>> = pages
            .into_iter()
            .map(|(label, p)| {
                widgets::tab(label, d.hf_pages == p, cx, move |this, _, cx| {
                    this.edit_page_setup(cx, |d| d.edit_hf(p));
                })
            })
            .collect();
        let strip = widgets::tabs(what, tabs);
        let insert = |label: &'static str, code: &'static str, cx: &mut Context<Self>| {
            dialog::button(label, cx, move |this, window, cx| {
                window.focus(&this.print_ui.focus, cx);
                this.dialog_keys.enter_field();
                this.edit_page_setup(cx, |d| {
                    if let Some(buffer) = d.buffer() {
                        buffer.insert(code);
                    }
                });
            })
        };
        let picture = |label: &'static str,
                       run: fn(&mut Self, &mut Window, &mut Context<Self>),
                       cx: &mut Context<Self>| {
            dialog::button(label, cx, move |this, window, cx| {
                window.focus(&this.print_ui.focus, cx);
                this.dialog_keys.enter_field();
                run(this, window, cx);
            })
        };
        let insert_picture = picture("&Insert Picture", Self::choose_setup_picture, cx);
        let format_picture = match d.section_picture() {
            Some(_) => picture("F&ormat Picture", Self::format_setup_picture, cx),
            None => dialog::disabled_button("F&ormat Picture"),
        };
        // Excel's ten buttons are pictures; zcel names them. Formatting
        // text it has not.
        let tools = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(dialog::disabled_button("&Format Text"))
            .child(insert("Page N&umber", "&P", cx))
            .child(insert("&Total Pages", "&N", cx))
            .child(insert("&Date", "&D", cx))
            .child(insert("Ti&me", "&T", cx))
            .child(insert("File &Path", "&Z", cx))
            .child(insert("Fil&e Name", "&F", cx))
            .child(insert("Sheet N&ame", "&A", cx))
            .child(insert_picture)
            .child(format_picture);
        let fields = if footer {
            [Field::FooterLeft, Field::FooterCenter, Field::FooterRight]
        } else {
            [Field::HeaderLeft, Field::HeaderCenter, Field::HeaderRight]
        };
        let section = |written: &'static str, field: Field, this: &Self, cx: &mut Context<Self>| {
            let label = dialog::label(written);
            let text = d.texts[field.index()].text();
            let current = d.typing() == Some(field);
            let field_box = this.dialog_text_box(
                TextTarget::PageSetup,
                field.label(),
                text,
                current,
                SECTION_H,
                window,
                cx,
                move |this, _, cx| this.edit_page_setup(cx, |d| d.field = field),
            );
            column().flex_1().child(label).child(field_box)
        };
        let sections = div()
            .flex()
            .gap_0p5()
            .child(section("&Left section:", fields[0], self, cx))
            .child(section("&Center section:", fields[1], self, cx))
            .child(section("&Right section:", fields[2], self, cx));
        let body = column()
            .gap_2()
            .child(
                column()
                    .child("To format text:  select the text, then choose the Format Text button.")
                    .child(
                        "To insert a page number, date, time, file path, filename, or tab name:  \
                         position the insertion point in the edit box, then choose the \
                         appropriate button.",
                    )
                    .child(
                        "To insert picture: press the Insert Picture button.  To format your \
                         picture, place the cursor in the edit box and press the Format Picture \
                         button.",
                    )
                    .child(
                        "A code stands for each: &P the page number, &N the number of pages, \
                         &D the date, &T the time, &Z the path, &F the file, &A the sheet \
                         and &G the picture.",
                    ),
            )
            .child(tools)
            .child(sections);
        let panel = self.text_keys(
            dialog::panel(what, CUSTOM_W, self.bar_height() + 48., window, cx)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.print_ui.focus)
                .child(strip)
                .child(widgets::page().p_2p5().child(body))
                .child(dialog::buttons([
                    dialog::default_button("OK", cx, |this, _, cx| {
                        this.edit_page_setup(cx, |d| d.close_custom(true));
                    }),
                    dialog::button("Cancel", cx, |this, _, cx| {
                        this.edit_page_setup(cx, |d| d.close_custom(false));
                    }),
                ]))
                .on_action(cx.listener(|this, _: &Confirm, _, cx| {
                    this.edit_page_setup(cx, |d| d.close_custom(true));
                }))
                .on_action(cx.listener(|this, _: &Cancel, _, cx| {
                    this.edit_page_setup(cx, |d| d.close_custom(false));
                })),
            TextTarget::PageSetup,
            cx,
        );
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(panel)
    }

    pub(super) fn render_page_setup(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if let Some(running) = self.print_ui.running.as_ref().filter(|e| e.is_shown()) {
            return Some(self.render_exporting(running, window, cx));
        }
        let still_open = self
            .print_ui
            .dialog
            .as_ref()
            .is_some_and(|d| d.sheet == self.state.sheet());
        if !still_open {
            self.print_ui.dialog = None;
            return None;
        }
        let d = self.print_ui.dialog.as_ref()?;
        let tabs: Vec<Stateful<Div>> = Tab::ALL
            .into_iter()
            .map(|tab| {
                widgets::tab(tab.label(), tab == d.tab, cx, move |this, _, cx| {
                    this.edit_page_setup(cx, |d| d.show(tab));
                })
            })
            .collect();
        let strip = widgets::tabs("Page Setup", tabs);
        let body = match d.tab {
            Tab::Page => self.page_tab(d, window, cx),
            Tab::Margins => self.margins_tab(d, window, cx),
            Tab::HeaderFooter => self.header_tab(d, cx),
            Tab::Sheet => self.sheet_tab(d, window, cx),
        };
        // Print and Print Preview both show the pages, where zcel prints
        // from; from the preview itself Excel greys them. Options is the
        // printer's own dialog, which zcel has not.
        let preview = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.apply_page_setup(window, cx);
            if this.print_ui.dialog.is_none() {
                this.open_preview(window, cx);
            }
        };
        let in_page = if self.print_ui.from_preview {
            [
                dialog::disabled_button("&Print\u{2026}"),
                dialog::disabled_button("Print Previe&w"),
            ]
        } else {
            [
                dialog::button("&Print\u{2026}", cx, preview),
                dialog::button("Print Previe&w", cx, preview),
            ]
        };
        let in_page = dialog::buttons(
            in_page
                .into_iter()
                .chain([dialog::disabled_button("&Options\u{2026}")]),
        )
        .mt_0();
        let custom = d.custom.as_ref().map(|c| c.footer);
        let error = d.error.clone();
        let panel = dialog::panel("Page Setup", DIALOG_W, self.bar_height() + 24., window, cx)
            .child(strip)
            .child(
                widgets::page()
                    .h(px(PAGE_H))
                    .p_2p5()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().child(body))
                    .child(in_page),
            )
            .children(error_line(error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_page_setup),
                dialog::button("Cancel", cx, Self::close_page_setup),
            ]));
        // Under the Header or Footer dialog this one waits: the keys and
        // the typing are the other's.
        let panel = if custom.is_some() {
            panel.into_any_element()
        } else {
            self.text_keys(
                panel
                    .key_context(DIALOG_CONTEXT)
                    .track_focus(&self.print_ui.focus)
                    .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                        this.apply_page_setup(window, cx);
                    }))
                    .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                        this.close_page_setup(window, cx);
                    })),
                TextTarget::PageSetup,
                cx,
            )
            .into_any_element()
        };
        let over = custom.map(|footer| {
            let d = self.print_ui.dialog.as_ref();
            dialog::scope(|| d.map(|d| self.render_custom_hf(d, footer, window, cx)))
        });
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel)
                .children(over.flatten()),
        )
    }
}

/// How wide the dialog of an export under way is.
const EXPORTING_W: f32 = 320.;

/// A number with commas between its thousands.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Why `pages` pages are not printed or exported, and what to do.
pub(super) fn too_many_pages(pages: usize) -> String {
    format!(
        "This has {} pages, and zcel prints or exports at most {} at a time. \
         Set a print area, or delete what is far down or far right on the sheet.",
        grouped(pages),
        grouped(zcel_io::MAX_PAGES)
    )
}

/// The widths of the Page Setup dialog's label columns and combo boxes,
/// from Excel's: the two scaling radio buttons, the labels of the paper
/// rows, the combo boxes of the Header/Footer page (the page's width) and
/// of the Sheet page, and the labels before its fields and combo boxes.
const RADIO_W: f32 = 70.;
const LABEL_W: f32 = 62.;
const HF_W: f32 = 475.;
const TITLES_W: f32 = 128.;
const COMBO_LABEL_W: f32 = 106.;
const SHEET_COMBO_W: f32 = 197.;

/// Where the pages to print are written: the person's own temporary folder.
/// Linux has one for everybody, where another could read the pages, or put
/// a link of this name to a folder whose files would then be deleted, so
/// there they are beside the recovery copies. A test has them there too:
/// it prints, and is not to delete the pages of the person running it.
fn printed_folder() -> PathBuf {
    let shared = cfg!(test) || !cfg!(any(target_os = "windows", target_os = "macos"));
    shared
        .then(super::recent::config_dir)
        .flatten()
        .unwrap_or_else(std::env::temp_dir)
        .join("zcel-print")
}

/// Deletes the pages printed a while ago, as zcel starts and before each
/// print: they can be read by whoever finds them, whatever password the
/// workbook has. The program that prints them does not say when it is
/// done, and keeps those it has open.
pub fn clear_printed() {
    clear_older(&printed_folder(), std::time::Duration::from_secs(600));
}

fn clear_older(folder: &Path, age: std::time::Duration) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|e| e >= age));
        if old && entry.path().extension().is_some_and(|x| x == "pdf") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// What a PDF of the pages is given to the system for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Handed {
    ToPrint,
    /// To be looked at, as it cannot be printed, and why.
    ToSee(String),
}

/// What the PDF of a sheet's pages is called. A sheet may have letters in
/// its name that a file may not, and one from anywhere a path.
fn printed_name(stem: &str, sheet: &str) -> String {
    let sheet = sheet.replace(|c: char| c.is_control() || "<>:\"/\\|?*".contains(c), "_");
    format!("{stem} \u{2013} {sheet} ({}).pdf", std::process::id())
}

/// Has Windows open the file at `path` with the program for it. The path
/// is given as it is and no command is made of it.
#[cfg(all(windows, not(any(test, feature = "shots"))))]
fn open_with_shell(path: &Path) -> Result<(), String> {
    use winsafe::{HWND, co, prelude::Handle};
    let path = path.to_str().ok_or("the path is not Unicode")?;
    HWND::NULL
        .ShellExecute("open", path, None, None, co::SW::SHOWNORMAL)
        .map_err(|e| e.to_string())
}

#[cfg(not(all(windows, not(any(test, feature = "shots")))))]
fn open_with_shell(_: &Path) -> Result<(), String> {
    Err("nothing is opened here".to_owned())
}

/// Hands the PDF at `path` to the system. Returns what the status bar says
/// happened.
fn hand_over(path: &Path, how: &Handed) -> Result<String, String> {
    use std::process::Command;
    let done = |what: &str| match how {
        Handed::ToPrint => what.to_owned(),
        Handed::ToSee(why) => format!("{why} The pages are open as a PDF."),
    };
    // A test runs every command, Print among them, and paper is not to
    // come out of the printer of whoever runs the tests, nor a window open
    // before them: the pages are written and the rest is taken as done. So
    // for pictures of zcel.
    if cfg!(any(test, feature = "shots")) {
        return Ok(done("The pages went to the system to print."));
    }
    let run = |command: &mut Command| -> Result<(), String> {
        let status = command.status().map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("{status}"))
        }
    };
    if cfg!(target_os = "macos") {
        // Preview shows the pages with the system's print dialog up.
        run(Command::new("open").arg("-a").arg("Preview").arg(path))?;
        let script = format!(
            "tell application \"Preview\" to print (POSIX file \"{}\") with print dialog",
            path.display()
                .to_string()
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
        );
        // Leave the dialog to the user; the script returns when they
        // answer it.
        Command::new("osascript")
            .arg("-e")
            .arg(script)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(done("The pages are open in Preview, ready to print."))
    } else if cfg!(target_os = "windows") {
        open_with_shell(path).map_err(|_| {
            "there is no printer, and no program opened the PDF of the pages. Export as PDF \
             writes one where you choose."
                .to_owned()
        })?;
        Ok(done("The pages are open as a PDF."))
    } else {
        match run(Command::new("lp").arg(path)) {
            Ok(()) => Ok(done("The pages went to the default printer.")),
            Err(_) => {
                run(Command::new("xdg-open").arg(path))?;
                Ok(done(
                    "There is no lp to print with; the pages are open in the PDF viewer.",
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::print::PageSetup;

    fn dialog(setup: PageSetup) -> PageSetupDialog {
        PageSetupDialog::new(zcel_core::Book::new().first_sheet(), "Q1 Data", setup)
    }

    fn type_into(d: &mut PageSetupDialog, field: Field, text: &str) {
        d.texts[field.index()] = TextBuffer::new(text);
    }

    /// A workbook in a headless window, with 1 in A1 and in `last`.
    fn open(
        cx: &mut gpui::TestAppContext,
        last: zcel_core::CellRef,
    ) -> (gpui::Entity<Workbook>, &mut gpui::VisualTestContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let mut book = zcel_core::Book::new();
        for at in [zcel_core::CellRef::new(0, 0), last] {
            book.set_input(book.first_sheet(), at, "1").unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    #[gpui::test]
    fn an_export_of_millions_of_pages_is_refused(cx: &mut gpui::TestAppContext) {
        let last = zcel_core::CellRef::new(zcel_core::MAX_ROWS - 1, zcel_core::MAX_COLS - 1);
        let (wb, vcx) = open(cx, last);
        let path = super::printed_folder().join("all.pdf");
        wb.update_in(vcx, |wb, window, cx| {
            wb.export_to(path.clone(), None, window, cx);
        });
        vcx.run_until_parked();
        let said = wb.read_with(vcx, |wb, _| wb.notice.as_ref().unwrap().text.clone());
        assert!(said.contains("at most 100,000 at a time"), "{said}");
        assert!(!path.exists());
        assert!(wb.read_with(vcx, |wb, _| wb.print_ui.running.is_none()));
    }

    #[gpui::test]
    fn a_long_export_shows_how_far_it_is_and_is_cancelled(cx: &mut gpui::TestAppContext) {
        use crate::workbook::a11y_shell::seen;
        let (wb, vcx) = open(cx, zcel_core::CellRef::new(499, 0));
        let progress = Arc::new(Progress::default());
        progress.pages.store(1200, Ordering::Relaxed);
        progress.done.store(999, Ordering::Relaxed);
        wb.update_in(vcx, |wb, window, cx| {
            wb.print_ui.running = Some(Exporting {
                print: false,
                progress: progress.clone(),
                slow: false,
            });
            wb.show_export_progress(progress.clone(), window, cx);
        });
        let shown = || {
            let frame = seen::last_frame();
            let at = frame.iter().find(|a| a.role == Role::ProgressIndicator);
            at.map(|a| a.label.to_string())
        };
        vcx.run_until_parked();
        assert_eq!(shown(), None, "a short one shows no dialog");
        vcx.executor().advance_clock(SHOWN_EVERY);
        vcx.run_until_parked();
        assert_eq!(shown().as_deref(), Some("Page 1,000 of 1,200"));
        assert!(wb.read_with(vcx, |wb, _| wb.modal_dialog_open()));
        vcx.simulate_keystrokes("escape");
        assert!(progress.stop.load(Ordering::Relaxed));
        // What it was for ends it, and the grid has the keyboard again.
        wb.update_in(vcx, |wb, window, cx| {
            wb.focus_under_print_dialog(window, cx);
            wb.print_ui.running = None;
        });
        vcx.executor().advance_clock(SHOWN_EVERY);
        vcx.run_until_parked();
        assert_eq!(shown(), None);
    }

    #[test]
    fn tests_print_into_a_folder_of_their_own() {
        let folder = super::printed_folder();
        assert_ne!(folder, std::env::temp_dir().join("zcel-print"));
        assert!(folder.starts_with(crate::workbook::recent::config_dir().unwrap()));
    }

    #[test]
    fn pages_printed_a_while_ago_are_deleted() {
        use std::time::Duration;
        let folder = crate::test_folder::Folder::new("printed");
        for name in ["a.pdf", "b.txt"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        super::clear_older(&folder, Duration::from_secs(600));
        assert!(folder.join("a.pdf").exists());
        super::clear_older(&folder, Duration::ZERO);
        assert!(!folder.join("a.pdf").exists());
        assert!(folder.join("b.txt").exists());
    }

    /// A sheet's name may have what a file's may not, and a workbook made
    /// to do harm a path in it.
    #[test]
    fn a_sheets_name_makes_a_name_of_a_file() {
        let folder = crate::test_folder::Folder::new("named");
        for sheet in ["<2020 | \"a\"", "..\\..\\x", "../x", "$x & [\u{e9}] 'b'"] {
            let path = folder.join(super::printed_name("Book", sheet));
            assert_eq!(path.parent(), Some(&*folder), "{sheet}");
            std::fs::write(&path, "x").unwrap();
        }
    }

    #[test]
    fn the_fields_read_back_into_the_setup() {
        let setup = PageSetup {
            scale: 85,
            print_area: vec![parse_range("A1:C20").unwrap()],
            title_rows: Some((0, 1)),
            ..PageSetup::default()
        };
        let mut d = dialog(setup.clone());
        assert_eq!(d.result().unwrap(), setup);
        type_into(&mut d, Field::HeaderCenter, "Page &P of &N");
        type_into(&mut d, Field::FooterRight, "&D");
        type_into(&mut d, Field::MarginLeft, "0.25");
        type_into(&mut d, Field::TitleCols, "'Q1 Data'!$A:$B");
        type_into(&mut d, Field::PrintArea, "'Q1 Data'!A1:B5,D1:E5");
        let s = d.result().unwrap();
        assert_eq!(s.header_footer.odd_header, "&CPage &P of &N");
        assert_eq!(s.header_footer.odd_footer, "&R&D");
        assert_eq!(s.margins.left, 0.25);
        assert_eq!(s.title_cols, Some((0, 1)));
        assert_eq!(s.print_area.len(), 2);
    }

    #[test]
    fn bad_fields_say_what_is_wrong() {
        let mut d = dialog(PageSetup::default());
        type_into(&mut d, Field::Scale, "5");
        assert!(d.result().unwrap_err().contains("scale"));
        type_into(&mut d, Field::Scale, "100");
        type_into(&mut d, Field::MarginLeft, "5");
        type_into(&mut d, Field::MarginRight, "4");
        assert!(d.result().unwrap_err().contains("no room"));
        type_into(&mut d, Field::MarginLeft, "0.7");
        type_into(&mut d, Field::MarginRight, "0.7");
        type_into(&mut d, Field::TitleRows, "A1:B2");
        assert!(d.result().unwrap_err().contains("Rows to repeat"));
        type_into(&mut d, Field::TitleRows, "");
        type_into(&mut d, Field::PrintArea, "Other!A1:B2");
        assert!(d.result().is_err());
    }

    #[test]
    fn first_and_even_page_headers_edit_apart() {
        let mut setup = PageSetup::default();
        setup.header_footer.odd_header = "&COdd".into();
        setup.header_footer.different_first = true;
        setup.header_footer.different_odd_even = true;
        let mut d = dialog(setup);
        assert_eq!(d.texts[Field::HeaderCenter.index()].text(), "Odd");
        d.edit_hf(HfPages::First);
        type_into(&mut d, Field::HeaderCenter, "Cover");
        d.edit_hf(HfPages::Even);
        type_into(&mut d, Field::FooterRight, "&P");
        let s = d.result().unwrap();
        let h = &s.header_footer;
        assert_eq!(h.odd_header, "&COdd");
        assert_eq!(h.first_header, "&CCover");
        assert_eq!(h.even_footer, "&R&P");
        assert!(h.even_header.is_empty());
    }

    #[gpui::test]
    fn page_setup_opens_on_the_page_asked_for(cx: &mut gpui::TestAppContext) {
        let (wb, vcx) =
            cx.add_window_view(|_, cx| Workbook::new(zcel_core::Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        for page in Tab::ALL {
            vcx.dispatch_action(PageSetupOn { page });
            vcx.run_until_parked();
            let (tab, field) = vcx.update(|_, cx| {
                let d = wb.read(cx).print_ui.dialog.as_ref().unwrap();
                (d.tab, d.field)
            });
            assert_eq!(tab, page);
            assert_eq!(field, page.fields()[0], "its first field is current");
            wb.update_in(vcx, |wb, window, cx| wb.close_page_setup(window, cx));
            vcx.run_until_parked();
        }
    }

    mod dialog_tests {
        use gpui::accesskit::Role;
        use gpui::{Entity, TestAppContext, VisualTestContext};
        use zcel_core::Book;

        use super::super::*;
        use crate::workbook::a11y_shell::{Access, seen};
        use crate::workbook::key_bindings;

        fn open(cx: &mut TestAppContext, page: Tab) -> (Entity<Workbook>, &mut VisualTestContext) {
            cx.update(|cx| cx.bind_keys(key_bindings()));
            let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
            vcx.update(|window, cx| {
                let focus = wb.read(cx).focus.clone();
                window.focus(&focus, cx);
            });
            vcx.dispatch_action(PageSetupOn { page });
            vcx.run_until_parked();
            (wb, vcx)
        }

        fn of(role: Role, name: &str) -> Access {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        }

        fn has(role: Role, name: &str) -> bool {
            seen::last_frame()
                .into_iter()
                .any(|a| a.role == role && a.label == name)
        }

        fn current() -> String {
            seen::last_frame()
                .into_iter()
                .find(|a| a.current)
                .map(|a| a.label.to_string())
                .unwrap_or_default()
        }

        fn keys(vcx: &mut VisualTestContext, keys: &str) {
            vcx.simulate_keystrokes(keys);
            vcx.run_until_parked();
        }

        fn setup<T>(
            wb: &Entity<Workbook>,
            vcx: &mut VisualTestContext,
            f: impl FnOnce(&PageSetupDialog) -> T,
        ) -> T {
            wb.read_with(vcx, |wb, _| f(wb.print_ui.dialog.as_ref().unwrap()))
        }

        #[gpui::test]
        fn the_page_page_is_excels_with_what_it_greys_greyed(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, Tab::Page);
            of(Role::TabList, "Page Setup");
            assert_eq!(of(Role::Tab, "Page").selected, Some(true));
            for tab in ["Margins", "Header/Footer", "Sheet"] {
                assert_eq!(of(Role::Tab, tab).selected, Some(false));
            }
            assert_eq!(
                of(Role::RadioButton, "Portrait").shortcut.as_deref(),
                Some("Alt+T")
            );
            assert_eq!(
                of(Role::RadioButton, "Landscape").shortcut.as_deref(),
                Some("Alt+L")
            );
            // Adjust to is chosen: its spin box is open, Fit to's two wait.
            let scale = of(Role::SpinButton, "Percent normal size");
            assert!(!scale.disabled && scale.value.as_deref() == Some("100"));
            assert!(of(Role::SpinButton, "page wide").disabled);
            assert!(of(Role::SpinButton, "tall").disabled);
            // The scale has the caret; Up steps it by 5.
            assert_eq!(current(), "Percent normal size");
            keys(vcx, "up");
            assert_eq!(
                of(Role::SpinButton, "Percent normal size").value.as_deref(),
                Some("105")
            );
            // Alt+F chooses Fit to, and the spin boxes change places.
            keys(vcx, "alt-f");
            assert!(setup(&wb, vcx, |d| d.setup.fit_to_page));
            assert!(of(Role::SpinButton, "Percent normal size").disabled);
            assert!(!of(Role::SpinButton, "page wide").disabled);
            // The paper is a combo box; the print quality is the
            // printer's, which zcel does not ask.
            let paper = of(Role::ComboBox, "Paper size");
            assert_eq!(paper.shortcut.as_deref(), Some("Alt+Z"));
            assert_eq!(paper.value.as_deref(), Some("Letter"));
            assert!(of(Role::ComboBox, "Print quality").disabled);
            keys(vcx, "alt-z down");
            assert_ne!(
                of(Role::ComboBox, "Paper size").value.as_deref(),
                Some("Letter")
            );
            let first = of(Role::TextInput, "First page number");
            assert_eq!(first.value.as_deref(), Some("Auto"));
            assert_eq!(first.shortcut.as_deref(), Some("Alt+R"));
            // Excel's three buttons in the page; Options is the printer's.
            assert!(!of(Role::Button, "Print\u{2026}").disabled);
            assert!(!of(Role::Button, "Print Preview").disabled);
            assert!(of(Role::Button, "Options\u{2026}").disabled);
            // OK takes the scale stepped and the fit chosen.
            wb.update_in(vcx, |wb, window, cx| wb.apply_page_setup(window, cx));
            let applied = wb.read_with(vcx, |wb, _| wb.state.page_setup().clone());
            assert!(applied.fit_to_page);
            assert_eq!(applied.scale, 105);
            assert_eq!(applied.first_page_number, None);
        }

        #[gpui::test]
        fn the_margins_are_spin_boxes_round_the_page(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, Tab::Margins);
            for (name, key) in [
                ("Top", "Alt+T"),
                ("Header", "Alt+A"),
                ("Left", "Alt+L"),
                ("Right", "Alt+R"),
                ("Bottom", "Alt+B"),
                ("Footer", "Alt+F"),
            ] {
                assert_eq!(of(Role::SpinButton, name).shortcut.as_deref(), Some(key));
            }
            // Tab takes them row by row, as they stand.
            assert_eq!(current(), "Top");
            let mut round = Vec::new();
            for _ in 0..5 {
                keys(vcx, "tab");
                round.push(current());
            }
            assert_eq!(round, ["Header", "Left", "Right", "Bottom", "Footer"]);
            // Down takes a quarter inch off the footer's.
            keys(vcx, "down");
            assert_eq!(
                of(Role::SpinButton, "Footer").value.as_deref(),
                Some("0.05")
            );
            keys(vcx, "alt-z alt-v");
            wb.update_in(vcx, |wb, window, cx| wb.apply_page_setup(window, cx));
            let applied = wb.read_with(vcx, |wb, _| wb.state.page_setup().clone());
            assert_eq!(applied.margins.footer, 0.05);
            assert!(applied.center_horizontally && applied.center_vertically);
        }

        #[gpui::test]
        fn headers_are_chosen_ready_made_or_written_in_the_header_dialog(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, Tab::HeaderFooter);
            let header = of(Role::ComboBox, "Header");
            assert_eq!(header.value.as_deref(), Some("(none)"));
            assert_eq!(header.shortcut.as_deref(), Some("Alt+A"));
            assert_eq!(
                of(Role::ComboBox, "Footer").shortcut.as_deref(),
                Some("Alt+F")
            );
            // The page has no field: typing is kept nowhere.
            vcx.simulate_input("stray");
            assert_eq!(
                setup(&wb, vcx, |d| d.hf_fields()),
                (String::new(), String::new())
            );
            // Down chooses the next ready-made header.
            keys(vcx, "alt-a down down");
            assert_eq!(
                of(Role::ComboBox, "Header").value.as_deref(),
                Some("Page 1 of ?")
            );
            assert_eq!(setup(&wb, vcx, |d| d.hf_now(false)), "&CPage &P of &N");
            // Custom Footer opens the Footer dialog on its left section.
            keys(vcx, "alt-u");
            assert!(
                seen::last_frame()
                    .iter()
                    .any(|a| a.role == Role::Dialog && a.label == "Footer")
            );
            assert_eq!(current(), "Left section");
            vcx.simulate_input("Draft ");
            // A button writes its code at the caret.
            keys(vcx, "alt-d");
            assert_eq!(setup(&wb, vcx, |d| d.hf_now(true)), "&LDraft &D");
            assert!(of(Role::Button, "Format Text").disabled);
            // A picture goes in at the caret, and is formatted in a dialog
            // over this one.
            assert!(!of(Role::Button, "Insert Picture").disabled);
            assert!(of(Role::Button, "Format Picture").disabled);
            wb.update(vcx, |wb, cx| {
                let bytes = include_bytes!("../../../zcel_io/examples/data/dot.png");
                let dot = zcel_core::Picture::from_bytes(bytes.to_vec(), None).unwrap();
                let d = wb.print_ui.dialog.as_mut().unwrap();
                let slot = d.section_slot().unwrap();
                assert_eq!((slot.footer, slot.section), (true, 0));
                d.put_picture(slot, HeaderPicture::new(dot.into(), "dot".into()));
                // Another in its place adds no second code.
                let again = d.setup.header_footer.picture(slot).unwrap().clone();
                d.put_picture(slot, again);
                cx.notify();
            });
            vcx.run_until_parked();
            assert_eq!(setup(&wb, vcx, |d| d.hf_now(true)), "&LDraft &D&G");
            keys(vcx, "alt-o");
            assert_eq!(
                of(Role::TextInput, "Height").value.as_deref(),
                Some("0.25\"")
            );
            vcx.simulate_input("36 pt");
            keys(vcx, "enter");
            let height = |d: &PageSetupDialog| d.section_picture().map(|(_, p)| p.height);
            assert_eq!(setup(&wb, vcx, height), Some(36.));
            assert_eq!(current(), "Left section");
            // Escape leaves the footer as it was; Page Setup stays.
            keys(vcx, "escape");
            assert!(setup(&wb, vcx, |d| d.custom.is_none()));
            assert_eq!(setup(&wb, vcx, |d| d.hf_now(true)), "");
            assert!(setup(&wb, vcx, |d| d
                .setup
                .header_footer
                .pictures
                .is_empty()));
            // Again, with OK: the footer is kept and listed.
            keys(vcx, "alt-u");
            vcx.simulate_input("Mine");
            keys(vcx, "enter");
            assert!(setup(&wb, vcx, |d| d.custom.is_none()));
            assert_eq!(of(Role::ComboBox, "Footer").value.as_deref(), Some("Mine"));
            // A first page of its own gets a page in the Header dialog.
            keys(vcx, "alt-i alt-c");
            assert!(has(Role::Tab, "Header") && has(Role::Tab, "First Page Header"));
            keys(vcx, "escape");
            wb.update_in(vcx, |wb, window, cx| wb.apply_page_setup(window, cx));
            let applied = wb.read_with(vcx, |wb, _| wb.state.page_setup().clone());
            assert_eq!(applied.header_footer.odd_header, "&CPage &P of &N");
            assert_eq!(applied.header_footer.odd_footer, "&LMine");
            assert!(applied.header_footer.different_first);
        }

        #[gpui::test]
        fn the_sheet_page_has_excels_fields_boxes_and_combo_boxes(cx: &mut TestAppContext) {
            let (wb, vcx) = open(cx, Tab::Sheet);
            for (name, key) in [
                ("Print area", "Alt+A"),
                ("Rows to repeat at top", "Alt+R"),
                ("Columns to repeat at left", "Alt+C"),
            ] {
                assert_eq!(of(Role::TextInput, name).shortcut.as_deref(), Some(key));
            }
            for (name, key) in [
                ("Gridlines", "Alt+G"),
                ("Black and white", "Alt+B"),
                ("Draft quality", "Alt+Q"),
                ("Row and column headings", "Alt+L"),
            ] {
                assert_eq!(of(Role::CheckBox, name).shortcut.as_deref(), Some(key));
            }
            assert!(of(Role::ComboBox, "Comments and notes").disabled);
            let errors = of(Role::ComboBox, "Cell errors as");
            assert_eq!(errors.value.as_deref(), Some("displayed"));
            keys(vcx, "alt-e down alt-g alt-v");
            wb.update_in(vcx, |wb, window, cx| wb.apply_page_setup(window, cx));
            let applied = wb.read_with(vcx, |wb, _| wb.state.page_setup().clone());
            assert_eq!(applied.errors, PrintErrors::Blank);
            assert!(applied.gridlines);
            assert_eq!(applied.page_order, PageOrder::OverThenDown);
        }
    }
}
