//! The backstage's Print page (File > Print, Cmd/Ctrl+P), laid out as
//! Excel's: the settings in a column at the left and, at the right, the
//! sheet's pages as they will print, one at a time, drawn from the same
//! page layout the PDF is written from and in the same font files, with
//! buttons under them to step through. It was a view of its own before
//! the backstage (`backstage.rs`) was built, and is a page of it now.
//!
//! What prints is a choice of the settings: the sheet shown, the whole
//! workbook (every visible sheet, pages numbered straight on) or the
//! selection. The orientation, paper, margins and scaling are the page
//! setup's, changed here by name ([`MarginPreset`], [`Scaling`]) or in
//! Page Setup. Pagination happens when the page is shown or the setup or
//! the choice changes; a page is laid out when it is shown, so a sheet of
//! many pages opens quickly.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use gpui::accesskit::Role;
use gpui::{
    App, Bounds, ContentMask, Context, Div, FontStyle, FontWeight, Hsla, Pixels, SharedString,
    Stateful, Window, canvas, div, fill, point, prelude::*, px, size,
};
use zcel_core::print::{
    Dash, HeaderContext, Item, JobPart, Margins, Orientation, PageLayout, PageSetup, PrintWhat,
    job_page, job_pages, layout_page, paper_size, part_context, print_job,
};
use zcel_core::{Color, SheetId};
use zcel_io::FontBook;

use super::a11y_shell::{Access, Press};
use super::chrome::icon;
use super::controls::{self, Button};
use super::dialog::Extra;
use super::dialog_keys::Kind;
use super::{PageDown, PageUp, Workbook, colors, dialog, styling, widgets};
use crate::workbook::tokens::{self, TokenStyle};

/// Room round the page.
const GUTTER: f32 = 20.;
/// Width of the settings column, and of a setting in it
/// (`docs/design.md`, 3.15).
const SETTINGS_W: f32 = 320.;
const SETTING_W: f32 = 229.;
/// Where the settings start, from the page's left edge.
const SETTINGS_X: f32 = 45.;
/// The Print button, and the Copies and Pages spin boxes.
const PRINT_BUTTON: (f32, f32) = (82., 86.);
const SPIN_W: f32 = 67.;
/// The preview's room: from the line beside the settings, to the
/// window's right edge and to its bottom, where the page buttons are.
const PREVIEW_LEFT: f32 = 31.;
const PREVIEW_RIGHT: f32 = 31.;
const PAGES_BAR_H: f32 = 36.;
/// Size of the headings of the settings.
const HEADING_SIZE: f32 = 15.;

/// The preview, open on a sheet.
pub(super) struct Preview {
    sheet: SheetId,
    /// What prints: the sheet, the selection or the workbook.
    pub(super) what: PrintWhat,
    parts: Vec<JobPart>,
    context: HeaderContext,
    page: usize,
    /// The page shown, laid out.
    laid: Option<(usize, Rc<PageLayout>)>,
    shapes: super::shapes::PageShapes,
}

impl Preview {
    fn pages(&self) -> usize {
        job_pages(&self.parts)
    }
}

/// Families already handed to the window's text system.
fn loaded_families() -> &'static Mutex<HashSet<String>> {
    static LOADED: std::sync::OnceLock<Mutex<HashSet<String>>> = std::sync::OnceLock::new();
    LOADED.get_or_init(Default::default)
}

/// The family the window draws `font` in: the face the page was measured
/// in, loaded into the text system the first time it is needed.
fn gpui_font(font: &zcel_core::print::Font, cx: &App) -> gpui::Font {
    let family = match FontBook::system().face_for(font) {
        Some((family, data)) => {
            let mut loaded = loaded_families().lock().unwrap_or_else(|e| e.into_inner());
            if loaded.insert(family.clone()) {
                let _ = cx
                    .text_system()
                    .add_fonts(vec![std::borrow::Cow::Owned(data.to_vec())]);
            }
            family
        }
        None => font.family.clone(),
    };
    gpui::Font {
        family: family.into(),
        features: Default::default(),
        fallbacks: None,
        weight: if font.bold {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        style: if font.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
    }
}

fn hsla(rgb: u32) -> Hsla {
    styling::color(Color::rgb(rgb)).into()
}

/// A set of margins the Print page offers by name, as Excel's does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MarginPreset {
    Normal,
    Wide,
    Narrow,
}

impl MarginPreset {
    const ALL: [MarginPreset; 3] = [Self::Normal, Self::Wide, Self::Narrow];

    fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal Margins",
            Self::Wide => "Wide Margins",
            Self::Narrow => "Narrow Margins",
        }
    }

    /// The margins of the preset, in inches: Excel's.
    pub(super) fn margins(self) -> Margins {
        let (side, edge, band) = match self {
            Self::Normal => (0.7, 0.75, 0.3),
            Self::Wide => (1., 1., 0.5),
            Self::Narrow => (0.25, 0.75, 0.3),
        };
        Margins {
            left: side,
            right: side,
            top: edge,
            bottom: edge,
            header: band,
            footer: band,
        }
    }

    /// The preset `margins` are, if they are one.
    pub(super) fn of(margins: &Margins) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.margins() == *margins)
    }
}

/// How the sheet is scaled to its pages, as the Print page offers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scaling {
    /// At its actual size.
    None,
    /// Shrunk to one page.
    Sheet,
    /// Shrunk to one page wide.
    Columns,
    /// Shrunk to one page high.
    Rows,
    /// Anything else Page Setup can say: a percentage, or other numbers
    /// of pages.
    Custom,
}

impl Scaling {
    const ALL: [Scaling; 5] = [
        Self::None,
        Self::Sheet,
        Self::Columns,
        Self::Rows,
        Self::Custom,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::None => "No Scaling",
            Self::Sheet => "Fit Sheet on One Page",
            Self::Columns => "Fit All Columns on One Page",
            Self::Rows => "Fit All Rows on One Page",
            Self::Custom => "Custom Scaling",
        }
    }

    /// How `setup` scales.
    pub(super) fn of(setup: &PageSetup) -> Self {
        match (setup.fit_to_page, setup.fit_width, setup.fit_height) {
            (false, _, _) if setup.scale == 100 => Self::None,
            (true, 1, 1) => Self::Sheet,
            (true, 1, 0) => Self::Columns,
            (true, 0, 1) => Self::Rows,
            _ => Self::Custom,
        }
    }

    /// Makes `setup` scale so. Custom is set in Page Setup, not here.
    pub(super) fn apply(self, setup: &mut PageSetup) {
        let (fit, width, height) = match self {
            Self::None => {
                setup.fit_to_page = false;
                setup.scale = 100;
                return;
            }
            Self::Sheet => (true, 1, 1),
            Self::Columns => (true, 1, 0),
            Self::Rows => (true, 0, 1),
            Self::Custom => return,
        };
        setup.fit_to_page = fit;
        setup.fit_width = width;
        setup.fit_height = height;
    }
}

impl Workbook {
    /// File > Print (Cmd/Ctrl+P): the backstage's Print page.
    pub(super) fn open_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.backstage_press(super::backstage::Item::Print, window, cx);
    }

    /// Makes the Print page ready: the pages of the sheet shown. A sheet
    /// with nothing to print has none, and the page says so.
    pub(super) fn enter_print_page(&mut self) {
        let sheet = self.state.sheet();
        let what = PrintWhat::Sheet;
        self.print_ui.preview = Some(Preview {
            sheet,
            what,
            context: super::print::header_context(self, sheet),
            parts: print_job(&self.state.book, sheet, what),
            page: 0,
            laid: None,
            shapes: Default::default(),
        });
    }

    /// Drops what the Print page held.
    pub(super) fn leave_print_page(&mut self) {
        self.print_ui.preview = None;
    }

    /// Paginates the preview again after the setup changed.
    pub(super) fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &mut self.print_ui.preview else {
            return;
        };
        p.parts = print_job(&self.state.book, p.sheet, p.what);
        p.page = p.page.min(p.pages().saturating_sub(1));
        p.laid = None;
        cx.notify();
    }

    /// The page's choice of what prints.
    pub(super) fn print_what(&mut self, what: PrintWhat, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.print_ui.preview {
            p.what = what;
            p.page = 0;
        }
        self.refresh_preview(cx);
    }

    fn turn_page(&mut self, to: impl FnOnce(usize, usize) -> usize, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.print_ui.preview {
            let last = p.pages().saturating_sub(1);
            p.page = to(p.page, last).min(last);
            cx.notify();
        }
    }

    /// Changes how the sheet shown prints, from a control of the page,
    /// and lays the pages out again.
    pub(super) fn set_print_setup(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut PageSetup),
    ) {
        let mut setup = self.state.page_setup().clone();
        f(&mut setup);
        self.apply(cx, |s| s.set_page_setup(setup));
        self.refresh_preview(cx);
    }

    /// The page shown, laid out once.
    fn shown_page(&mut self) -> Option<Rc<PageLayout>> {
        let p = self.print_ui.preview.as_mut()?;
        if let Some((page, laid)) = &p.laid
            && *page == p.page
        {
            return Some(laid.clone());
        }
        let (part, index) = job_page(&p.parts, p.page)?;
        let context = part_context(&self.state.book, &p.parts, part, &p.context);
        let laid = Rc::new(layout_page(
            &self.state.book,
            part.sheet,
            &part.setup,
            &part.pagination,
            index,
            FontBook::system(),
            &context,
        ));
        p.laid = Some((p.page, laid.clone()));
        Some(laid)
    }

    /// Page Up and Page Down turn the pages while the Print page is
    /// shown; on another page they are not the view's.
    pub(super) fn print_page_keys(
        &self,
        surface: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        surface
            .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                this.turn_page(|at, _| at.saturating_sub(1), cx);
            }))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                this.turn_page(|at, _| at + 1, cx);
            }))
    }

    /// The settings column of the Print page, as Excel's has it: Print
    /// and Copies, Printer, then Settings. What zcel has not (copies, a
    /// choice of printer, a range of pages, collation) is shown disabled:
    /// printing hands the pages to the system, whose dialog has them.
    fn print_settings(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let setup = self.state.page_setup().clone();
        let what = self
            .print_ui
            .preview
            .as_ref()
            .map_or(PrintWhat::Sheet, |p| p.what);
        let has_pages = self
            .print_ui
            .preview
            .as_ref()
            .is_some_and(|p| p.pages() > 0);
        let print = if has_pages {
            dialog::default_button("&Print", cx, |this, window, cx| {
                this.print_pages(window, cx);
                this.close_backstage(window, cx);
            })
        } else {
            dialog::disabled_button("&Print")
        }
        .w(px(PRINT_BUTTON.0))
        .h(px(PRINT_BUTTON.1));
        let copies = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_8))
            .child(dialog::label("&Copies:"))
            .child(widgets::disabled_spin("Copies", "1", SPIN_W));
        let section = |text: &'static str| {
            div()
                .mt(px(tokens::SPACE_16))
                .mb(px(tokens::SPACE_6))
                .text_size(px(HEADING_SIZE))
                .line_height(px(tokens::TYPE_SHEET.line))
                .semibold()
                .child(text)
        };
        let selection = self.state.selection();
        let whats = [
            ("Print Active Sheets", PrintWhat::Sheet),
            ("Print Entire Workbook", PrintWhat::Workbook),
            ("Print Selection", PrintWhat::Selection(selection)),
        ];
        let what_at = whats
            .iter()
            .position(|(_, w)| std::mem::discriminant(w) == std::mem::discriminant(&what));
        let what_labels: Vec<SharedString> = whats.iter().map(|(l, _)| (*l).into()).collect();
        let what_combo = widgets::combo(
            "Print What",
            &what_labels,
            what_at,
            &[],
            SETTING_W,
            cx,
            move |this, i, _, cx| {
                if let Some((_, what)) = whats.get(i) {
                    this.print_what(*what, cx);
                }
            },
        );
        let pages = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_6))
            .text_color(colors::fg_disabled())
            .child("Pages:")
            .child(widgets::disabled_spin("Pages from", "", SPIN_W))
            .child("to")
            .child(widgets::disabled_spin("Pages to", "", SPIN_W));
        let collated = widgets::disabled_combo("Collated", "Collated", SETTING_W);
        let orientations = [Orientation::Portrait, Orientation::Landscape];
        let orientation = widgets::combo(
            "Orientation",
            &[
                "Portrait Orientation".into(),
                "Landscape Orientation".into(),
            ],
            orientations.iter().position(|o| *o == setup.orientation),
            &[],
            SETTING_W,
            cx,
            move |this, i, _, cx| {
                if let Some(to) = orientations.get(i).copied() {
                    this.set_print_setup(cx, |s| s.orientation = to);
                }
            },
        );
        let mut papers: Vec<u32> = super::print::OFFERED_PAPERS.to_vec();
        if !papers.contains(&setup.paper) {
            papers.push(setup.paper);
        }
        let paper_labels: Vec<SharedString> = papers
            .iter()
            .map(|code| paper_size(*code).map_or("Custom paper", |p| p.name).into())
            .collect();
        let paper = {
            let papers = papers.clone();
            widgets::combo(
                "Paper size",
                &paper_labels,
                papers.iter().position(|p| *p == setup.paper),
                &[],
                SETTING_W,
                cx,
                move |this, i, _, cx| {
                    if let Some(code) = papers.get(i).copied() {
                        this.set_print_setup(cx, |s| s.paper = code);
                    }
                },
            )
        };
        let preset = MarginPreset::of(&setup.margins);
        let mut margin_labels: Vec<SharedString> =
            MarginPreset::ALL.iter().map(|p| p.label().into()).collect();
        margin_labels.push("Custom Margins\u{2026}".into());
        let margins = widgets::combo(
            "Margins",
            &margin_labels,
            Some(preset.map_or(MarginPreset::ALL.len(), |p| {
                MarginPreset::ALL.iter().position(|q| *q == p).unwrap_or(0)
            })),
            &[],
            SETTING_W,
            cx,
            |this, i, window, cx| match MarginPreset::ALL.get(i).copied() {
                Some(preset) => this.set_print_setup(cx, |s| s.margins = preset.margins()),
                // Custom margins are typed in Page Setup.
                None => window.dispatch_action(
                    Box::new(super::print::PageSetupOn {
                        page: super::print::Tab::Margins,
                    }),
                    cx,
                ),
            },
        );
        let scaling_now = Scaling::of(&setup);
        let scaling_labels: Vec<SharedString> = Scaling::ALL
            .iter()
            .map(|s| match s {
                Scaling::Custom => "Custom Scaling\u{2026}".into(),
                s => s.label().into(),
            })
            .collect();
        let scaling = widgets::combo(
            "Scaling",
            &scaling_labels,
            Scaling::ALL.iter().position(|s| *s == scaling_now),
            &[],
            SETTING_W,
            cx,
            |this, i, window, cx| match Scaling::ALL.get(i).copied() {
                Some(Scaling::Custom) | None => this.open_page_setup(window, cx),
                Some(to) => this.set_print_setup(cx, |s| to.apply(s)),
            },
        );
        let page_setup = dialog::button("Page Setup\u{2026}", cx, |this, window, cx| {
            this.open_page_setup(window, cx);
        });
        let row = |el: Stateful<Div>| div().mb(px(tokens::SPACE_6)).flex().child(el);
        Access::new(Role::Group, "Print settings")
            .apply(div().id("print-settings"))
            .w(px(SETTINGS_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .overflow_y_scroll()
            .pl(px(SETTINGS_X))
            .pt(px(super::backstage::PAGE_TOP))
            .pb(px(tokens::SPACE_24))
            .border_r_1()
            .border_color(colors::stroke2())
            .child(
                Access::new(Role::Heading, "Print")
                    .apply(div().id("backstage-title"))
                    .ml(px(super::backstage::PAGE_X - SETTINGS_X))
                    .h(px(super::backstage::TITLE_H))
                    .flex()
                    .flex_none()
                    .items_center()
                    .type_style(tokens::TYPE_TITLE)
                    .child("Print"),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(tokens::SPACE_16))
                    .child(print)
                    .child(copies),
            )
            .child(section("Printer"))
            .child(row(widgets::disabled_combo(
                "Printer",
                "Chosen in the system's Print dialog",
                SETTING_W,
            )))
            .child(section("Settings"))
            .child(row(what_combo))
            .child(div().mb(px(tokens::SPACE_6)).child(pages))
            .child(row(collated))
            .child(row(orientation))
            .child(row(paper))
            .child(row(margins))
            .child(row(scaling))
            .child(div().mt(px(tokens::SPACE_6)).flex().child(page_setup))
    }

    /// The Print page: the settings at the left and the page they make
    /// at the right, with the pages to step through under it.
    pub(super) fn print_page(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Div {
        // Another sheet shown (a command of the search box): its pages.
        if self
            .print_ui
            .preview
            .as_ref()
            .is_some_and(|p| p.sheet != self.state.sheet())
        {
            self.enter_print_page();
        }
        let settings = self.print_settings(cx);
        let page = self.shown_page();
        let Some(page) = page else {
            return div().size_full().flex().child(settings).child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(colors::fg3())
                    .child("There is nothing on this sheet to print."),
            );
        };
        // The pictures on the page, as images GPUI can paint.
        let mut pictures: Vec<(Arc<zcel_core::Picture>, Arc<gpui::Image>)> = Vec::new();
        for item in &page.items {
            if let Item::Image { picture, .. } = item
                && !pictures.iter().any(|(p, _)| Arc::ptr_eq(p, picture))
                && let Some(image) = self.drawings.image(picture)
            {
                pictures.push((picture.clone(), image));
            }
        }
        let (number, count, paper) = match self.print_ui.preview.as_ref() {
            Some(p) => (
                p.page + 1,
                p.pages(),
                job_page(&p.parts, p.page)
                    .map_or((612., 792.), |(part, _)| part.setup.paper_points()),
            ),
            None => (1, 1, (612., 792.)),
        };
        let fonts: Vec<(zcel_core::print::Font, gpui::Font)> = {
            let mut seen: Vec<zcel_core::print::Font> = Vec::new();
            for item in &page.items {
                if let Item::Text { font, .. } | Item::Turned { font, .. } = item
                    && !seen.iter().any(|f| {
                        f.family == font.family && f.bold == font.bold && f.italic == font.italic
                    })
                {
                    seen.push(font.clone());
                }
            }
            seen.into_iter()
                .map(|f| {
                    let g = gpui_font(&f, cx);
                    (f, g)
                })
                .collect()
        };
        let turn = |name: &'static str,
                    glyph: &str,
                    enabled: bool,
                    by: i32,
                    cx: &mut Context<Self>| {
            let press: Press = Rc::new(move |this, _, cx| {
                this.turn_page(
                    |at, _| if by < 0 { at.saturating_sub(1) } else { at + 1 },
                    cx,
                );
            });
            let id = gpui::ElementId::from(name);
            let el = if enabled {
                let (focused, stop_id) =
                    dialog::stop_with(&id, Kind::Button, false, press.clone(), Extra::default());
                let el = Access::new(Role::Button, name)
                    .current(focused)
                    .apply(div().id(id));
                controls::button(
                    dialog::pressed(el, &stop_id, cx, press),
                    Button::Subtle { on: false },
                    focused,
                    false,
                )
            } else {
                let el = Access::new(Role::Button, name)
                    .disabled(true)
                    .apply(div().id(id));
                controls::button(el, Button::Subtle { on: false }, false, true)
            };
            let color = if enabled {
                colors::fg2()
            } else {
                colors::fg_disabled()
            };
            el.child(icon(glyph, 12., color))
        };
        let previous = turn("Previous Page", "chevron_left", number > 1, -1, cx);
        let next = turn("Next Page", "chevron_right", number < count, 1, cx);
        let pages = div()
            .h(px(PAGES_BAR_H))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_4))
            .child(previous)
            .child(
                Access::new(Role::Label, format!("Page {number} of {count}"))
                    .apply(div().id("print-page-number"))
                    .min_w(px(70.))
                    .flex()
                    .justify_center()
                    .child(SharedString::from(format!("{number}  of {count}"))),
            )
            .child(next);
        let shapes = self.print_ui.preview.as_ref();
        let shapes = shapes.map(|p| p.shapes.clone()).unwrap_or_default();
        let sheet_area = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                paint_page(&page, &fonts, &pictures, &shapes, paper, bounds, window, cx);
            },
        )
        .size_full();
        let preview = Access::new(Role::Group, "Print Preview")
            .apply(div().id("print-preview"))
            .flex_1()
            .min_w_0()
            .h_full()
            .pl(px(PREVIEW_LEFT))
            .pr(px(PREVIEW_RIGHT))
            .pt(px(super::backstage::PAGE_TOP + super::backstage::TITLE_H))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .relative()
                    .bg(colors::bg1())
                    .child(sheet_area),
            )
            .child(pages);
        div().size_full().flex().child(settings).child(preview)
    }
}

/// Paints `page` centred in `bounds`, as large as fits.
#[allow(clippy::too_many_arguments)]
fn paint_page(
    page: &PageLayout,
    fonts: &[(zcel_core::print::Font, gpui::Font)],
    pictures: &[(Arc<zcel_core::Picture>, Arc<gpui::Image>)],
    shapes: &super::shapes::PageShapes,
    paper: (f32, f32),
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (pw, ph) = (paper.0.max(1.), paper.1.max(1.));
    let room_w = f32::from(bounds.size.width) - 2. * GUTTER;
    let room_h = f32::from(bounds.size.height) - 2. * GUTTER;
    let k = (room_w / pw).min(room_h / ph).max(0.05);
    let left = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - pw * k) / 2.;
    let top = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - ph * k) / 2.;
    let at = |x: f32, y: f32| point(px(left + x * k), px(top + y * k));
    let sheet = Bounds::new(at(0., 0.), size(px(pw * k), px(ph * k)));
    let edge = Bounds::new(
        at(0., 0.) - point(px(1.), px(1.)),
        size(px(pw * k + 2.), px(ph * k + 2.)),
    );
    window.paint_quad(fill(edge, colors::stroke1()));
    window.paint_quad(fill(sheet, colors::paper()));
    let shown: Vec<_> = page
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Drawn { marks, .. } => Some(marks),
            _ => None,
        })
        .collect();
    shapes.keep(&shown, window, cx);
    // A line at least a device pixel thick.
    let thin = 1. / window.scale_factor();
    window.with_content_mask(Some(ContentMask { bounds: sheet }), |window| {
        for item in &page.items {
            match item {
                Item::Fill { rect, color } => {
                    let b = Bounds::new(at(rect.x, rect.y), size(px(rect.w * k), px(rect.h * k)));
                    window.paint_quad(fill(b, hsla(*color)));
                }
                Item::Shape {
                    points,
                    closed,
                    fill: inside,
                    stroke,
                    clip,
                } => {
                    let mask =
                        Bounds::new(at(clip.x, clip.y), size(px(clip.w * k), px(clip.h * k)));
                    let trace = |mut path: gpui::PathBuilder| {
                        for (i, (x, y)) in points.iter().enumerate() {
                            if i == 0 {
                                path.move_to(at(*x, *y));
                            } else {
                                path.line_to(at(*x, *y));
                            }
                        }
                        if *closed {
                            path.close();
                        }
                        path.build().ok()
                    };
                    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                        if let Some(color) = inside.filter(|_| *closed)
                            && let Some(path) = trace(gpui::PathBuilder::fill())
                        {
                            window.paint_path(path, hsla(color));
                        }
                        if let Some((color, width)) = stroke
                            && let Some(path) =
                                trace(gpui::PathBuilder::stroke(px((width * k).max(thin))))
                        {
                            window.paint_path(path, hsla(*color));
                        }
                    });
                }
                Item::Image {
                    rect,
                    picture,
                    clip,
                } => {
                    let Some(data) = pictures
                        .iter()
                        .find(|(p, _)| Arc::ptr_eq(p, picture))
                        .and_then(|(_, image)| image.clone().use_render_image(window, cx))
                    else {
                        continue;
                    };
                    let mask =
                        Bounds::new(at(clip.x, clip.y), size(px(clip.w * k), px(clip.h * k)));
                    let b = Bounds::new(at(rect.x, rect.y), size(px(rect.w * k), px(rect.h * k)));
                    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                        let _ = window.paint_image(b, b, gpui::Corners::default(), data, 0, false);
                    });
                }
                Item::Drawn {
                    marks,
                    origin,
                    scale,
                    clip,
                } => {
                    let pixels = scale * k * window.scale_factor();
                    let Some((image, rect)) = shapes.image(marks, pixels, window, cx) else {
                        continue;
                    };
                    let [x, y, w, h] = rect.map(|v| v as f32 * scale);
                    let b = Bounds::new(at(origin.0 + x, origin.1 + y), size(px(w * k), px(h * k)));
                    let mask =
                        Bounds::new(at(clip.x, clip.y), size(px(clip.w * k), px(clip.h * k)));
                    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                        let _ = window.paint_image(b, b, gpui::Corners::default(), image, 0, false);
                    });
                }
                Item::Line {
                    from,
                    to,
                    width,
                    color,
                    dash,
                } => {
                    let w = (width * k).max(thin);
                    let horizontal = (from.1 - to.1).abs() < 0.01;
                    let vertical = (from.0 - to.0).abs() < 0.01;
                    if !horizontal && !vertical {
                        // Diagonal borders are left to the PDF.
                        continue;
                    }
                    let (start, end) = if horizontal {
                        (from.0.min(to.0), from.0.max(to.0))
                    } else {
                        (from.1.min(to.1), from.1.max(to.1))
                    };
                    let pattern = dash.pattern(*width);
                    let mut pieces: Vec<(f32, f32)> = Vec::new();
                    if *dash == Dash::Solid || pattern.is_empty() {
                        pieces.push((start, end));
                    } else {
                        let mut pos = start;
                        let mut i = 0;
                        while pos < end {
                            let len = pattern[i % pattern.len()];
                            if i % 2 == 0 {
                                pieces.push((pos, (pos + len).min(end)));
                            }
                            pos += len;
                            i += 1;
                        }
                    }
                    for (a, b) in pieces {
                        let quad = if horizontal {
                            Bounds::new(
                                point(px(left + a * k), px(top + from.1 * k - w / 2.)),
                                size(px((b - a) * k), px(w)),
                            )
                        } else {
                            Bounds::new(
                                point(px(left + from.0 * k - w / 2.), px(top + a * k)),
                                size(px(w), px((b - a) * k)),
                            )
                        };
                        window.paint_quad(fill(quad, hsla(*color)));
                    }
                }
                Item::Text {
                    x,
                    baseline,
                    text,
                    font,
                    color,
                    clip,
                } => {
                    if text.is_empty() || font.size * k < 1. {
                        continue;
                    }
                    let gfont = fonts
                        .iter()
                        .find(|(f, _)| {
                            f.family == font.family
                                && f.bold == font.bold
                                && f.italic == font.italic
                        })
                        .map_or_else(|| gpui::font(font.family.clone()), |(_, g)| g.clone());
                    let run = gpui::TextRun {
                        len: text.len(),
                        font: gfont,
                        color: hsla(*color),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(
                        SharedString::from(text.clone()),
                        px(font.size * k),
                        &[run],
                        None,
                    );
                    let height = line.ascent + line.descent;
                    let origin = point(px(left + x * k), px(top + baseline * k) - line.ascent);
                    let mask =
                        clip.map(|c| Bounds::new(at(c.x, c.y), size(px(c.w * k), px(c.h * k))));
                    window.with_content_mask(mask.map(|bounds| ContentMask { bounds }), |window| {
                        let _ = line.paint(origin, height, gpui::TextAlign::Left, None, window, cx);
                    });
                }
                // GPUI 0.2 sets text level only (it can turn paths and
                // pictures, not glyphs), so turned text is drawn level,
                // centred where it lies turned; the PDF turns it.
                Item::Turned {
                    text,
                    font,
                    color,
                    clip,
                    bounds,
                    ..
                } => {
                    if text.is_empty() || font.size * k < 1. {
                        continue;
                    }
                    let gfont = fonts
                        .iter()
                        .find(|(f, _)| {
                            f.family == font.family
                                && f.bold == font.bold
                                && f.italic == font.italic
                        })
                        .map_or_else(|| gpui::font(font.family.clone()), |(_, g)| g.clone());
                    let run = gpui::TextRun {
                        len: text.len(),
                        font: gfont,
                        color: hsla(*color),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = window.text_system().shape_line(
                        SharedString::from(text.clone()),
                        px(font.size * k),
                        &[run],
                        None,
                    );
                    let height = line.ascent + line.descent;
                    let centre = at(bounds.x + bounds.w / 2., bounds.y + bounds.h / 2.);
                    let origin = point(centre.x - line.width / 2., centre.y - height / 2.);
                    let mask =
                        Bounds::new(at(clip.x, clip.y), size(px(clip.w * k), px(clip.h * k)));
                    window.with_content_mask(Some(ContentMask { bounds: mask }), |window| {
                        let _ = line.paint(origin, height, gpui::TextAlign::Left, None, window, cx);
                    });
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_margin_presets_are_excels() {
        // Normal is the margins a new sheet has.
        assert_eq!(MarginPreset::Normal.margins(), Margins::default());
        assert_eq!(
            MarginPreset::of(&Margins::default()),
            Some(MarginPreset::Normal)
        );
        let wide = MarginPreset::Wide.margins();
        assert_eq!(
            (
                wide.left,
                wide.right,
                wide.top,
                wide.bottom,
                wide.header,
                wide.footer
            ),
            (1., 1., 1., 1., 0.5, 0.5)
        );
        let narrow = MarginPreset::Narrow.margins();
        assert_eq!((narrow.left, narrow.top, narrow.header), (0.25, 0.75, 0.3));
        for preset in MarginPreset::ALL {
            assert_eq!(MarginPreset::of(&preset.margins()), Some(preset));
        }
        // Anything else is custom.
        let custom = Margins {
            left: 2.,
            ..Margins::default()
        };
        assert_eq!(MarginPreset::of(&custom), None);
    }

    #[test]
    fn scaling_reads_and_sets_the_page_setup() {
        let mut setup = PageSetup::default();
        assert_eq!(Scaling::of(&setup), Scaling::None);
        for scaling in [
            Scaling::Sheet,
            Scaling::Columns,
            Scaling::Rows,
            Scaling::None,
        ] {
            scaling.apply(&mut setup);
            assert_eq!(Scaling::of(&setup), scaling);
        }
        Scaling::Columns.apply(&mut setup);
        assert_eq!(
            (setup.fit_to_page, setup.fit_width, setup.fit_height),
            (true, 1, 0)
        );
        // A percentage, or other numbers of pages, is custom and is left
        // to Page Setup.
        let mut percent = PageSetup {
            scale: 80,
            ..PageSetup::default()
        };
        assert_eq!(Scaling::of(&percent), Scaling::Custom);
        Scaling::Custom.apply(&mut percent);
        assert_eq!(percent.scale, 80);
        let pages = PageSetup {
            fit_to_page: true,
            fit_width: 2,
            fit_height: 3,
            ..PageSetup::default()
        };
        assert_eq!(Scaling::of(&pages), Scaling::Custom);
        // No Scaling puts the sheet back at its size.
        Scaling::None.apply(&mut percent);
        assert_eq!((percent.fit_to_page, percent.scale), (false, 100));
    }
}
