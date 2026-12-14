//! Printing: the Page Setup dialog (paper, orientation, scaling, margins,
//! centring, headers and footers, print area, titles, gridlines and
//! headings, page order), the print area and page break commands, PDF
//! export, and handing pages to the system to print. The preview the
//! pages are looked at in is `preview.rs`.
//!
//! Printing writes the pages as a PDF and gives it to the system: on
//! macOS Preview opens it with its print dialog up; on Linux `lp` sends
//! it to the default printer (CUPS), or the desktop's viewer opens it
//! when there is no `lp`; on Windows the PDF viewer's print command runs.

use std::path::{Path, PathBuf};

use gpui::{
    Action, Context, Div, FocusHandle, KeyBinding, MenuItem, MouseButton, MouseDownEvent,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::print::{
    HeaderContext, Orientation, PageOrder, PageSetup, PrintErrors, absolute_range, cols_of,
    cols_range, join_sections, paper_size, parse_range, parse_ranges, rows_of, rows_range,
    split_sections,
};
use zcel_core::{SheetId, TextBuffer};

use super::document::Notice;
use super::text_input::{Surface, TextTarget};
use super::{CONTEXT, Cancel, Confirm, LINE_H, Workbook, colors, dialog, primary};
use crate::workbook::tokens;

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

const DIALOG_W: f32 = 600.;
const DIALOG_CONTEXT: &str = "PageSetup";
const FIELD_H: f32 = tokens::CONTROL_H;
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

    /// The field's name, as a screen reader reads it.
    fn label(self) -> &'static str {
        match self {
            Self::Scale => "Adjust to percent of normal size",
            Self::FitWide => "Fit to pages wide",
            Self::FitTall => "Fit to pages tall",
            Self::FirstPage => "First page number",
            Self::MarginTop => "Top margin",
            Self::MarginBottom => "Bottom margin",
            Self::MarginLeft => "Left margin",
            Self::MarginRight => "Right margin",
            Self::MarginHeader => "Header margin",
            Self::MarginFooter => "Footer margin",
            Self::HeaderLeft => "Left section of the header",
            Self::HeaderCenter => "Center section of the header",
            Self::HeaderRight => "Right section of the header",
            Self::FooterLeft => "Left section of the footer",
            Self::FooterCenter => "Center section of the footer",
            Self::FooterRight => "Right section of the footer",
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
                .map_or_else(String::new, |n| n.to_string()),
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
        }
    }

    pub(super) fn buffer(&mut self) -> &mut TextBuffer {
        &mut self.texts[self.field.index()]
    }

    pub(super) fn buffer_ref(&self) -> &TextBuffer {
        &self.texts[self.field.index()]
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
        s.print_area = match self.text(Field::PrintArea) {
            "" => Vec::new(),
            t => parse_ranges(t, own)
                .ok_or_else(|| format!("\u{201c}{t}\u{201d} is not a range on this sheet"))?,
        };
        s.title_rows = match self.text(Field::TitleRows) {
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
        s.title_cols = match self.text(Field::TitleCols) {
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
        Ok(s)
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
}

impl PrintUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            focus: cx.focus_handle(),
            preview: None,
            started: false,
            from_preview: false,
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.dialog.is_some() || self.preview.is_some()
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
                d.tab = page;
                d.field = page.fields()[0];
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
            self.export_to(PathBuf::from(path), false, window, cx);
        }
        if std::env::var_os("ZCEL_PRINT_PREVIEW").is_some_and(|v| v == "1") {
            self.open_preview(window, cx);
            // `ZCEL_PRINT_WHAT=workbook` (or `selection`) picks what prints.
            match std::env::var("ZCEL_PRINT_WHAT").as_deref() {
                Ok("workbook") => self.print_what(zcel_core::print::PrintWhat::Workbook, cx),
                Ok("selection") => {
                    let range = self.state.selection();
                    self.print_what(zcel_core::print::PrintWhat::Selection(range), cx);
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
                    self.open_pivot_fields(window, cx);
                }
            } else {
                self.open_task_pane(pane, window, cx);
            }
        }
        // `ZCEL_PAGE_BREAKS=1`: View > Page Breaks on.
        if std::env::var_os("ZCEL_PAGE_BREAKS").is_some_and(|v| v == "1") {
            self.page_breaks.shown = true;
            // This frame's grid is already built: draw again after it.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        // `ZCEL_NEW_WINDOW=1`: a second window on the book.
        if std::env::var_os("ZCEL_NEW_WINDOW").is_some_and(|v| v == "1") {
            self.open_sibling(cx);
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
        self.print_ui.dialog = Some(PageSetupDialog::new(
            sheet,
            self.state.book.sheet_name(sheet),
            self.state.page_setup().clone(),
        ));
        window.focus(&self.print_ui.focus, cx);
        cx.notify();
    }

    fn close_page_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.print_ui.dialog = None;
        if self.backstage_open() {
            window.focus(&self.backstage.focus, cx);
        } else {
            window.focus(&self.focus, cx);
        }
        cx.notify();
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
                self.apply(cx, |s| s.set_page_setup(setup));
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
        let stem = self.path.as_deref().and_then(Path::file_stem).map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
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
            let _ = this.update_in(cx, |wb, window, cx| wb.export_to(path, false, window, cx));
        })
        .detach();
    }

    /// Writes the pages to `path` off the UI thread, then with `print`
    /// hands them to the system to print: what the preview has chosen to
    /// print when it is open, else the sheet shown.
    pub(super) fn export_to(
        &mut self,
        path: PathBuf,
        print: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let book = self.state.book.clone();
        let sheet = self.state.sheet();
        let context = header_context(self, sheet);
        let what = self
            .print_ui
            .preview
            .as_ref()
            .map_or(zcel_core::print::PrintWhat::Sheet, |p| p.what);
        let name = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        self.notice = Some(Notice::info(if print {
            "Preparing the pages to print\u{2026}".to_owned()
        } else {
            format!("Exporting {name}\u{2026}")
        }));
        cx.notify();
        let write = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                let pages = zcel_io::export_job(&book, sheet, what, &context, &path);
                let printed = match (&pages, print) {
                    (Ok(n), true) if *n > 0 => Some(send_to_printer(&path)),
                    _ => None,
                };
                (pages, printed)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let (pages, printed) = write.await;
            let _ = this.update(cx, |wb, cx| {
                wb.notice = Some(match (pages, printed) {
                    (Ok(0), _) => Notice::warning("There is nothing on this sheet to print"),
                    (Ok(_), Some(Ok(how))) => Notice::info(how),
                    (Ok(_), Some(Err(e))) => Notice::error(format!("Couldn't print: {e}")),
                    (Ok(n), None) => Notice::info(format!(
                        "Exported {n} page{} to {name}.",
                        if n == 1 { "" } else { "s" }
                    )),
                    (Err(e), _) => Notice::error(format!("Couldn't export {name}: {e}")),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Print in the preview: the pages go to a PDF in the temporary
    /// folder, which the system prints.
    pub(super) fn print_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stem = self.path.as_deref().and_then(Path::file_stem).map_or_else(
            || "Untitled".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        let path = std::env::temp_dir().join(format!(
            "{stem} \u{2013} {} ({}).pdf",
            self.state.book.sheet_name(self.state.sheet()),
            std::process::id()
        ));
        self.export_to(path, true, window, cx);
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

    fn ps_row(label: &'static str) -> Div {
        div()
            .min_h(px(FIELD_H))
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .w(px(130.))
                    .flex_none()
                    .text_color(colors::fg3())
                    .child(label),
            )
    }

    /// A text field of the dialog, `width` pixels wide (or filling its
    /// row).
    fn ps_field(
        &self,
        field: Field,
        width: Option<f32>,
        d: &PageSetupDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let active = d.field == field && self.print_ui.focus.is_focused(window);
        let content = if active {
            self.text_view(Surface::Field(TextTarget::PageSetup), LINE_H, window, cx)
        } else {
            div()
                .whitespace_nowrap()
                .child(SharedString::from(d.texts[field.index()].text().to_owned()))
        };
        let el = div()
            .h(px(FIELD_H - 4.))
            .px_1()
            .flex()
            .items_center()
            .overflow_hidden()
            .bg(colors::bg1())
            .border_1()
            .border_color(if active {
                colors::stroke_focus()
            } else {
                colors::stroke_control()
            })
            .cursor_text()
            .child(content)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.print_ui.focus, cx);
                    let same = this
                        .print_ui
                        .dialog
                        .as_ref()
                        .is_some_and(|d| d.field == field);
                    if same {
                        this.text_mouse_down(
                            Surface::Field(TextTarget::PageSetup),
                            event,
                            window,
                            cx,
                        );
                    } else {
                        this.edit_page_setup(cx, |d| d.field = field);
                    }
                }),
            );
        let text = d.texts[field.index()].text();
        let el = dialog::field(
            el,
            field.label(),
            text,
            false,
            active,
            cx,
            move |this, _, cx| this.edit_page_setup(cx, |d| d.field = field),
        );
        match width {
            Some(w) => el.w(px(w)).flex_none(),
            None => el.flex_1(),
        }
    }

    fn page_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let orientation = dialog::group(
            "Orientation",
            [
                Self::ps_choice(
                    "Portrait",
                    Orientation::Portrait,
                    s.orientation,
                    cx,
                    |s, v| s.orientation = v,
                ),
                Self::ps_choice(
                    "Landscape",
                    Orientation::Landscape,
                    s.orientation,
                    cx,
                    |s, v| s.orientation = v,
                ),
            ],
        );
        // The controls are made in the order they are drawn, which is the
        // order Tab takes them in.
        let mut adjust_to = Self::ps_choice("Adjust to", false, s.fit_to_page, cx, |s, v| {
            s.fit_to_page = v
        });
        let scale = self.ps_field(Field::Scale, Some(56.), d, window, cx);
        let mut fit_to =
            Self::ps_choice("Fit to", true, s.fit_to_page, cx, |s, v| s.fit_to_page = v);
        dialog::join([&mut adjust_to, &mut fit_to]);
        let adjust = div()
            .flex()
            .items_center()
            .gap_2()
            .child(adjust_to)
            .child(scale)
            .child("% normal size");
        let fit = div()
            .flex()
            .items_center()
            .gap_2()
            .child(fit_to)
            .child(self.ps_field(Field::FitWide, Some(48.), d, window, cx))
            .child("page(s) wide by")
            .child(self.ps_field(Field::FitTall, Some(48.), d, window, cx))
            .child("tall");
        let mut papers: Vec<u32> = OFFERED_PAPERS.to_vec();
        if !papers.contains(&s.paper) {
            papers.push(s.paper);
        }
        let paper_choices: Vec<Stateful<Div>> = papers
            .into_iter()
            .map(|code| {
                let label =
                    paper_size(code).map_or_else(|| format!("Paper {code}"), |p| p.name.to_owned());
                Self::ps_choice(label, code, s.paper, cx, |s, v| s.paper = v)
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Self::ps_row("Orientation").child(orientation))
            .child(dialog::section("Scaling"))
            .child(adjust)
            .child(fit)
            .child(div().text_color(colors::fg3()).child(
                "Fit to: 0 for as many pages as it takes. Manual page breaks count only that way.",
            ))
            .child(dialog::section("Paper"))
            .child(dialog::group("Paper", paper_choices).flex_wrap())
            .child(
                Self::ps_row("First page number")
                    .child(self.ps_field(Field::FirstPage, Some(64.), d, window, cx))
                    .child(div().text_color(colors::fg3()).child("blank for 1")),
            )
    }

    fn margins_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let pair = |a: (&'static str, Field),
                    b: (&'static str, Field),
                    this: &Self,
                    cx: &mut Context<Self>| {
            div()
                .flex()
                .gap_4()
                .child(Self::ps_row(a.0).child(this.ps_field(a.1, Some(64.), d, window, cx)))
                .child(Self::ps_row(b.0).child(this.ps_field(b.1, Some(64.), d, window, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_color(colors::fg3()).child("In inches."))
            .child(pair(
                ("Top", Field::MarginTop),
                ("Bottom", Field::MarginBottom),
                self,
                cx,
            ))
            .child(pair(
                ("Left", Field::MarginLeft),
                ("Right", Field::MarginRight),
                self,
                cx,
            ))
            .child(pair(
                ("Header", Field::MarginHeader),
                ("Footer", Field::MarginFooter),
                self,
                cx,
            ))
            .child(dialog::section("Center on page"))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(Self::ps_check(
                        "Horizontally",
                        s.center_horizontally,
                        cx,
                        |s| s.center_horizontally ^= true,
                    ))
                    .child(Self::ps_check("Vertically", s.center_vertically, cx, |s| {
                        s.center_vertically ^= true
                    })),
            )
    }

    fn header_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let three = |fields: [Field; 3], this: &Self, cx: &mut Context<Self>| {
            div().flex().gap_2().children(
                fields
                    .into_iter()
                    .map(|f| this.ps_field(f, None, d, window, cx))
                    .collect::<Vec<_>>(),
            )
        };
        let labels = || {
            div().flex().gap_2().children(
                ["Left", "Center", "Right"]
                    .map(|l| div().flex_1().text_color(colors::fg3()).child(l)),
            )
        };
        // Which pages the fields edit, when the first or even pages have
        // their own.
        let h = &s.header_footer;
        let mut pages = vec![(
            if h.different_odd_even {
                "Odd pages"
            } else {
                "All pages"
            },
            HfPages::Odd,
        )];
        if h.different_first {
            pages.push(("First page", HfPages::First));
        }
        if h.different_odd_even {
            pages.push(("Even pages", HfPages::Even));
        }
        let differences = div()
            .flex()
            .gap_4()
            .child(dialog::checkbox(
                "Different first page",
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
            .child(dialog::checkbox(
                "Different odd and even pages",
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
            ));
        // Made in the order they are drawn, which is the order Tab takes
        // them in.
        let page_choices: Vec<Stateful<Div>> = pages
            .into_iter()
            .map(|(label, p)| {
                dialog::choice(label, d.hf_pages == p, cx, move |this, _, cx| {
                    this.edit_page_setup(cx, |d| d.edit_hf(p));
                })
            })
            .collect();
        let page_choices = dialog::group("Pages edited", page_choices);
        let header = three(
            [Field::HeaderLeft, Field::HeaderCenter, Field::HeaderRight],
            self,
            cx,
        );
        let footer = three(
            [Field::FooterLeft, Field::FooterCenter, Field::FooterRight],
            self,
            cx,
        );
        let codes: Vec<Stateful<Div>> = [
            ("Page", "&P"),
            ("Pages", "&N"),
            ("Date", "&D"),
            ("Time", "&T"),
            ("File", "&F"),
            ("Sheet", "&A"),
        ]
        .into_iter()
        .map(|(label, code)| {
            dialog::button(label, cx, move |this, window, cx| {
                window.focus(&this.print_ui.focus, cx);
                this.edit_page_setup(cx, |d| d.buffer().insert(code));
            })
        })
        .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(differences)
            .child(page_choices)
            .child(dialog::section("Header"))
            .child(labels())
            .child(header)
            .child(dialog::section("Footer"))
            .child(labels())
            .child(footer)
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().text_color(colors::fg3()).child("Insert"))
                    .children(codes),
            )
            .child(
                div()
                    .text_color(colors::fg3())
                    .child("&P is the page number, &N the number of pages, &A the sheet's name; &B and &I switch bold and italic."),
            )
            .child(
                div()
                    .mt_1()
                    .flex()
                    .gap_4()
                    .child(Self::ps_check(
                        "Scale with document",
                        s.header_footer.scale_with_doc,
                        cx,
                        |s| s.header_footer.scale_with_doc ^= true,
                    ))
                    .child(Self::ps_check(
                        "Align with page margins",
                        s.header_footer.align_with_margins,
                        cx,
                        |s| s.header_footer.align_with_margins ^= true,
                    )),
            )
    }

    fn sheet_tab(&self, d: &PageSetupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let s = &d.setup;
        let page = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(Self::ps_row("Print area").child(self.ps_field(
                Field::PrintArea,
                None,
                d,
                window,
                cx,
            )))
            .child(dialog::section("Print titles"))
            .child(Self::ps_row("Rows to repeat at top").child(self.ps_field(
                Field::TitleRows,
                Some(120.),
                d,
                window,
                cx,
            )))
            .child(
                Self::ps_row("Columns to repeat at left").child(self.ps_field(
                    Field::TitleCols,
                    Some(120.),
                    d,
                    window,
                    cx,
                )),
            )
            .child(dialog::section("Print"))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(Self::ps_check("Gridlines", s.gridlines, cx, |s| {
                        s.gridlines ^= true
                    }))
                    .child(Self::ps_check(
                        "Row and column headings",
                        s.headings,
                        cx,
                        |s| s.headings ^= true,
                    ))
                    .child(Self::ps_check(
                        "Black and white",
                        s.black_and_white,
                        cx,
                        |s| s.black_and_white ^= true,
                    ))
                    .child(Self::ps_check("Draft quality", s.draft, cx, |s| {
                        s.draft ^= true
                    })),
            );
        // Made after the controls above them, as Tab takes them.
        let errors = dialog::group(
            "Cell errors as",
            [
                ("displayed", PrintErrors::Displayed),
                ("<blank>", PrintErrors::Blank),
                ("--", PrintErrors::Dash),
                ("#N/A", PrintErrors::NotAvailable),
            ]
            .map(|(label, v)| Self::ps_choice(label, v, s.errors, cx, |s, v| s.errors = v)),
        );
        let order = dialog::group(
            "Page order",
            [
                Self::ps_choice(
                    "Down, then over",
                    PageOrder::DownThenOver,
                    s.page_order,
                    cx,
                    |s, v| s.page_order = v,
                ),
                Self::ps_choice(
                    "Over, then down",
                    PageOrder::OverThenDown,
                    s.page_order,
                    cx,
                    |s, v| s.page_order = v,
                ),
            ],
        );
        page.child(Self::ps_row("Cell errors as").child(errors))
            .child(Self::ps_row("Page order").child(order))
    }

    pub(super) fn render_page_setup(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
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
                dialog::choice(tab.label(), tab == d.tab, cx, move |this, _, cx| {
                    this.edit_page_setup(cx, |d| {
                        d.tab = tab;
                        d.field = tab.fields()[0];
                    });
                })
            })
            .collect();
        let body = match d.tab {
            Tab::Page => self.page_tab(d, window, cx),
            Tab::Margins => self.margins_tab(d, window, cx),
            Tab::HeaderFooter => self.header_tab(d, window, cx),
            Tab::Sheet => self.sheet_tab(d, window, cx),
        };
        let buttons = div()
            .mt_3()
            .flex()
            .justify_end()
            .gap_2()
            .when(!self.print_ui.from_preview, |row| {
                row.child(dialog::button("Print Preview", cx, |this, window, cx| {
                    this.apply_page_setup(window, cx);
                    if this.print_ui.dialog.is_none() {
                        this.open_preview(window, cx);
                    }
                }))
            })
            .child(dialog::default_button("OK", cx, Self::apply_page_setup))
            .child(dialog::button("Cancel", cx, Self::close_page_setup));
        let title = format!("Page Setup \u{2013} {}", d.sheet_name);
        let panel = self.text_keys(
            dialog::panel(title, DIALOG_W, self.bar_height() + 24., window, cx)
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.print_ui.focus)
                .child(dialog::group("Pages", tabs).mt_2())
                .child(div().mt_3().min_h(px(250.)).child(body))
                .children(d.error.clone().map(|e| {
                    div()
                        .mt_1()
                        .text_color(colors::danger_fg())
                        .child(SharedString::from(e))
                }))
                .child(buttons)
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    this.apply_page_setup(window, cx);
                }))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_page_setup(window, cx);
                })),
            TextTarget::PageSetup,
            cx,
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::backdrop(cx, Self::close_page_setup))
                .child(panel),
        )
    }
}

/// Hands the PDF at `path` to the system to print. Returns what the
/// status bar says happened.
fn send_to_printer(path: &Path) -> Result<String, String> {
    use std::process::Command;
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
        Ok("The pages are open in Preview, ready to print.".to_owned())
    } else if cfg!(target_os = "windows") {
        run(Command::new("powershell").args([
            "-NoProfile",
            "-Command",
            &format!(
                "Start-Process -FilePath '{}' -Verb Print",
                path.display().to_string().replace('\'', "''")
            ),
        ]))?;
        Ok("The pages went to the PDF viewer's Print command.".to_owned())
    } else {
        match run(Command::new("lp").arg(path)) {
            Ok(()) => Ok("The pages went to the default printer.".to_owned()),
            Err(_) => {
                run(Command::new("xdg-open").arg(path))?;
                Ok(
                    "There is no lp to print with; the pages are open in the PDF viewer."
                        .to_owned(),
                )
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
}
