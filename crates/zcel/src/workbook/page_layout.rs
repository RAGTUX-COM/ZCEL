//! View > Page Layout: the sheet drawn as the sheets of paper it prints
//! on, each with its margins, its header and its footer, and the grey of
//! the desk between them.
//!
//! Where the pages and their cells lie is the state's
//! (`state/page_layout.rs`): the grid places its cells by the same
//! offsets as in the normal view, which in this view have the pages'
//! margins and gaps in them. This file draws what is not cells: the
//! paper under them, the headers and footers on it with the box to type
//! one in place, "Click to add data" on a page that holds none, and the
//! strips between pages that hide and show the white space.
//!
//! Measured in Excel 365 for Windows at 175% (captures of its window):
//! the desk is `#F0F0F0` and the paper has a line of `#C6C6C6` round it;
//! "Add header" and "Click to add data" are 18 pixels high whatever the
//! zoom; a header starts at the header margin and a footer ends at the
//! footer margin, each in three sections a third of the room between
//! the side margins.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Action, AnyElement, Bounds, ContentMask, Context, Corners, CursorStyle, Div, FocusHandle, Hsla,
    MouseButton, MouseDownEvent, PromptLevel, Role, SharedString, Stateful, Window, actions,
    canvas, div, fill, point, prelude::*, px, size,
};
use zcel_core::print::{
    HeaderContext, HeaderPicture, HeaderRun, HeaderSlot, header_pictures_at, render_section,
    split_sections,
};
use zcel_core::shape::mark::Mark;
use zcel_core::{
    Axis, CellStyle, Color, FontFamily, FontSize, SheetViewMode, TextBuffer, Underline,
};

use super::a11y_shell::{Access, Press, on_press, on_set_text};
use super::shapes::PageShapes;
use super::text_input::{Surface, TextTarget};
use super::{
    Cancel, Confirm, MoveDown, MoveUp, SelectDown, SelectUp, TabNext, TabPrev, Workbook, colors,
    styling,
};
use crate::state::{HeaderElement, HeaderOption, HeaderPlace, Paper, PaperMargins, slot_of};

actions!(
    zcel,
    [
        ViewPageLayout,
        InsertHeaderFooter,
        ToggleWhiteSpace,
        ToggleRuler,
        GoToHeader,
        GoToFooter
    ]
);

/// A button of the Header & Footer tab's elements: `element` goes in
/// where the header is being typed.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertHeaderElement {
    pub element: HeaderElement,
}

/// A check box of the Header & Footer tab's Options.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ToggleHeaderOption {
    pub option: HeaderOption,
}

/// A ready-made header, or footer, from the Header & Footer tab's lists.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetHeaderPreset {
    pub footer: bool,
    pub index: usize,
}

/// The ready-made headers and footers, each its three sections in the
/// file's codes. Excel's list without the ones that name the user.
const PRESETS: [[&str; 3]; HEADER_PRESETS] = [
    ["", "", ""],
    ["", "Page &P", ""],
    ["", "Page &P of &N", ""],
    ["", "&A", ""],
    ["", "&F", ""],
    ["", "&Z&F", ""],
    ["", "&A", "Page &P"],
    ["", "&F", "Page &P"],
    ["", "&Z&F", "Page &P"],
    ["", "Page &P", "&A"],
    ["", "Page &P", "&F"],
    ["", "Page &P", "&Z&F"],
];

/// How many ready-made headers there are.
pub const HEADER_PRESETS: usize = 12;

/// A ready-made header's name where no sheet is at hand to fill its
/// fields in.
pub fn header_preset_name(index: usize) -> String {
    preset_name(index, zcel_core::print::section_to_edit)
}

/// A ready-made header's name: its sections as `shown` shows each, with
/// commas between.
fn preset_name(index: usize, shown: impl Fn(&str) -> String) -> String {
    let parts: Vec<String> = PRESETS[index % HEADER_PRESETS]
        .iter()
        .filter(|s| !s.is_empty())
        .map(|s| shown(s))
        .collect();
    if parts.is_empty() {
        "(none)".to_owned()
    } else {
        parts.join(", ")
    }
}

/// The size of "Add header" and "Click to add data", in pixels.
const PROMPT_PX: f32 = 18.;
/// The size of "Add header" and "Add footer".
const ADD_PX: f32 = 22.;
/// What Excel asks before it unfreezes the panes for this view.
const FREEZE_QUESTION: &str = "Page Layout View is not compatible with Freeze Panes. If you \
    continue, the panes on this sheet will be unfrozen. Do you want to continue?";
/// The key context of the box a header is typed in.
const FIELD_CONTEXT: &str = "HeaderField";
/// The side margins a header keeps when it does not follow the page's.
const OWN_MARGIN_INCHES: f32 = 0.7;

/// A header's picture to paint: its marks and how many pixels at 100%
/// they are wide, and the boxes of its page and of itself.
type DrawnPicture = (Arc<[Mark]>, f32, [f32; 4], [f32; 4]);

/// The names of a header's sections.
const SECTIONS: [&str; 3] = ["Left", "Center", "Right"];

/// The header or footer being typed in place.
pub(super) struct Ui {
    pub(super) focus: FocusHandle,
    /// The section typed in, and the page (down, across) it is typed on.
    editing: Option<(HeaderPlace, (usize, usize))>,
    /// The sheet the typing began on.
    sheet: Option<zcel_core::SheetId>,
    /// The section last typed in, which a command of the Header &
    /// Footer tab goes back to when its menu took the keyboard.
    last: Option<(HeaderPlace, (usize, usize))>,
    pub(super) text: TextBuffer,
    /// What the headers' pictures are drawn with, and their images.
    marks: RefCell<Vec<(HeaderPicture, Arc<[Mark]>)>>,
    images: PageShapes,
}

impl Ui {
    pub(super) fn new(cx: &mut Context<Workbook>) -> Self {
        Self {
            focus: cx.focus_handle(),
            editing: None,
            sheet: None,
            last: None,
            text: TextBuffer::new(""),
            marks: RefCell::default(),
            images: PageShapes::default(),
        }
    }

    /// The section being typed in and its page.
    pub(super) fn section(&self) -> Option<(HeaderPlace, (usize, usize))> {
        self.editing
    }

    /// What `picture` is drawn with, the same each frame.
    fn marks_of(&self, picture: &HeaderPicture) -> Arc<[Mark]> {
        let mut kept = self.marks.borrow_mut();
        if let Some((_, marks)) = kept.iter().find(|(p, _)| p == picture) {
            return marks.clone();
        }
        let marks = picture.marks(false);
        kept.push((picture.clone(), marks.clone()));
        marks
    }

    /// The text being typed, while a header or footer is.
    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.editing.is_some().then_some(&self.text)
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.editing.is_some().then_some(&mut self.text)
    }
}

/// The View menu's item for the view.
pub(super) fn menu_item() -> gpui::MenuItem {
    gpui::MenuItem::action("Page Layout", ViewPageLayout)
}

/// The desk the paper lies on.
fn desk() -> Hsla {
    colors::bg4().into()
}

fn paper_line() -> Hsla {
    colors::stroke1().into()
}

fn prompt_color() -> Hsla {
    colors::fg_disabled().into()
}

/// A run of header text as a cell's style, which the sheet's text is
/// drawn by: in the book's font where it names none, `sized` times the
/// size it has.
fn run_style(run: &HeaderRun, sized: f32) -> CellStyle {
    let points = run.size.unwrap_or_else(styling::default_points) * sized;
    CellStyle {
        font_family: run.family.as_deref().map(FontFamily::named),
        font_size: Some(FontSize::from_points(points)),
        bold: run.bold,
        italic: run.italic,
        underline: if run.underline {
            Underline::Single
        } else {
            Underline::None
        },
        strikethrough: run.strike,
        font_color: run.color.map(Color::rgb),
        ..CellStyle::default()
    }
}

/// The lines of a section, one under the other. The picture in them is
/// `pictured` large; it is painted under the cells, and leaves room here.
fn section_lines(lines: &[Vec<HeaderRun>], sized: f32, pictured: Option<(f32, f32)>) -> Vec<Div> {
    lines
        .iter()
        .map(|line| {
            let blank = run_style(&HeaderRun::default(), sized);
            let blank_h = styling::line_px(&blank);
            let el = div()
                .flex()
                .flex_none()
                .items_end()
                .whitespace_nowrap()
                .min_h(px(blank_h));
            let alone = line.iter().all(|run| run.picture);
            el.children(line.iter().map(|run| {
                if run.picture {
                    let (w, h) = pictured.unwrap_or_default();
                    // It stands on the text's baseline.
                    let under = if alone { 0. } else { blank_h * 0.2 };
                    return div().flex_none().w(px(w)).h(px(h)).mb(px(under));
                }
                styling::styled_text(div().flex_none(), &run_style(run, sized))
                    .child(SharedString::from(run.text.clone()))
            }))
        })
        .collect()
}

impl Workbook {
    pub(super) fn on_page_layout_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ViewPageLayout, window, cx| {
            this.view_page_layout(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertHeaderFooter, window, cx| {
            if this.state.in_page_layout() {
                this.edit_active_header(window, cx);
            } else {
                this.view_page_layout(true, window, cx);
            }
        }))
        .on_action(
            cx.listener(|this, insert: &InsertHeaderElement, window, cx| {
                if this.header_target(window, cx).is_some() {
                    let text = insert.element.text();
                    this.edit_text_of(TextTarget::HeaderFooter, cx, |b| b.insert(text));
                }
            }),
        )
        .on_action(cx.listener(|this, _: &GoToHeader, window, cx| {
            this.go_to_header(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &GoToFooter, window, cx| {
            this.go_to_header(true, window, cx);
        }))
        .on_action(
            cx.listener(|this, toggle: &ToggleHeaderOption, window, cx| {
                let option = toggle.option;
                let Some((place, page)) = this.header_target(window, cx) else {
                    return;
                };
                // What is typed is kept first: the option may change which
                // header the page shows.
                this.keep_header(cx);
                let on = !this.state.header_option(option);
                this.state.set_header_option(option, on);
                this.edit_header(place, page, window, cx);
            }),
        )
        .on_action(cx.listener(|this, set: &SetHeaderPreset, window, cx| {
            let (footer, index) = (set.footer, set.index % HEADER_PRESETS);
            let Some((place, _)) = this.header_target(window, cx) else {
                return;
            };
            let place = HeaderPlace { footer, ..place };
            let sections = PRESETS[index].map(str::to_owned);
            // The ready-made one takes the place of what was typed.
            this.page_layout.editing = None;
            this.page_layout.last = None;
            this.state.set_header_sections(place, &sections);
            this.sync_siblings(cx);
            window.focus(&this.focus, cx);
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &ToggleRuler, _, cx| {
            if this.state.in_page_layout() {
                let show = !this.state.show_rulers();
                this.update(cx, |s| s.set_show_rulers(show));
            }
        }))
        .on_action(cx.listener(|this, _: &ToggleWhiteSpace, _, cx| {
            if this.state.in_page_layout() {
                let hidden = !this.state.page_whitespace_hidden();
                this.update(cx, |s| s.set_page_whitespace_hidden(hidden));
            }
        }))
    }

    /// Puts the sheet in Page Layout view, once the user has agreed to
    /// its panes being unfrozen, as Excel asks; with `header`, the
    /// header of the active cell's page is then open to type in, as
    /// Insert > Header & Footer leaves it.
    pub(super) fn view_page_layout(
        &mut self,
        header: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.on_chart_sheet() || self.state.in_page_layout() || self.is_modal() {
            return;
        }
        if self.state.frozen().is_none() {
            self.update(cx, |s| s.set_view_mode(SheetViewMode::PageLayout));
            if header {
                self.edit_active_header(window, cx);
            }
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            FREEZE_QUESTION,
            None,
            &["OK", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_in(cx, |wb, window, cx| {
                    wb.update(cx, |s| s.set_view_mode(SheetViewMode::PageLayout));
                    if header {
                        wb.edit_active_header(window, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Before a frame: a header typed in place is kept once its box has
    /// lost the keyboard, or the view has gone. A menu of the ribbon's
    /// takes the keyboard without ending the typing.
    pub(super) fn refresh_page_layout(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.page_layout.editing.is_none() {
            return;
        }
        let here = self.page_layout.focus.is_focused(window) || self.menu.active();
        let same = self.page_layout.sheet == Some(self.state.sheet());
        if !(here && same && self.state.in_page_layout()) {
            self.keep_header(cx);
        }
    }

    /// The header or footer being typed, for the ribbon.
    pub(super) fn header_facts(&self) -> Option<crate::ribbon::facts::HeaderFacts> {
        let (place, _) = self.page_layout.editing?;
        let hf = &self.state.page_setup().header_footer;
        let axes = self.state.page_axes()?;
        let ctx = HeaderContext {
            page: axes.first_number,
            pages: axes.page_count() as i64,
            ..super::print::header_context(self, self.state.sheet())
        };
        Some(crate::ribbon::facts::HeaderFacts {
            in_footer: place.footer,
            different_first: hf.different_first,
            different_odd_even: hf.different_odd_even,
            scale_with_document: hf.scale_with_doc,
            align_with_margins: hf.align_with_margins,
            pictured: self.header_is_pictured(place),
            presets: (0..HEADER_PRESETS)
                .map(|i| preset_name(i, |s| section_text(s, &ctx)))
                .collect(),
        })
    }

    /// The section a command of the Header & Footer tab is for: the one
    /// typed in, which has the keyboard again after this.
    pub(super) fn header_target(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(HeaderPlace, (usize, usize))> {
        if !self.state.in_page_layout() || self.is_modal() {
            return None;
        }
        if self.page_layout.editing.is_none() {
            let (place, page) = self.page_layout.last?;
            self.edit_header(place, page, window, cx);
        }
        window.focus(&self.page_layout.focus, cx);
        self.page_layout.editing
    }

    /// Go to Header and Go to Footer: the same section of the other.
    fn go_to_header(&mut self, footer: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((place, page)) = self.header_target(window, cx) {
            self.edit_header(HeaderPlace { footer, ..place }, page, window, cx);
        }
    }

    /// Opens the centre section of the header of the active cell's page,
    /// scrolled to where the page starts.
    fn edit_active_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(axes) = self.state.page_axes() else {
            return;
        };
        if self.state.page_whitespace_hidden() {
            self.state.set_page_whitespace_hidden(false);
        }
        let active = self.state.active();
        let (down, across) = (axes.rows.page_of(active.row), axes.cols.page_of(active.col));
        let Some(number) = axes.ordinal(down.index, across.index) else {
            return;
        };
        self.state.scroll_to(Axis::Rows, down.first);
        self.state.scroll_to(Axis::Cols, across.first);
        let place = HeaderPlace {
            footer: false,
            section: 1,
            page: number,
        };
        self.edit_header(place, (down.index, across.index), window, cx);
    }

    /// Starts typing in the section at `place` on the page `page` (down,
    /// across); what was being typed elsewhere is kept first.
    pub(super) fn edit_header(
        &mut self,
        place: HeaderPlace,
        page: (usize, usize),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        if self.page_layout.editing.is_none() {
            self.ribbon_opened_header();
        }
        self.keep_header(cx);
        // An entry being typed in a cell is finished first.
        self.update(cx, |s| {
            s.commit();
        });
        let mut text = TextBuffer::new(self.state.header_section(place));
        text.move_end();
        self.page_layout.text = text;
        self.page_layout.editing = Some((place, page));
        self.page_layout.sheet = Some(self.state.sheet());
        window.focus(&self.page_layout.focus, cx);
        cx.notify();
    }

    /// Keeps what was typed into a header or footer.
    pub(super) fn keep_header(&mut self, cx: &mut Context<Self>) {
        let Some((place, page)) = self.page_layout.editing.take() else {
            return;
        };
        let text = self.page_layout.text.text().to_owned();
        // On the sheet it was typed on, which another may have taken
        // the place of since.
        let sheet = self.page_layout.sheet.unwrap_or(self.state.sheet());
        let same = sheet == self.state.sheet();
        self.page_layout.last = same.then_some((place, page));
        self.state.set_header_section_on(sheet, place, &text);
        self.sync_siblings(cx);
        cx.notify();
    }

    /// Leaves the header or footer as it was.
    fn drop_header(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.page_layout.editing = None;
        self.page_layout.last = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Tab in a header: on to the next section, the footer's after the
    /// header's, and back with Shift.
    fn next_header_section(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some((place, page)) = self.page_layout.editing else {
            return;
        };
        let at = usize::from(place.footer) * 3 + place.section;
        let to = if back { (at + 5) % 6 } else { (at + 1) % 6 };
        let place = HeaderPlace {
            footer: to >= 3,
            section: to % 3,
            page: place.page,
        };
        self.edit_header(place, page, window, cx);
    }

    /// The headers' pictures on the pages on screen: what each is drawn
    /// with, how wide that is, its page and its place. The one of the
    /// section being typed in shows as its code.
    fn pictures_drawn(&self, papers: &[Paper], hidden: bool) -> Vec<DrawnPicture> {
        let hf = &self.state.page_setup().header_footer;
        self.page_layout
            .marks
            .borrow_mut()
            .retain(|(picture, _)| hf.pictures.values().any(|p| p == picture));
        let mut out = Vec::new();
        for paper in papers.iter().filter(|_| !hidden) {
            for (slot, at) in self.header_pictures(paper) {
                let typed = self.page_layout.editing.is_some_and(|(place, page)| {
                    page == (paper.down, paper.across) && slot_of(hf, place) == slot
                });
                if let Some(picture) = hf.picture(slot).filter(|_| !typed) {
                    let marks = self.page_layout.marks_of(picture);
                    out.push((marks, picture.width / 0.75, paper.rect, at));
                }
            }
        }
        out
    }

    /// The paper under the cells of the area `w` by `h`: the desk, each
    /// sheet with its line round it, the lines that close a page's
    /// gridlines at its left and top, and what a page without data says.
    pub(super) fn paper_layer(&self, (w, h): (f32, f32)) -> Option<AnyElement> {
        if !self.state.in_page_layout() {
            return None;
        }
        let papers = self.state.papers();
        let hidden = self.state.page_whitespace_hidden();
        let gridline: Option<Hsla> = self
            .state
            .show_gridlines()
            .then(|| colors::grid_line().into());
        let (header_w, header_h) = self.header_size();
        let paper_bg: Hsla = colors::cell_bg().into();
        let rtl = self.state.right_to_left();
        let pictures = self.pictures_drawn(&papers, hidden);
        let images = self.page_layout.images.clone();
        let layer = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let scale = window.scale_factor();
                let hairline = px(1. / scale);
                let snap = |v: f32| px((v * scale).round() / scale);
                let origin = bounds.origin;
                let rect = |[x, y, w, h]: [f32; 4]| {
                    Bounds::from_corners(
                        origin + point(snap(x), snap(y)),
                        origin + point(snap(x + w), snap(y + h)),
                    )
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(fill(bounds, desk()));
                    for paper in &papers {
                        let sheet = rect(paper.rect);
                        if !hidden {
                            window.paint_quad(fill(sheet.dilate(hairline), paper_line()));
                        }
                        window.paint_quad(fill(sheet, paper_bg));
                    }
                    let shown: Vec<_> = pictures.iter().map(|p| &p.0).collect();
                    images.keep(&shown, window, cx);
                    for (marks, wide, sheet, at) in &pictures {
                        let (sheet, at) = (rect(*sheet), rect(*at));
                        // Of the size its marks have.
                        let pixels = f32::from(at.size.width) / wide.max(0.01) * scale;
                        let Some((image, _)) = images.image(marks, pixels, window, cx) else {
                            continue;
                        };
                        window.with_content_mask(Some(ContentMask { bounds: sheet }), |window| {
                            let _ = window.paint_image(at, at, Corners::default(), image, 0, false);
                        });
                    }
                    for paper in &papers {
                        let cells = rect(paper.cells);
                        if let Some(line) = gridline {
                            let at = cells.origin - point(hairline, hairline);
                            let across = size(cells.size.width + hairline, hairline);
                            let down = size(hairline, cells.size.height + hairline);
                            window.paint_quad(fill(Bounds::new(at, across), line));
                            // The line before the first column.
                            let at = if rtl {
                                at + point(cells.size.width + hairline, px(0.))
                            } else {
                                at
                            };
                            window.paint_quad(fill(Bounds::new(at, down), line));
                        }
                        if paper.number.is_none() {
                            paint_prompt("Click to add data", cells, window, cx);
                        }
                    }
                });
            },
        );
        Some(
            div()
                .absolute()
                .top(px(header_h))
                .left(px(header_w))
                .w(px(w))
                .h(px(h))
                .child(layer.size_full())
                .into_any_element(),
        )
    }

    /// What lies over the cells in Page Layout view: the headers and
    /// footers of the pages on screen, and between the pages the strips
    /// that hide and show the white space.
    pub(super) fn page_overlay(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(margins) = self.state.paper_margins() else {
            return Vec::new();
        };
        let papers = self.state.papers();
        let hidden = self.state.page_whitespace_hidden();
        let mut out = Vec::new();
        for (i, paper) in papers.iter().enumerate() {
            out.extend(self.gap_strips(paper, i == 0, hidden, cx));
            if !hidden && paper.number.is_some() {
                out.extend(self.header_boxes(paper, margins, window, cx));
            }
        }
        out
    }

    /// The strips after a page, to its right and below it, that a click
    /// hides or shows the white space by.
    fn gap_strips(
        &self,
        paper: &Paper,
        first: bool,
        hidden: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use crate::state::page_layout::{HIDDEN_GAP, PAGE_GAP};
        let [x, y, w, h] = paper.rect;
        // A thin line is hard to hit: the strip reaches a little over
        // the cells on both sides of it.
        let (gap, over) = if hidden {
            (HIDDEN_GAP, 2.)
        } else {
            (PAGE_GAP, 0.)
        };
        let name = if hidden {
            "Show White Space"
        } else {
            "Hide White Space"
        };
        // The gap after the page, which is at its left on a
        // right-to-left sheet.
        let after = if self.state.right_to_left() {
            x - gap - over
        } else {
            x + w - over
        };
        let strips = [
            (0, [after, y, gap + 2. * over, h]),
            (1, [x, y + h - over, w, gap + 2. * over]),
        ];
        strips
            .into_iter()
            .map(|(side, [x, y, w, h])| {
                let id = ("page-gap", paper.down * 2048 + paper.across * 2 + side);
                // One of them speaks for all to a screen reader.
                let el = if first && side == 0 {
                    Access::new(Role::Button, name).apply(div().id(id))
                } else {
                    div().id(id)
                };
                let press: Press = Rc::new(move |this, window, cx| {
                    window.focus(&this.focus, cx);
                    this.update(cx, |s| s.set_page_whitespace_hidden(!hidden));
                });
                let el = if first && side == 0 {
                    on_press(el, cx, press.clone())
                } else {
                    el
                };
                el.absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .cursor(CursorStyle::PointingHand)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            press(this, window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// What the fields of the headers of printed page `number` say.
    fn header_context_of(&self, number: usize) -> Option<HeaderContext> {
        let axes = self.state.page_axes()?;
        Some(HeaderContext {
            page: axes.first_number + number as i64 - 1,
            pages: axes.page_count() as i64,
            ..super::print::header_context(self, self.state.sheet())
        })
    }

    /// Where the pictures of a page's header and footer are, in pixels of
    /// the cell area: left, top, width and height.
    pub(super) fn header_pictures(&self, paper: &Paper) -> Vec<(HeaderSlot, [f32; 4])> {
        let setup = self.state.page_setup();
        if setup.header_footer.pictures.is_empty() {
            return Vec::new();
        }
        let of = || {
            let number = paper.number?;
            let context = self.header_context_of(number)?;
            let scale = self.state.page_axes()?.scale;
            Some((number, context, scale))
        };
        let Some((number, context, scale)) = of() else {
            return Vec::new();
        };
        let points = setup.paper_points();
        let [x, y, w, _] = paper.rect;
        let k = w / points.0.max(1.);
        header_pictures_at(
            setup,
            number,
            &context,
            points,
            scale,
            zcel_io::FontBook::system(),
        )
        .into_iter()
        .map(|(slot, r)| (slot, [x + r.x * k, y + r.y * k, r.w * k, r.h * k]))
        .collect()
    }

    /// The three sections of a page's header and of its footer.
    fn header_boxes(
        &self,
        paper: &Paper,
        m: PaperMargins,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(number) = paper.number else {
            return Vec::new();
        };
        let Some(axes) = self.state.page_axes() else {
            return Vec::new();
        };
        let setup = self.state.page_setup();
        let hf = &setup.header_footer;
        let Some(ctx) = self.header_context_of(number) else {
            return Vec::new();
        };
        let pictures = self.header_pictures(paper);
        let [x, y, w, h] = paper.rect;
        let (left, right) = if hf.align_with_margins {
            (m.left, m.right)
        } else {
            let own = (OWN_MARGIN_INCHES * 96. * m.factor).round();
            (own, own)
        };
        let (from, room) = (x + left, (w - left - right).max(3.));
        // A header that scales with the document is drawn at the zoom,
        // as the cells are; one that does not, at the paper's size.
        let sized = if hf.scale_with_doc {
            1.
        } else {
            1. / axes.scale
        };
        let line = styling::line_px(&run_style(&HeaderRun::default(), sized));
        let (header, footer) = hf.for_page(number);
        let page = (paper.down, paper.across);
        let mut out = Vec::new();
        for (is_footer, raw) in [(false, header), (true, footer)] {
            let (top, height) = if is_footer {
                (y + h - m.bottom, (m.bottom - m.footer).max(line))
            } else {
                (y + m.header, (m.top - m.header).max(line))
            };
            let sections = split_sections(raw);
            let empty = sections.iter().all(String::is_empty);
            for (section, text) in sections.iter().enumerate() {
                let place = HeaderPlace {
                    footer: is_footer,
                    section,
                    page: number,
                };
                let editing = self.page_layout.editing == Some((place, page));
                let name = format!(
                    "{} {}",
                    SECTIONS[section],
                    if is_footer { "footer" } else { "header" }
                );
                let el = div()
                    .absolute()
                    .left(px(from + room * section as f32 / 3.))
                    .top(px(top))
                    .w(px(room / 3.))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .when(is_footer, |d| d.justify_end())
                    .cursor_text();
                let el = match section {
                    0 => el.items_start(),
                    1 => el.items_center(),
                    _ => el.items_end(),
                };
                if editing {
                    out.push(self.header_field(el, &name, line, window, cx));
                    continue;
                }
                let prompt =
                    (empty && section == 1 && self.page_layout.editing.is_none()).then(|| {
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(ADD_PX))
                            .text_color(prompt_color())
                            .whitespace_nowrap()
                            .child(if is_footer {
                                "Add footer"
                            } else {
                                "Add header"
                            })
                    });
                let slot = slot_of(hf, place);
                let pictured = pictures.iter().find(|(of, _)| *of == slot);
                let pictured = pictured.map(|(_, [_, _, w, h])| (*w, *h));
                let lines = section_lines(&render_section(text, &ctx), sized, pictured);
                let id = (
                    "page-header",
                    (paper.down * 2048 + paper.across) * 6 + usize::from(is_footer) * 3 + section,
                );
                let shown = section_text(text, &ctx);
                let field = Access::new(Role::TextInput, name)
                    .value(shown)
                    .editable()
                    .apply(el.id(id));
                let enter: Press =
                    Rc::new(move |this, window, cx| this.edit_header(place, page, window, cx));
                out.push(
                    on_set_text(field, cx, enter)
                        .text_color(colors::cell_text())
                        .hover(|d| d.bg(colors::selected_over(colors::cell_bg())))
                        .children(prompt)
                        .children(lines)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.edit_header(place, page, window, cx);
                            }),
                        )
                        .into_any_element(),
                );
            }
        }
        out
    }

    /// The box a section is typed in, in place of `el`.
    fn header_field(
        &self,
        el: Div,
        name: &str,
        line: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let target = TextTarget::HeaderFooter;
        let blank = run_style(&HeaderRun::default(), 1.);
        let text = styling::styled_text(
            self.text_view(Surface::Field(target), line, window, cx),
            &blank,
        );
        let hairline = styling::hairline();
        let lines = |up: bool, extend: bool| {
            move |this: &mut Self, cx: &mut Context<Self>| {
                this.edit_text_of(target, cx, |b| {
                    b.move_line(up, extend);
                });
            }
        };
        let (up, down, sel_up, sel_down) = (
            lines(true, false),
            lines(false, false),
            lines(true, true),
            lines(false, true),
        );
        let el: Stateful<Div> = Access::new(Role::TextInput, name.to_owned())
            .value(self.page_layout.text.text().to_owned())
            .editable()
            .current(true)
            .apply(el.id("page-header-field"));
        let enter: Press = Rc::new(|this, window, cx| window.focus(&this.page_layout.focus, cx));
        let el = on_set_text(el, cx, enter)
            .key_context(FIELD_CONTEXT)
            .track_focus(&self.page_layout.focus)
            .bg(colors::cell_bg())
            .text_color(colors::cell_text())
            .border(px(hairline))
            .border_color(colors::grid_header_line())
            .child(text)
            // Enter breaks the line, as in Excel's header; Escape leaves
            // the header as it was and Tab goes on to the next section.
            .on_action(cx.listener(move |this, _: &Confirm, _, cx| {
                this.edit_text_of(target, cx, |b| b.insert("\n"));
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.drop_header(window, cx)))
            .on_action(cx.listener(|this, _: &TabNext, window, cx| {
                this.next_header_section(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &TabPrev, window, cx| {
                this.next_header_section(true, window, cx);
            }))
            .on_action(cx.listener(move |this, _: &MoveUp, _, cx| up(this, cx)))
            .on_action(cx.listener(move |this, _: &MoveDown, _, cx| down(this, cx)))
            .on_action(cx.listener(move |this, _: &SelectUp, _, cx| sel_up(this, cx)))
            .on_action(cx.listener(move |this, _: &SelectDown, _, cx| sel_down(this, cx)));
        self.text_field(el, target, cx).into_any_element()
    }
}

/// A section's text on a page, its lines joined, for a screen reader.
fn section_text(section: &str, ctx: &HeaderContext) -> String {
    render_section(section, ctx)
        .iter()
        .map(|line| {
            let said = |run: &HeaderRun| match run.picture {
                true => "Picture".to_owned(),
                false => run.text.clone(),
            };
            line.iter().map(said).collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Paints what a page without data says, at the top of its cells.
fn paint_prompt(
    text: &'static str,
    cells: Bounds<gpui::Pixels>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let mut style = window.text_style();
    style.color = prompt_color();
    style.font_weight = gpui::FontWeight::NORMAL;
    let text = SharedString::from(text);
    let run = style.to_run(text.len());
    let line = window
        .text_system()
        .shape_line(text, px(PROMPT_PX), &[run], None);
    if line.width + px(8.) > cells.size.width {
        return;
    }
    let at = cells.origin + point(px(4.), px(styling::snap(PROMPT_PX * 0.6)));
    window.with_content_mask(Some(ContentMask { bounds: cells }), |window| {
        let _ = line.paint(
            at,
            px(styling::snap(PROMPT_PX * 1.3)),
            gpui::TextAlign::Left,
            None,
            window,
            cx,
        );
    });
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::ribbon::model::Context as Tab;
    use crate::state::MarginGrip;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::{Drag, FreezeTopRow, key_bindings};

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for r in 0..120 {
            for c in 0..20 {
                book.set_input(sheet, CellRef::new(r, c), "1").unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn named(name: &str, role: Role) -> Option<Access> {
        seen::last_frame()
            .into_iter()
            .find(|a| a.label == name && a.role == role)
    }

    fn pressed(name: &str) -> bool {
        let button = named(name, Role::Button).unwrap_or_else(|| panic!("no button {name:?}"));
        button.toggled == Some(gpui::Toggled::True)
    }

    /// A place in the window `dx` and `dy` pixels into the cell area.
    fn in_cells(wb: &Workbook, dx: f32, dy: f32) -> gpui::Point<Pixels> {
        let (header_w, header_h) = wb.header_size();
        point(
            px(wb.grid_left() + header_w + dx),
            px(wb.grid_top() + header_h + dy),
        )
    }

    fn click(vcx: &mut VisualTestContext, at: gpui::Point<Pixels>) {
        vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
    }

    /// The middle of the centre section of the first page's header or
    /// footer.
    fn section(wb: &Workbook, footer: bool) -> gpui::Point<Pixels> {
        let paper = wb.state.papers()[0];
        let m = wb.state.paper_margins().unwrap();
        let [x, y, w, h] = paper.rect;
        let dy = if footer {
            y + h - (m.bottom + m.footer) / 2.
        } else {
            y + (m.header + m.top) / 2.
        };
        in_cells(wb, x + w / 2., dy)
    }

    #[gpui::test]
    fn the_view_asks_before_it_unfreezes_panes(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(FreezeTopRow);
        vcx.run_until_parked();
        assert!(pressed("Normal") && !pressed("Page Layout"));
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Cancel");
        vcx.run_until_parked();
        assert!(pressed("Normal"));
        wb.read_with(vcx, |wb, _| assert!(!wb.state.frozen().is_none()));
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        assert!(pressed("Page Layout") && !pressed("Normal"));
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.frozen().is_none());
            assert_eq!(wb.state.zoom(), 1.);
            // The first cell lies inside the first sheet of paper.
            let paper = wb.state.papers()[0];
            assert_eq!(paper.number, Some(1));
            assert!(wb.state.col_offset(0) > paper.rect[0]);
            assert!(wb.state.row_offset(0) > paper.rect[1]);
        });
        // Without panes there is nothing to ask, and Normal brings the
        // sheet back.
        vcx.dispatch_action(crate::workbook::ribbon_actions::ViewNormal);
        vcx.run_until_parked();
        assert!(pressed("Normal"));
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        assert!(!vcx.has_pending_prompt() && pressed("Page Layout"));
    }

    /// As in Excel, a header being typed stays open while another tab of
    /// the ribbon is looked at, and a click on a cell then keeps it.
    #[gpui::test]
    fn a_click_on_another_ribbon_tab_leaves_the_header_open(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        let at = wb.read_with(vcx, |wb, _| section(wb, false));
        click(vcx, at);
        vcx.simulate_input("kept");
        vcx.run_until_parked();
        let (home, selected) = wb.read_with(vcx, |wb, _| wb.ribbon_tab_for_tests("home"));
        assert_eq!(selected, "header_footer");
        click(vcx, point(px(home.0), px(home.1)));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.ribbon_tab_for_tests("home").1, "home");
            assert!(wb.page_layout.editing.is_some(), "the header is still open");
            assert_eq!(wb.page_layout.text.text(), "kept");
        });
        // The typing goes on where it was.
        vcx.simulate_input(" on");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.page_layout.text.text(), "kept on")
        });
        let cell = wb.read_with(vcx, |wb, _| {
            in_cells(wb, wb.state.col_offset(1) + 5., wb.state.row_offset(2) + 5.)
        });
        click(vcx, cell);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.page_layout.editing.is_none());
            assert_eq!(wb.state.page_setup().header_footer.odd_header, "&Ckept on");
        });
    }

    #[gpui::test]
    fn a_header_and_a_footer_are_typed_in_place(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        // An empty header says where to click.
        let empty = named("Center header", Role::TextInput).expect("the section is there");
        assert_eq!(empty.value.as_deref(), Some(""));
        let tabs = |wb: &Workbook| wb.ribbon_facts_for_tests().contexts;
        wb.read_with(vcx, |wb, _| assert!(!tabs(wb).contains(&Tab::HeaderFooter)));

        let at = wb.read_with(vcx, |wb, _| section(wb, false));
        click(vcx, at);
        wb.read_with(vcx, |wb, _| {
            let (place, page) = wb.page_layout.editing.expect("the header is typed in");
            assert_eq!((place.footer, place.section, place.page), (false, 1, 1));
            assert_eq!(page, (0, 0));
            assert!(tabs(wb).contains(&Tab::HeaderFooter));
        });
        vcx.simulate_input("Page ");
        vcx.dispatch_action(InsertHeaderElement {
            element: HeaderElement::Page,
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.page_layout.text.text(), "Page &[Page]");
            let facts = wb.header_facts().unwrap();
            assert!(!facts.in_footer && facts.scale_with_document);
            assert_eq!(facts.presets[0], "(none)");
            let pages = wb.state.page_axes().unwrap().page_count();
            assert_eq!(facts.presets[2], format!("Page 1 of {pages}"));
        });
        // An option of the tab is the sheet's, and the typing goes on.
        vcx.dispatch_action(ToggleHeaderOption {
            option: HeaderOption::AlignWithMargins,
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let hf = &wb.state.page_setup().header_footer;
            assert!(!hf.align_with_margins);
            assert_eq!(hf.odd_header, "&CPage &P");
            assert!(wb.page_layout.editing.is_some());
        });
        // On to the footer, whose text a click on a cell keeps.
        vcx.dispatch_action(GoToFooter);
        vcx.run_until_parked();
        vcx.simulate_input("foot");
        let cell = wb.read_with(vcx, |wb, _| {
            assert!(wb.page_layout.editing.unwrap().0.footer);
            in_cells(wb, wb.state.col_offset(1) + 5., wb.state.row_offset(2) + 5.)
        });
        click(vcx, cell);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.page_layout.editing.is_none());
            assert!(!tabs(wb).contains(&Tab::HeaderFooter));
            let hf = &wb.state.page_setup().header_footer;
            assert_eq!(hf.odd_footer, "&Cfoot");
            assert_eq!(wb.state.active(), CellRef::new(2, 1));
        });
        let shown = named("Center header", Role::TextInput).unwrap();
        assert_eq!(shown.value.as_deref(), Some("Page 1"));

        // Insert > Header & Footer opens the header of the active cell's
        // page: the second page down here.
        wb.update(vcx, |wb, cx| {
            let last = wb.state.page_axes().unwrap().rows.page_of(0).last;
            wb.update(cx, |s| s.select(CellRef::new(last + 3, 0), false));
        });
        vcx.dispatch_action(InsertHeaderFooter);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let (place, page) = wb.page_layout.editing.expect("the header is open");
            assert_eq!((place.footer, place.section, place.page), (false, 1, 2));
            assert_eq!(page, (1, 0));
            assert!(wb.state.papers().iter().any(|p| p.number == Some(2)));
        });
        vcx.dispatch_action(Cancel);
        vcx.run_until_parked();

        // Escape leaves a header as it was; a ready-made one replaces it.
        let at = wb.read_with(vcx, |wb, _| section(wb, false));
        click(vcx, at);
        vcx.simulate_input("x");
        vcx.dispatch_action(Cancel);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.page_layout.editing.is_none());
            assert_eq!(wb.state.page_setup().header_footer.odd_header, "&CPage &P");
        });
        click(vcx, at);
        vcx.dispatch_action(SetHeaderPreset {
            footer: false,
            index: 6,
        });
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.page_layout.editing.is_none());
            assert_eq!(
                wb.state.page_setup().header_footer.odd_header,
                "&C&A&RPage &P"
            );
        });
    }

    #[gpui::test]
    fn a_margin_is_dragged_on_the_ruler_and_the_gap_hides_the_white_space(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ViewPageLayout);
        vcx.run_until_parked();
        let left = named("Left Margin", Role::Slider).expect("the margin is on the ruler");
        let value = left.value.unwrap_or_default();
        assert!(
            value == "0.70 Inches" || value == "1.78 Centimeters",
            "{value}"
        );
        let (from, to) = wb.read_with(vcx, |wb, _| {
            assert!(wb.ruler_gutter().1 > 0.);
            let ruler = wb.state.ruler(Axis::Cols).unwrap();
            let up = -wb.header_size().1 - 6.;
            (
                in_cells(wb, ruler.zero, up),
                in_cells(wb, ruler.zero + 96., up + 40.),
            )
        });
        vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        vcx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        let grip = MarginGrip {
            axis: Axis::Cols,
            leading: true,
        };
        wb.read_with(vcx, |wb, _| {
            assert!(matches!(wb.drag, Drag::Margin { grip: g, .. } if g == grip));
            // Not before it is let go.
            assert_eq!(wb.state.page_setup().margins.left, 0.7);
        });
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.page_setup().margins.left, 1.7);
            assert_eq!(wb.drag, Drag::None);
        });

        // A screen reader sets it, in the unit it is said in or another.
        let (_, left, set) = seen::sets()
            .into_iter()
            .find(|(_, f, _)| f.label == "Left Margin")
            .expect("the margin can be set");
        assert!(!left.is_read_only());
        for (text, inches) in [("0.5 Inches", 0.5), ("wide", 0.5), ("99 in", 7.3)] {
            wb.update_in(vcx, |wb, window, cx| set(wb, text, window, cx));
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| {
                assert_eq!(wb.state.page_setup().margins.left, inches, "{text}");
            });
        }
        wb.update_in(vcx, |wb, window, cx| set(wb, "1.7 in", window, cx));
        vcx.run_until_parked();

        // A click between two pages closes them up, and the rulers go.
        assert!(named("Hide White Space", Role::Button).is_some());
        let gap = wb.read_with(vcx, |wb, _| {
            let [x, y, w, _] = wb.state.papers()[0].rect;
            in_cells(wb, x + w + 3., y + 200.)
        });
        click(vcx, gap);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.page_whitespace_hidden());
            assert_eq!(wb.ruler_gutter(), (0., 0.));
        });
        assert!(named("Show White Space", Role::Button).is_some());
        assert!(named("Center header", Role::TextInput).is_none());
        // A screen reader presses it as a click does.
        let mut presses = seen::presses().into_iter();
        let show = presses.rfind(|(name, _)| name == "Show White Space");
        let press = show.unwrap().1;
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
        // View > Ruler takes the rulers away alone.
        vcx.dispatch_action(ToggleRuler);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(!wb.state.page_whitespace_hidden());
            assert_eq!(wb.ruler_gutter(), (0., 0.));
            assert!(!wb.ribbon_facts_for_tests().ruler);
        });
    }
}
