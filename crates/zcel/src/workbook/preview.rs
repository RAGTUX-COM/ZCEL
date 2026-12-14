//! Print preview (File > Print…, Cmd/Ctrl+P): the sheet's pages as they
//! will print, one at a time, drawn from the same page layout the PDF is
//! written from and in the same font files, with buttons to step through
//! them, change the page setup, export a PDF and print.
//!
//! What prints is a choice in the toolbar: the sheet shown, the selection
//! on it, or the whole workbook (every visible sheet, pages numbered
//! straight on). Pagination happens when the preview opens or the setup
//! or the choice changes; a page is laid out when it is shown, so a sheet
//! of many pages opens quickly.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use gpui::{
    App, Bounds, ContentMask, Context, Div, FontStyle, FontWeight, Hsla, Pixels, SharedString,
    Stateful, Window, canvas, div, fill, point, prelude::*, px, size,
};
use zcel_core::print::{
    Dash, HeaderContext, Item, JobPart, PageLayout, PrintWhat, job_page, job_pages, layout_page,
    part_context, print_job,
};
use zcel_core::{Color, SheetId};
use zcel_io::FontBook;

use super::print::ExportPdf;
use super::{
    Cancel, End, Home, MoveDown, MoveLeft, MoveRight, MoveUp, PageDown, PageUp, Workbook, colors,
    dialog, styling,
};
use crate::workbook::tokens::TokenStyle;

const PREVIEW_CONTEXT: &str = "PrintPreview";
const TOOLBAR_H: f32 = 40.;
/// Room round the page.
const GUTTER: f32 = 20.;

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

impl Workbook {
    /// File > Print…: opens the preview on the sheet shown.
    pub(super) fn open_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.commit() {
            cx.notify();
            return;
        }
        let sheet = self.state.sheet();
        let what = PrintWhat::Sheet;
        let parts = print_job(&self.state.book, sheet, what);
        if parts.is_empty() {
            self.notice = Some(super::document::Notice::warning(
                "There is nothing on this sheet to print",
            ));
            cx.notify();
            return;
        }
        self.print_ui.preview = Some(Preview {
            sheet,
            what,
            context: super::print::header_context(self, sheet),
            parts,
            page: 0,
            laid: None,
        });
        window.focus(&self.print_ui.preview_focus, cx);
        cx.notify();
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

    /// The toolbar's choice of what prints.
    pub(super) fn print_what(&mut self, what: PrintWhat, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.print_ui.preview {
            p.what = what;
            p.page = 0;
        }
        self.refresh_preview(cx);
    }

    fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.print_ui.preview = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn turn_page(&mut self, to: impl FnOnce(usize, usize) -> usize, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.print_ui.preview {
            let last = p.pages().saturating_sub(1);
            p.page = to(p.page, last).min(last);
            cx.notify();
        }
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

    pub(super) fn render_preview(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let still_open = self
            .print_ui
            .preview
            .as_ref()
            .is_some_and(|p| p.sheet == self.state.sheet());
        if !still_open {
            self.print_ui.preview = None;
            return None;
        }
        let page = self.shown_page()?;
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
        let selection = self.state.selection();
        let p = self.print_ui.preview.as_ref()?;
        let (number, count) = (p.page + 1, p.pages());
        let (part, _) = job_page(&p.parts, p.page)?;
        let (setup, scale) = (part.setup.clone(), part.pagination.scale);
        let paper = setup.paper_points();
        let what = p.what;
        let choices: Vec<Stateful<Div>> = [
            ("Sheet", PrintWhat::Sheet),
            ("Selection", PrintWhat::Selection(selection)),
            ("Workbook", PrintWhat::Workbook),
        ]
        .into_iter()
        .map(|(label, choice)| {
            let chosen = std::mem::discriminant(&choice) == std::mem::discriminant(&what);
            dialog::choice(label, chosen, cx, move |this, _, cx| {
                this.print_what(choice, cx);
            })
        })
        .collect();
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
        let toolbar = div()
            .h(px(TOOLBAR_H))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(colors::bg1())
            .border_b_1()
            .border_color(colors::stroke1())
            .type_body()
            .child(dialog::button("Close", cx, Self::close_preview))
            .child(dialog::button("\u{2039} Previous", cx, |this, _, cx| {
                this.turn_page(|at, _| at.saturating_sub(1), cx);
            }))
            .child(
                div()
                    .min_w(px(110.))
                    .flex()
                    .justify_center()
                    .child(SharedString::from(format!("Page {number} of {count}"))),
            )
            .child(dialog::button("Next \u{203a}", cx, |this, _, cx| {
                this.turn_page(|at, _| at + 1, cx);
            }))
            .child(
                div()
                    .text_color(colors::fg3())
                    .child(SharedString::from(format!(
                        "{} \u{00b7} {} \u{00b7} {:.0}%",
                        zcel_core::print::paper_size(setup.paper)
                            .map_or("Custom paper", |p| p.name),
                        match setup.orientation {
                            zcel_core::print::Orientation::Portrait => "Portrait",
                            zcel_core::print::Orientation::Landscape => "Landscape",
                        },
                        scale * 100.
                    ))),
            )
            .child(div().flex_1())
            .child(div().flex().gap_1().children(choices))
            .child(dialog::button(
                "Page Setup\u{2026}",
                cx,
                |this, window, cx| {
                    this.open_page_setup(window, cx);
                },
            ))
            .child(dialog::button("Export PDF\u{2026}", cx, |_, window, cx| {
                window.dispatch_action(Box::new(ExportPdf), cx);
            }))
            .child(dialog::button("Print\u{2026}", cx, |this, window, cx| {
                this.print_pages(window, cx);
            }));
        let sheet_area = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                paint_page(&page, &fonts, &pictures, paper, bounds, window, cx);
            },
        )
        .size_full();
        Some(
            super::a11y_shell::Access::new(gpui::accesskit::Role::Dialog, "Print Preview")
                .apply(div().id("print-preview"))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .bg(colors::bg4())
                .occlude()
                .key_context(PREVIEW_CONTEXT)
                .track_focus(&self.print_ui.preview_focus)
                .child(toolbar)
                .child(div().flex_1().relative().child(sheet_area))
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_preview(window, cx);
                }))
                .on_action(cx.listener(|this, _: &MoveLeft, _, cx| {
                    this.turn_page(|at, _| at.saturating_sub(1), cx);
                }))
                .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
                    this.turn_page(|at, _| at.saturating_sub(1), cx);
                }))
                .on_action(cx.listener(|this, _: &PageUp, _, cx| {
                    this.turn_page(|at, _| at.saturating_sub(1), cx);
                }))
                .on_action(cx.listener(|this, _: &MoveRight, _, cx| {
                    this.turn_page(|at, _| at + 1, cx);
                }))
                .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
                    this.turn_page(|at, _| at + 1, cx);
                }))
                .on_action(cx.listener(|this, _: &PageDown, _, cx| {
                    this.turn_page(|at, _| at + 1, cx);
                }))
                .on_action(cx.listener(|this, _: &Home, _, cx| {
                    this.turn_page(|_, _| 0, cx);
                }))
                .on_action(cx.listener(|this, _: &End, _, cx| {
                    this.turn_page(|_, last| last, cx);
                })),
        )
    }
}

/// Paints `page` centred in `bounds`, as large as fits.
fn paint_page(
    page: &PageLayout,
    fonts: &[(zcel_core::print::Font, gpui::Font)],
    pictures: &[(Arc<zcel_core::Picture>, Arc<gpui::Image>)],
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
