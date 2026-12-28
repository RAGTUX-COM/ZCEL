//! Quick Analysis: the button at the corner of cells selected that hold
//! data, and what Ctrl+Q and the button open under it: five pages of
//! choices for the cells (`state/quick_analysis.rs`). The sheet shows what
//! the choice pointed at, or the one the keys are on, would make of it
//! (`state/preview.rs`). The pages, their choices and keys are Excel's
//! (`tools/oracle/windows/quick-analysis.ps1`); the pictures are zcel's.

use std::cell::Cell;
use std::rc::Rc;
#[cfg(not(test))]
use std::time::Duration;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    AnyElement, Context, Div, ElementId, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent,
    Rgba, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::chart::ChartType;
use zcel_core::chart::Recommended;
use zcel_core::quick_analysis::{QuickBlock, QuickFormat, QuickTotal};
use zcel_core::{CalcRun, CellRange, SheetId, SparklineKind};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::conditional::{
    HighlightEqualTo, HighlightGreaterThan, HighlightLessThan, HighlightTextContains,
};
use super::dialog::{self, Extra, pressed, revealed, stop_with};
use super::dialog_keys::Kind;
use super::document::Notice;
use super::insert_chart::Page as ChartPage;
use super::{Cancel, Confirm, Workbook, chrome, colors, controls, sheet_look, tokens, widgets};
use crate::icons::Set;
use crate::state::QuickChoice;
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [QuickAnalysis]);

const NO_DATA: &str = "Quick Analysis needs two or more cells with data, and none of them merged";
const DIALOG_CONTEXT: &str = "StyleDialog";
/// The callout and a choice of it, about as large as Excel's, and how many
/// choices it shows at a time.
const SIZE: (f32, f32) = (446., 176.);
const CELL: (f32, f32) = (61., 86.);
const ACROSS: usize = 6;
/// Between the choices, which are all of them in one row.
const GAP: f32 = 2.;
/// An arrow beside more choices than fit.
const ARROW_W: f32 = 24.;
/// The callout's room to the button, and to the window's edges.
const ROOM: f32 = 6.;
/// The picture of a choice.
const PICTURE: (f32, f32) = (33., 24.);
/// How long the sheet may take to be shown as a choice would make it. One
/// that needs longer is not shown.
#[cfg(not(test))]
const PREVIEW: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Formatting,
    Charts,
    Totals,
    Tables,
    Sparklines,
}

impl Page {
    /// Each with its name, the place of its access letter in it and what
    /// the foot of the page says, in Excel's words.
    const ALL: [(Self, &'static str, usize, &'static str); 5] = [
        (
            Self::Formatting,
            "Formatting",
            0,
            "Conditional Formatting uses rules to highlight interesting data.",
        ),
        (
            Self::Charts,
            "Charts",
            0,
            "Recommended Charts help you visualize data.",
        ),
        (
            Self::Totals,
            "Totals",
            1,
            "Formulas automatically calculate totals for you.",
        ),
        (
            Self::Tables,
            "Tables",
            0,
            "Tables help you sort, filter, and summarize data.",
        ),
        (
            Self::Sparklines,
            "Sparklines",
            0,
            "Sparklines are mini charts placed in single cells.",
        ),
    ];
}

/// What picking a choice does: something at once, or open what asks for
/// more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Do(QuickChoice),
    Ask(QuickFormat),
    /// Insert Chart, on what it recommends or on all types.
    Charts {
        recommended: bool,
    },
}

/// What stands for a choice on its page.
#[derive(Debug, Clone, Copy)]
enum Picture {
    /// Cells, three by three, some lit, with a mark on them.
    Cells(Lit, &'static str),
    Icon(Set, &'static str),
    /// The chart recommended at this place, drawn.
    Chart(usize),
}

/// Which cells of a picture are lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lit {
    Some,
    Rows,
    Last,
    Beside,
}

struct Item {
    label: &'static str,
    /// Its name to a screen reader and in its tooltip.
    said: SharedString,
    picture: Picture,
    pick: Pick,
    off: bool,
}

/// The callout, while it is open.
struct Open {
    block: QuickBlock,
    page: Page,
    charts: Vec<Recommended>,
    /// The first choice in sight.
    first: usize,
    /// The choice the pointer is on, the one the keys were on last, and
    /// the one the sheet is shown with.
    pointed: Option<usize>,
    held: Option<usize>,
    shown: Option<usize>,
    place: Option<(f32, f32)>,
    /// Just opened: the keys start on the first tab.
    opening: bool,
}

/// A state of the book, a sheet and cells selected on it.
type Asked = (u64, SheetId, CellRange);

pub(super) struct QuickUi {
    /// Options leaves the button on.
    pub(super) button: bool,
    open: Option<Open>,
    focus: FocusHandle,
    /// Whether the cells last asked about have the button.
    offered: Cell<Option<(Asked, bool)>>,
}

impl QuickUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            button: super::settings::quick_analysis_button(),
            open: None,
            focus: cx.focus_handle(),
            offered: Cell::new(None),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

fn format_item(format: QuickFormat) -> Item {
    use QuickFormat::*;
    let (lit, mark) = match format {
        DataBars => (Lit::Some, ""),
        ColorScale => (Lit::Rows, ""),
        IconSet => (Lit::Some, "\u{2191}"),
        GreaterThan => (Lit::Some, ">"),
        LessThan => (Lit::Some, "<"),
        EqualTo => (Lit::Some, "="),
        TextContains => (Lit::Some, "ab"),
        TopTenPercent => (Lit::Some, "%"),
        Duplicates => (Lit::Some, "2"),
        Unique => (Lit::Some, "1"),
        LastMonth => (Lit::Rows, "31"),
        LastWeek => (Lit::Rows, "7"),
        Yesterday => (Lit::Rows, "-1"),
        Clear => (Lit::Some, "\u{00D7}"),
    };
    let picture = match format {
        DataBars => Picture::Icon(Set::Fluent, "data_bar_vertical"),
        ColorScale => Picture::Icon(Set::Fluent, "color"),
        Clear => Picture::Icon(Set::Fluent, "eraser"),
        _ => Picture::Cells(lit, mark),
    };
    let pick = match format {
        GreaterThan | LessThan | EqualTo | TextContains => Pick::Ask(format),
        _ => Pick::Do(QuickChoice::Format(format)),
    };
    Item {
        label: format.label(),
        said: format.label().into(),
        picture,
        pick,
        off: false,
    }
}

fn total_item(total: QuickTotal, right: bool) -> Item {
    let mark = match total {
        QuickTotal::Sum => "\u{03A3}",
        QuickTotal::Average => "x\u{0304}",
        QuickTotal::Count => "#",
        QuickTotal::Percent => "%",
        QuickTotal::Running => "\u{2026}",
    };
    // Excel calls both of a pair the same, which says nothing of where
    // the totals go.
    let place = if right { "to the right" } else { "below" };
    Item {
        label: total.label(),
        said: format!("{} {place}", total.label()).into(),
        picture: Picture::Cells(if right { Lit::Beside } else { Lit::Last }, mark),
        pick: Pick::Do(QuickChoice::Total { total, right }),
        off: false,
    }
}

impl Open {
    fn items(&self) -> Vec<Item> {
        let made = |label: &'static str, icon: (Set, &'static str), choice| Item {
            label,
            said: label.into(),
            picture: Picture::Icon(icon.0, icon.1),
            pick: Pick::Do(choice),
            off: false,
        };
        match self.page {
            Page::Formatting => {
                let formats = self.block.formats();
                formats.into_iter().map(format_item).collect()
            }
            Page::Charts => {
                let more = !self.charts.is_empty();
                let label = if more { "More Charts" } else { "Insert Chart" };
                let last = Item {
                    label,
                    said: label.into(),
                    picture: Picture::Icon(Set::Fluent, "chart_multiple"),
                    pick: Pick::Charts { recommended: more },
                    off: false,
                };
                let charts = self.charts.iter().enumerate().map(|(i, c)| Item {
                    label: c.name,
                    said: format!("{}: {}", c.name, c.about).into(),
                    picture: Picture::Chart(i),
                    pick: Pick::Do(QuickChoice::Chart(i)),
                    off: false,
                });
                charts.chain([last]).collect()
            }
            Page::Totals => {
                let totals = self.block.totals();
                let of = |right| totals.iter().map(move |t| total_item(*t, right));
                of(false).chain(of(true)).collect()
            }
            Page::Tables => vec![
                made("Table", (Set::Fluent, "table"), QuickChoice::Table),
                made(
                    "Blank PivotTable",
                    (Set::Zcel, "pivot_table"),
                    QuickChoice::PivotTable,
                ),
            ],
            Page::Sparklines => [
                ("Line", "sparkline_line", SparklineKind::Line),
                ("Column", "sparkline_column", SparklineKind::Column),
                ("Win/Loss", "sparkline_win_loss", SparklineKind::WinLoss),
            ]
            .into_iter()
            .map(|(label, icon, kind)| Item {
                off: self.block.only_texts(),
                ..made(label, (Set::Zcel, icon), QuickChoice::Sparklines(kind))
            })
            .collect(),
        }
    }

    /// The last place the first choice in sight can have.
    fn last_first(&self) -> usize {
        self.items().len().saturating_sub(ACROSS)
    }

    /// Has choice `at` be in sight.
    fn reveal(&mut self, at: usize) {
        let last = self.last_first();
        let first = self.first.clamp((at + 1).saturating_sub(ACROSS), at);
        self.first = first.min(last);
    }

    fn turn(&mut self, page: Page) {
        self.page = page;
        (self.first, self.pointed, self.held) = (0, None, None);
    }
}

/// Cells three by three with a mark in their corner.
fn cells_picture(lit: Lit, mark: &'static str) -> Div {
    let color = |row: usize, col: usize| -> Option<Rgba> {
        match lit {
            Lit::Some => ((row + col) % 2 == 1).then(colors::brand_bg),
            Lit::Rows => (row != 1).then(colors::brand_bg),
            Lit::Last => (row == 2).then(colors::brand_bg),
            Lit::Beside => (col == 2).then(colors::brand_bg),
        }
    };
    let rows = (0..3).map(|row| {
        let cells = (0..3).map(|col| {
            div()
                .flex_1()
                .border_r_1()
                .border_b_1()
                .border_color(colors::fg3())
                .when_some(color(row, col), |d, c| d.bg(c))
        });
        div().flex().flex_1().children(cells.collect::<Vec<_>>())
    });
    div()
        .relative()
        .w(px(PICTURE.0))
        .h(px(PICTURE.1))
        .flex()
        .flex_col()
        .border_t_1()
        .border_l_1()
        .border_color(colors::fg3())
        .children(rows.collect::<Vec<_>>())
        .when(!mark.is_empty(), |d| {
            d.child(
                div()
                    .absolute()
                    .right(px(-5.))
                    .bottom(px(-6.))
                    .px(px(3.))
                    .border_1()
                    .border_color(colors::fg3())
                    .bg(colors::bg1())
                    .type_caption()
                    .text_color(colors::fg1())
                    .child(mark),
            )
        })
}

impl Workbook {
    pub(super) fn on_quick_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &QuickAnalysis, window, cx| {
            this.open_quick_analysis(window, cx);
        }))
    }

    /// Ctrl+Q, and a press of the button. An entry being typed goes on.
    fn open_quick_analysis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || self.state.editor().is_some() {
            return;
        }
        let Some(block) = self.state.quick_block() else {
            self.notice = Some(Notice::info(NO_DATA));
            cx.notify();
            return;
        };
        self.look(cx, |s| s.select_quick_block());
        let sheet = self.state.sheet();
        self.notice = None;
        self.quick.open = Some(Open {
            block,
            page: Page::Formatting,
            charts: self.state.book.recommended_charts(sheet, &[block.range]),
            first: 0,
            pointed: None,
            held: None,
            shown: None,
            place: None,
            opening: true,
        });
        // The callout shows the best few.
        if let Some(open) = &mut self.quick.open {
            open.charts.truncate(ACROSS - 1);
        }
        window.focus(&self.quick.focus, cx);
        cx.notify();
    }

    fn close_quick_analysis(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.end_preview();
        if self.quick.open.take().is_some() {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn pick_quick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.close_quick_analysis(window, cx);
        match pick {
            Pick::Do(choice) => {
                self.refusable_in_a_moment(cx, |s| s.quick_analysis(choice));
            }
            Pick::Ask(format) => {
                self.look(cx, |s| s.select_quick_body());
                let ask: Box<dyn gpui::Action> = match format {
                    QuickFormat::LessThan => Box::new(HighlightLessThan),
                    QuickFormat::EqualTo => Box::new(HighlightEqualTo),
                    QuickFormat::TextContains => Box::new(HighlightTextContains),
                    _ => Box::new(HighlightGreaterThan),
                };
                window.dispatch_action(ask, cx);
            }
            Pick::Charts { recommended } => {
                let page = (!recommended).then_some(ChartPage::Type(ChartType::Column));
                self.open_insert_chart(page, window, cx);
            }
        }
    }

    /// Before a frame is drawn: has the sheet shown as the choice pointed
    /// at makes it, or else the one the keys are on.
    pub(super) fn settle_quick_analysis(&mut self, window: &Window) {
        let Some(open) = &mut self.quick.open else {
            return;
        };
        let items = open.items();
        let held = self.dialog_keys.held().and_then(|(id, _)| {
            let ElementId::NamedChild(_, name) = id else {
                return None;
            };
            items.iter().position(|i| i.said == name)
        });
        if held != open.held {
            open.held = held;
            if let Some(at) = held {
                open.reveal(at);
            }
        }
        let wanted = open.pointed.or(held).filter(|at| *at < items.len());
        if wanted == open.shown && self.state.is_previewing() == wanted.is_some() {
            return;
        }
        if wanted == open.shown && wanted.is_some() {
            // It could not be shown, or another window's change ended it.
            return;
        }
        open.shown = wanted;
        self.state.end_preview();
        let choice = match wanted.map(|at| (items[at].pick, items[at].off)) {
            // Excel shows nothing of a PivotTable, which has a new sheet.
            Some((Pick::Do(choice), false)) if choice != QuickChoice::PivotTable => choice,
            _ => return,
        };
        #[cfg(test)]
        let run = CalcRun::new();
        #[cfg(not(test))]
        let run = CalcRun::lasting(PREVIEW);
        let shown = run.watch(|| self.state.preview_of(|s| s.quick_analysis(choice)));
        if let Some(mut shown) = shown {
            shown.widen_for_entries(|n, format, system, style, room| {
                super::entry_width(n, format, system, style, room, window)
            });
            self.state.show_preview(shown);
        }
    }

    /// The button at the cells selected, when no other is there.
    pub(super) fn quick_button_at(&self) -> Option<CellRange> {
        let dragging = !matches!(self.drag, super::Drag::None);
        if !self.quick.button || dragging || self.is_calculating() {
            return None;
        }
        if let Some(open) = &self.quick.open {
            return Some(open.block.range);
        }
        if self.is_modal() {
            return None;
        }
        let range = self.state.selection();
        let of = (self.state.revision(), self.state.sheet(), range);
        // Asked at every frame, and a long selection takes a while to be
        // found empty. What else decides it is looked up at once.
        if self.quick.offered.get() == Some((of, false)) {
            return None;
        }
        let at = self.state.quick_button_at();
        if !self.state.several_areas() && self.state.editor().is_none() {
            self.quick.offered.set(Some((of, at.is_some())));
        }
        at
    }

    pub(super) fn analysis_button(&self, area: (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let range = self.quick_button_at()?;
        let (left, top, side) = self.helper_place(range, area)?;
        let open = self.quick.is_open();
        let button = Access::new(Role::Button, "Quick Analysis")
            .popup(HasPopup::Dialog)
            .expanded(open)
            .apply(div().id("quick-analysis-button"))
            .cursor_pointer()
            .child(sheet_look::quick_button(side));
        let press: Press = Rc::new(|this, window, cx| this.open_quick_analysis(window, cx));
        let button = on_expand(button, open, cx, press).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.open_quick_analysis(window, cx);
            }),
        );
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .occlude()
                .child(controls::tooltip(button, "Quick Analysis (Ctrl+Q)")),
        )
    }

    /// Where the callout goes: under the button, or over it where there is
    /// no room under it.
    fn quick_place(&self, range: CellRange, window: &Window) -> (f32, f32) {
        let view = self.state.pane_bounds(self.state.active_pane());
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        let window = window.viewport_size();
        let (wide, high) = (f32::from(window.width), f32::from(window.height));
        let floor = self.grid_top();
        // With the corner out of sight, in the middle.
        let (x, top, bottom) = match self.helper_place(range, (view.width, view.height)) {
            Some((left, top, side)) => {
                let top = dy + floor + header_h + top;
                let middle = dx + self.grid_left() + header_w + left + side / 2.;
                (middle, top, top + side)
            }
            None => (wide / 2., floor + ROOM, floor + ROOM),
        };
        let left = (x - SIZE.0 / 2.).min(wide - SIZE.0 - ROOM).max(ROOM);
        let y = match bottom + ROOM + SIZE.1 > high {
            true => (top - ROOM - SIZE.1).max(floor.min(high - SIZE.1)),
            false => bottom + ROOM,
        };
        (left, y.max(0.))
    }

    pub(super) fn render_quick_analysis(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let range = self.quick.open.as_ref()?.block.range;
        let place = self.quick_place(range, window);
        let open = self.quick.open.as_mut()?;
        // It stays where it opened, whatever the sheet is shown as.
        let (left, top) = *open.place.get_or_insert(place);
        let (page, first) = (open.page, open.first);
        let opening = std::mem::take(&mut open.opening);
        let items = open.items();
        let (_, _, _, about) = Page::ALL[page as usize];

        let tabs = Page::ALL.map(|(of, name, letter, _)| quick_tab(of, name, letter, page, cx));
        dialog::join_radios(&Page::ALL.map(|(of, ..)| tab_id(of)));
        if opening {
            self.dialog_keys.start_on(tab_id(page));
            // Drawn again, with the focus where it now is.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
        let strip = Access::new(Role::TabList, "Quick Analysis").apply(div().id("quick-tabs"));
        let strip = strip.flex().gap_2().children(tabs);

        let count = items.len();
        let mut cells = Vec::new();
        for (at, item) in items.into_iter().enumerate() {
            cells.push((at, item));
        }
        let gallery = widgets::gallery(Page::ALL[page as usize].1, || {
            let cell = |(at, item)| self.quick_cell(at, item, count, window, cx);
            cells.into_iter().map(cell).collect()
        });
        let step = CELL.0 + GAP;
        let shown = div()
            .relative()
            .overflow_hidden()
            .w(px(ACROSS as f32 * step))
            .h(px(CELL.1))
            .child(
                gallery
                    .absolute()
                    .top_0()
                    .left(px(-(first as f32) * step))
                    .w(px(count as f32 * step))
                    .flex_nowrap()
                    .gap(px(GAP)),
            );
        let more = count > ACROSS;
        let row = div()
            .flex()
            .items_center()
            .when(more, |d| d.child(quick_arrow(false, first == 0, cx)))
            .child(shown)
            .when(more, |d| {
                d.child(quick_arrow(true, first + ACROSS >= count, cx))
            });

        let callout = dialog::surface("quick-analysis", cx);
        let callout = Access::new(Role::Dialog, "Quick Analysis")
            .apply(callout)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.quick.focus)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(SIZE.0))
            .h(px(SIZE.1))
            .occlude()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke_accessible())
            .radius_medium()
            .elevation(tokens::SHADOW16)
            .type_body()
            .text_color(colors::fg1())
            .child(strip)
            .child(row)
            .child(div().type_caption().text_color(colors::fg2()).child(about))
            // A letter alone turns to its page, as in Excel.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let key = &event.keystroke;
                let m = &key.modifiers;
                if m.control || m.platform || m.shift || m.function {
                    return;
                }
                let page = Page::ALL.into_iter().find(|(_, name, letter, _)| {
                    name[*letter..*letter + 1].eq_ignore_ascii_case(&key.key)
                });
                if let (Some((page, ..)), Some(open)) = (page, &mut this.quick.open) {
                    open.turn(page);
                    this.dialog_keys.start_on(tab_id(page));
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.dialog_space(window, cx);
            }))
            .on_action(cx.listener(|this, _: &QuickAnalysis, window, cx| {
                this.close_quick_analysis(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_quick_analysis(window, cx);
            }));
        let layer = div().absolute().top_0().left_0().size_full();
        // A click outside it closes it, as a list.
        let backdrop = dialog::backdrop(cx, Self::close_quick_analysis);
        Some(layer.child(backdrop).child(callout))
    }

    /// Choice `at` of the page's `count`.
    fn quick_cell(
        &self,
        at: usize,
        item: Item,
        count: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picture = match item.picture {
            Picture::Cells(lit, mark) => cells_picture(lit, mark).into_any_element(),
            Picture::Icon(set, name) => {
                chrome::icon_of(set, name, 28., colors::fg1()).into_any_element()
            }
            Picture::Chart(at) => self.quick_chart(at, window).into_any_element(),
        };
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .pt_2()
            .child(div().h(px(32.)).flex().items_center().child(picture))
            .child(
                div()
                    .w_full()
                    .type_caption()
                    .text_center()
                    .child(item.label),
            );
        if item.off {
            let id = SharedString::from(format!("quick-off: {}", item.said));
            return Access::new(Role::ListBoxOption, item.said)
                .disabled(true)
                .apply(div().id(id))
                .flex_none()
                .w(px(CELL.0))
                .h(px(CELL.1))
                .opacity(0.4)
                .child(content)
                .into_any_element();
        }
        let pick = item.pick;
        widgets::gallery_cell(
            item.said,
            false,
            count,
            content,
            cx,
            move |this, window, cx| {
                this.pick_quick(pick, window, cx);
            },
        )
        .w(px(CELL.0))
        .h(px(CELL.1))
        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
            let Some(open) = &mut this.quick.open else {
                return;
            };
            if *on {
                open.pointed = Some(at);
            } else if open.pointed == Some(at) {
                open.pointed = None;
            }
            cx.notify();
        }))
        .into_any_element()
    }

    /// The chart recommended at `at`, small.
    fn quick_chart(&self, at: usize, window: &Window) -> Div {
        // Laid out larger than it is drawn, for its parts to have room.
        const SCALE: f32 = 0.16;
        let size = (PICTURE.0 * 1.35 / SCALE, PICTURE.1 * 1.3 / SCALE);
        let open = self.quick.open.as_ref();
        match open.and_then(|open| open.charts.get(at)) {
            Some(chart) => self.small_chart(&chart.chart, size, SCALE, window),
            None => div(),
        }
    }
}

fn tab_id(page: Page) -> ElementId {
    ElementId::from(("quick-tab", page as usize))
}

/// The tab of a page, the letter that turns to it underlined.
fn quick_tab(
    of: Page,
    name: &'static str,
    letter: usize,
    page: Page,
    cx: &mut Context<Workbook>,
) -> Stateful<Div> {
    let selected = of == page;
    let turn: Press = Rc::new(move |this: &mut Workbook, _, cx| {
        if let Some(open) = &mut this.quick.open {
            open.turn(of);
        }
        cx.notify();
    });
    let id = tab_id(of);
    let kind = Kind::Radio {
        chosen: selected,
        group: None,
    };
    let (focused, stop) = stop_with(&id, kind, false, turn.clone(), Extra::default());
    let el = Access::new(Role::Tab, name)
        .selected(selected)
        .current(focused)
        .apply(div().id(id));
    let el = revealed(pressed(el, &stop, cx, turn), focused);
    controls::focus_ring(el, focused)
        .h(px(24.))
        .px_1()
        .flex()
        .items_center()
        .cursor_pointer()
        .border_b_2()
        .border_color(match selected {
            true => colors::brand_stroke().into(),
            false => gpui::transparent_black(),
        })
        .when(selected, |d| d.type_body_strong())
        .hover(|d| d.bg(colors::bg1_hover()))
        .child(controls::underlined(name, Some(letter)))
}

/// The arrow beside the choices that brings the next one in sight.
fn quick_arrow(right: bool, off: bool, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let (name, icon) = match right {
        true => ("Later choices", "chevron_right"),
        false => ("Earlier choices", "chevron_left"),
    };
    let step: Press = Rc::new(move |this: &mut Workbook, _, cx| {
        if let Some(open) = &mut this.quick.open {
            open.first = match right {
                true => (open.first + 1).min(open.last_first()),
                false => open.first.saturating_sub(1),
            };
        }
        cx.notify();
    });
    let el = Access::new(Role::Button, name)
        .disabled(off)
        .apply(div().id(name));
    let color = if off {
        colors::fg_disabled()
    } else {
        colors::fg1()
    };
    let el = el
        .w(px(ARROW_W))
        .h(px(CELL.1))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .child(chrome::icon(icon, 16., color));
    if off {
        return el;
    }
    on_press(el, cx, step.clone())
        .cursor_pointer()
        .hover(|d| d.bg(colors::bg1_hover()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                step(this, window, cx);
            }),
        )
}

#[cfg(test)]
#[path = "quick_analysis_tests.rs"]
mod tests;
