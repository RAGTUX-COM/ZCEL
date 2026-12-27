//! Insert > Symbol: the characters of a font by subset, the symbols used
//! last and the special characters, as in Excel's dialog. What is
//! inserted goes at the caret of the cell being edited, or of the text of
//! a shape; a cell that is not edited yet is, with the caret at its end.
//! The dialog stays open for more. What is lit and where the keys go is
//! in `symbol/chart.rs`.

mod chart;

use std::cell::Cell;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Bounds, ClickEvent, Context, Div, FocusHandle, InteractiveElement, MouseButton, MouseDownEvent,
    MouseMoveEvent, Pixels, ScrollDelta, ScrollEvent, SharedString, Stateful, Window, actions,
    canvas, div, prelude::*, px,
};
use zcel_core::{FontFamily, TextBuffer};
use zcel_io::FontBook;
use zcel_io::characters::FontCharacters;

use self::chart::{COLUMNS, Chart, Code, Move, ROWS, SPECIAL, Used};
use super::a11y_shell::{Access, on_press};
use super::text_input::TextTarget;
use super::{
    Cancel, End, Home, MoveDown, MoveLeft, MoveRight, MoveUp, PageDown, PageUp, Workbook, colors,
    controls, dialog, settings, styling, widgets,
};

actions!(
    zcel,
    [
        /// Open the Symbol dialog.
        InsertSymbol,
    ]
);

const DIALOG_CONTEXT: &str = "SymbolDialog";
/// A character of the chart, and its sign, in pixels.
const CELL: (f32, f32) = (31., 32.);
const SIGN: f32 = 18.;
const TRACK_W: f32 = 12.;
const CHART_W: f32 = CELL.0 * COLUMNS as f32;
const DIALOG_W: f32 = CHART_W + TRACK_W + 58.;
const PAGE_H: f32 = 330.;
/// The first font of the list: the text's own.
const NORMAL_TEXT: &str = "(normal text)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Symbols,
    Special,
}

struct SymbolDialog {
    page: Page,
    fonts: Rc<[SharedString]>,
    font: usize,
    chart: Chart,
    /// The character to light once the font's are read.
    wanted: char,
    code: TextBuffer,
    from: Code,
    special: usize,
    /// Something was inserted: Cancel is Close.
    inserted: bool,
}

impl SymbolDialog {
    /// The font chosen, unless it is the text's own.
    fn chosen(&self) -> Option<&str> {
        let font = self.fonts.get(self.font)?;
        (self.font > 0).then_some(font.as_ref())
    }

    /// The font whose characters mean nothing in Unicode, when the one
    /// chosen is such.
    fn symbol_font(&self) -> Option<&str> {
        self.chosen().filter(|_| self.chart.symbol())
    }

    /// Writes the code of the lit character in its box.
    fn fill_code(&mut self) {
        if let Some(c) = self.chart.lit() {
            self.wanted = c;
            self.code = TextBuffer::new(self.from.of(c, self.chart.symbol()));
            self.code.select_all();
        }
    }
}

pub(super) struct SymbolUi {
    dialog: Option<SymbolDialog>,
    recent: Option<Vec<Used>>,
    /// Where the track of the chart's scroll bar is.
    track: Rc<Cell<Bounds<Pixels>>>,
    scrolled: f32,
    pub(super) focus: FocusHandle,
}

impl SymbolUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            dialog: None,
            recent: None,
            track: Rc::default(),
            scrolled: 0.,
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.dialog.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.dialog.as_mut().map(|d| &mut d.code)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.dialog.as_ref().map(|d| &d.code)
    }

    fn recent(&mut self) -> &mut Vec<Used> {
        self.recent
            .get_or_insert_with(|| chart::read_recent(settings::recent_symbols().as_deref()))
    }
}

/// A row of the special characters: its sign and its name.
fn special_row(at: usize, selected: bool, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let (name, c) = SPECIAL[at];
    let choose = move |this: &mut Workbook, cx: &mut Context<Workbook>| {
        this.edit_symbols(cx, |d| d.special = at);
    };
    let el = dialog::option(div(), at, name, selected, false, cx, move |wb, _, cx| {
        choose(wb, cx);
    });
    let el = on_press(el, cx, Rc::new(move |wb, _, cx| choose(wb, cx)));
    let sign = div().w(px(56.)).flex_none().text_center();
    controls::list_row(el, selected, false)
        .child(sign.child(chart::sign_of(c)))
        .child(name)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                choose(this, cx);
                if event.click_count == 2 {
                    this.insert_symbol(window, cx);
                }
            }),
        )
}

impl Workbook {
    pub(super) fn symbol_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertSymbol, window, cx| {
            this.open_symbols(window, cx);
        }))
    }

    fn open_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        if self.is_modal() {
            return;
        }
        // Into a selected shape, as typing goes.
        if self.typing_shape().is_none()
            && self.state.editor().is_none()
            && let Some(id) = self.state.selected_drawing().map(|d| d.id)
            && self.state.takes_text(id)
        {
            self.type_in_shape(id, None, window, cx);
        }
        let listed = self.list_fonts(&zcel_core::CellStyle::default(), cx);
        let mut fonts = vec![SharedString::from(NORMAL_TEXT)];
        fonts.extend(listed.iter().cloned());
        let own = self.symbols.recent().iter().find(|r| r.1.is_none());
        let wanted = own.map_or('\u{20AC}', |r| r.0);
        self.symbols.dialog = Some(SymbolDialog {
            page: Page::Symbols,
            fonts: fonts.into(),
            font: 0,
            chart: Chart::default(),
            wanted,
            code: TextBuffer::new(""),
            from: Code::Unicode,
            special: 0,
            inserted: false,
        });
        self.symbols.scrolled = 0.;
        self.dialog_keys.enter_field();
        window.focus(&self.symbols.focus, cx);
        self.read_symbols(window, cx);
    }

    /// The font text typed now is in.
    fn text_family(&self) -> String {
        if self.typing_shape().is_some() {
            return self.state.book.shape_theme().minor.clone();
        }
        let typed = self.state.entry_font().and_then(|f| f.family);
        let state = &self.state;
        let cell = || {
            state
                .book
                .style_at(state.sheet(), state.active())
                .font_family
        };
        let family = typed.or_else(cell);
        let family = family.unwrap_or(state.book.default_font().family);
        family.name().to_owned()
    }

    /// Reads the characters of the font chosen, off the UI thread: the
    /// first time every font there is may have to be found.
    fn read_symbols(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(d) = &self.symbols.dialog else {
            return;
        };
        let at = d.font;
        let family = d.chosen().map_or_else(|| self.text_family(), str::to_owned);
        let family = styling::shown_name(&family).to_string();
        let read = cx.background_executor().spawn(async move {
            let fonts = FontBook::system();
            // A font whose file is not found has the letters of one that
            // stands in for it.
            fonts
                .characters(&family)
                .or_else(|| fonts.characters("Arial"))
        });
        cx.spawn_in(window, async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |wb, cx| wb.symbols_read(at, found, cx));
        })
        .detach();
    }

    fn symbols_read(&mut self, font: usize, found: Option<FontCharacters>, cx: &mut Context<Self>) {
        let Some(d) = self.symbols.dialog.as_mut().filter(|d| d.font == font) else {
            return;
        };
        let found = found.unwrap_or_else(|| FontCharacters {
            characters: (' '..='~').chain('\u{A0}'..='\u{FF}').collect(),
            symbol: false,
        });
        d.chart = Chart::new(found, Some(d.wanted));
        d.fill_code();
        cx.notify();
    }

    fn close_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.symbols.dialog = None;
        let back = match self.typing_shape() {
            Some(_) => self.shape_tools.text_focus.clone(),
            None => self.focus.clone(),
        };
        window.focus(&back, cx);
        cx.notify();
    }

    fn edit_symbols(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SymbolDialog)) {
        if let Some(d) = &mut self.symbols.dialog {
            f(d);
            cx.notify();
        }
    }

    /// The code was typed in: its character is lit, if the font has it.
    pub(super) fn symbol_code_typed(&mut self) {
        if let Some(d) = &mut self.symbols.dialog
            && let Some(c) = d.from.read(d.code.text(), d.chart.symbol())
            && d.chart.light(c)
        {
            d.wanted = c;
        }
    }

    fn choose_symbol_font(&mut self, font: usize, window: &Window, cx: &mut Context<Self>) {
        self.edit_symbols(cx, |d| d.font = font);
        self.read_symbols(window, cx);
    }

    /// A symbol used before: its font is chosen and it is lit.
    fn choose_recent(&mut self, used: &Used, window: &Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.symbols.dialog else {
            return;
        };
        let (c, _) = chart::held(used);
        let font = &used.1;
        let place = font.as_deref().map_or(Some(0), |font| {
            d.fonts.iter().position(|f| f.eq_ignore_ascii_case(font))
        });
        d.wanted = c;
        match place {
            Some(font) if font != d.font => self.choose_symbol_font(font, window, cx),
            _ => {
                d.chart.light(c);
                d.fill_code();
                cx.notify();
            }
        }
    }

    /// Insert: puts the character lit, or the special one chosen, in the
    /// text being edited.
    fn insert_symbol(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.symbols.dialog else {
            return;
        };
        let (c, font) = match d.page {
            Page::Special => (Some(SPECIAL[d.special].1), None),
            Page::Symbols => (d.chart.lit(), d.chosen().map(str::to_owned)),
        };
        let Some(c) = c else {
            return;
        };
        let used = chart::mapped(c, d.symbol_font().is_some());
        let symbols = d.page == Page::Symbols;
        if self.typing_shape().is_some() {
            // The text of a shape is typed in one font.
            self.edit_shape_text(cx, |b| b.insert(&c.to_string()));
        } else {
            let family = font.as_deref().map(FontFamily::named);
            let mut done = false;
            self.apply(cx, |s| done = s.insert_symbol(c, family));
            if !done {
                return;
            }
        }
        if symbols {
            let recent = self.symbols.recent();
            chart::remember(recent, (used, font));
            settings::set_recent_symbols(&chart::write_recent(recent));
        }
        self.edit_symbols(cx, |d| d.inserted = true);
    }

    fn move_symbol(&mut self, step: Move, cx: &mut Context<Self>) {
        // Only on the chart: elsewhere the keys are the boxes'.
        if self.focused_stop_kind() != Some(super::dialog_keys::Kind::Chart) {
            cx.propagate();
            return;
        }
        self.edit_symbols(cx, |d| {
            d.chart.step(step);
            d.fill_code();
        });
    }

    fn scroll_symbols(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let rows = match event.delta {
            ScrollDelta::Lines(p) => p.y,
            ScrollDelta::Pixels(p) => f32::from(p.y) / CELL.1,
        };
        let moved = self.symbols.scrolled - rows;
        self.symbols.scrolled = moved.fract();
        let by = moved.trunc() as isize;
        self.edit_symbols(cx, |d| {
            let top = d.chart.rows().1;
            d.chart.scroll_to(top.saturating_add_signed(by));
        });
    }

    /// The track of the scroll bar was pressed at `y`: the rows there
    /// show.
    fn drag_symbols(&mut self, y: Pixels, cx: &mut Context<Self>) {
        let track = self.symbols.track.get();
        let along = (y - track.top()) / track.size.height.max(px(1.));
        self.edit_symbols(cx, |d| {
            let rows = d.chart.rows().0 as f32;
            let top = along * rows - ROWS as f32 / 2.;
            d.chart.scroll_to(top.max(0.) as usize);
        });
    }

    /// The dialog over its backdrop.
    pub(super) fn render_symbols(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let recent = self.symbols.recent().clone();
        let d = self.symbols.dialog.as_ref()?;
        let tabs = [
            ("&Symbols", Page::Symbols),
            ("S&pecial Characters", Page::Special),
        ];
        let tabs = tabs.map(|(name, page)| {
            let name = name.replace('&', "");
            widgets::tab(name, d.page == page, cx, move |this, _, cx| {
                this.edit_symbols(cx, |d| d.page = page);
            })
        });
        let strip = widgets::tabs("Symbol pages", tabs);
        let body = match d.page {
            Page::Symbols => self.symbols_page(d, &recent, window, cx),
            Page::Special => Self::special_page(d, cx),
        };
        let close = if d.inserted { "Close" } else { "Cancel" };
        let buttons = dialog::buttons([
            dialog::default_button("&Insert", cx, Self::insert_symbol),
            dialog::button(close, cx, Self::close_symbols),
        ]);
        let panel = dialog::panel("Symbol", DIALOG_W, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.symbols.focus)
            .child(strip)
            .child(widgets::page().h(px(PAGE_H)).p_3().child(body))
            .child(buttons)
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_symbols(window, cx);
            }));
        let panel = Self::chart_keys(panel, cx);
        let layer = div().absolute().top_0().left_0().size_full();
        Some(
            layer
                .child(dialog::modal_backdrop(cx))
                .child(self.text_keys(panel, TextTarget::Symbol, cx)),
        )
    }

    /// The keys of the chart, which pass on what is not its.
    fn chart_keys(panel: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        macro_rules! moves {
            ($el:expr, { $($action:ty => $step:expr),* $(,)? }) => {
                $el$(.on_action(cx.listener(|this, _: &$action, _, cx| {
                    this.move_symbol($step, cx);
                })))*
            };
        }
        moves!(panel, {
            MoveLeft => Move::Left,
            MoveRight => Move::Right,
            MoveUp => Move::Up,
            MoveDown => Move::Down,
            PageUp => Move::PageUp,
            PageDown => Move::PageDown,
            Home => Move::Home,
            End => Move::End,
        })
    }

    fn symbols_page(
        &self,
        d: &SymbolDialog,
        recent: &[Used],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = || div().flex().items_center().gap_2();
        let font = row().child(dialog::label("&Font:")).child(widgets::combo(
            "Font:",
            &d.fonts,
            Some(d.font),
            &[],
            190.,
            cx,
            |this, font, window, cx| this.choose_symbol_font(font, window, cx),
        ));
        let (subsets, subset) = d.chart.subsets();
        let mut top = div().flex().justify_between().child(font);
        if !subsets.is_empty() {
            let subsets: Vec<SharedString> = subsets.into_iter().map(SharedString::from).collect();
            let combo = row().child(dialog::label("S&ubset:")).child(widgets::combo(
                "Subset:",
                &subsets,
                subset,
                &[],
                200.,
                cx,
                |this, subset, _, cx| {
                    this.edit_symbols(cx, |d| {
                        d.chart.show_subset(subset);
                        d.fill_code();
                    });
                },
            ));
            top = top.child(combo);
        }
        let name = d
            .chart
            .lit()
            .map_or_else(String::new, |c| chart::name_of(c, d.symbol_font()));
        let said = Access::new(Role::Label, name.clone())
            .apply(div().id("symbol-name"))
            .child(SharedString::from(name));
        let title = match d.chart.symbol() {
            true => "Font:",
            false => "Unicode name:",
        };
        let name = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(title)
            .child(said.truncate());
        let code = self.dialog_field(
            TextTarget::Symbol,
            "Character code:",
            d.code.text(),
            true,
            false,
            window,
            cx,
            |_, _, _| {},
        );
        // Each label is made just before its control: Alt and its letter
        // go there.
        let code = div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .child(dialog::label("&Character code:"))
            .child(code.w(px(56.)));
        let from: Vec<SharedString> = Code::names(d.chart.symbol()).map(SharedString::from).into();
        let place = Code::ALL.iter().position(|c| *c == d.from);
        let from = row().child(dialog::label("fro&m:")).child(widgets::combo(
            "from:",
            &from,
            place,
            &[],
            134.,
            cx,
            |this, i, _, cx| {
                this.edit_symbols(cx, |d| {
                    d.from = Code::ALL[i];
                    d.fill_code();
                });
            },
        ));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(top)
            .child(self.symbol_chart(d, cx))
            .child(dialog::label("&Recently used symbols:"))
            .child(Self::recent_symbols(recent, &self.text_family(), cx))
            .child(
                div()
                    .mt_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(name)
                    .child(code)
                    .child(from),
            )
    }

    /// The box of a character: its sign in its font.
    fn symbol_box(el: Stateful<Div>, sign: char, family: &str) -> Stateful<Div> {
        el.w(px(CELL.0))
            .h(px(CELL.1))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .border_r_1()
            .border_b_1()
            .border_color(colors::stroke1())
            .font_family(styling::shown_name(family))
            .text_size(px(SIGN))
            .child(SharedString::from(sign.to_string()))
    }

    /// The rows of the chart that show, one stop of the keyboard, and the
    /// bar that scrolls them.
    fn symbol_chart(&self, d: &SymbolDialog, cx: &mut Context<Self>) -> Div {
        let symbol = d.chart.symbol();
        let own = self.text_family();
        let family = d.chosen().unwrap_or(&own).to_owned();
        let named = d.symbol_font().map(str::to_owned);
        let (chart, focused) = widgets::chart("Characters", cx, |this, window, cx| {
            this.insert_symbol(window, cx);
        });
        let cells = d.chart.shown().map(|(at, c, lit)| {
            let cell = Access::new(Role::ListBoxOption, chart::name_of(c, named.as_deref()))
                .selected(lit)
                .current(lit && focused)
                .apply(div().id(("symbol", at)));
            Self::symbol_box(cell, chart::mapped(c, symbol), &family)
                .when(lit, |d| {
                    d.bg(colors::brand_bg()).text_color(colors::fg_on_brand())
                })
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    this.edit_symbols(cx, |d| {
                        d.chart.light_at(at);
                        d.fill_code();
                    });
                    if event.click_count() == 2 {
                        this.insert_symbol(window, cx);
                    }
                }))
        });
        let cells: Vec<_> = cells.collect();
        let chart = chart
            .w(px(CHART_W + 1.))
            .h(px(CELL.1 * ROWS as f32 + 1.))
            .flex_none()
            .flex()
            .flex_wrap()
            .content_start()
            .border_l_1()
            .border_t_1()
            .border_color(colors::stroke1())
            .children(cells)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                this.scroll_symbols(event, cx);
            }));
        div()
            .flex()
            .gap_1()
            .child(chart)
            .children(self.symbol_track(d, cx))
    }

    /// The scroll bar of the chart, when it has more rows than show. The
    /// keys go over the chart without it.
    fn symbol_track(&self, d: &SymbolDialog, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (rows, top) = d.chart.rows();
        if rows <= ROWS {
            return None;
        }
        let high = CELL.1 * ROWS as f32;
        let thumb = (high * ROWS as f32 / rows as f32).max(16.);
        let from = (high - thumb) * top as f32 / (rows - ROWS) as f32;
        let bounds = self.symbols.track.clone();
        let measure = canvas(move |b, _, _| bounds.set(b), |_, (), _, _| {});
        let track = div()
            .id("symbol-track")
            .relative()
            .w(px(TRACK_W))
            .h(px(high))
            .child(measure.absolute().size_full())
            .child(
                div()
                    .absolute()
                    .top(px(from))
                    .left(px(3.))
                    .w(px(6.))
                    .h(px(thumb))
                    .rounded_full()
                    .bg(colors::stroke_accessible()),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    this.drag_symbols(event.position.y, cx);
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_symbols(event.position.y, cx);
                }
            }));
        Some(track)
    }

    fn recent_symbols(recent: &[Used], own: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let cells = || {
            let cell = |used: &Used| {
                let (c, symbol) = chart::held(used);
                let font = used.1.as_deref();
                let name = chart::name_of(c, font.filter(|_| symbol));
                let family = font.unwrap_or(own).to_owned();
                let used = used.clone();
                let el = widgets::text_cell(name, false, COLUMNS, cx, move |this, window, cx| {
                    this.choose_recent(&used, window, cx);
                });
                Self::symbol_box(el, chart::mapped(c, symbol), &family).into_any_element()
            };
            recent.iter().map(cell).collect()
        };
        widgets::gallery("Recently used symbols", cells)
            .gap_0()
            .flex_nowrap()
            .border_l_1()
            .border_t_1()
            .border_color(colors::stroke1())
            .w(px(CHART_W + 1.))
    }

    fn special_page(d: &SymbolDialog, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("&Character:");
        let list = widgets::list_box("Character", PAGE_H - 56.);
        let rows = (0..SPECIAL.len()).map(|at| special_row(at, d.special == at, cx));
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label)
            .child(list.children(rows))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    /// The dialog over a new workbook, its chart that of a font of a few
    /// characters whatever the machine has.
    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| window.focus(&wb.focus, cx));
        vcx.run_until_parked();
        show(&wb, vcx);
        (wb, vcx)
    }

    fn show(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) {
        vcx.dispatch_action(InsertSymbol);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, cx| {
            let latin = (' '..='~').chain('\u{A0}'..='\u{FF}');
            let found = FontCharacters {
                characters: latin.chain(['\u{20AC}', '\u{2122}']).collect(),
                symbol: false,
            };
            // The machine's own font was read first, and one without the
            // character wanted has put its first in that one's place.
            let own = wb.symbols.recent().iter().find(|r| r.1.is_none());
            let wanted = own.map_or('\u{20AC}', |r| r.0);
            wb.symbols.dialog.as_mut().unwrap().wanted = wanted;
            wb.symbols_read(0, Some(found), cx);
        });
        vcx.run_until_parked();
    }

    /// The names a screen reader is told of what the last frame drew.
    fn said() -> Vec<String> {
        let seen = seen::last_frame().into_iter();
        seen.map(|a| a.label.to_string()).collect()
    }

    fn assert_said(wanted: &[&str]) {
        let names = said();
        for name in wanted {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
    }

    fn a1() -> CellRef {
        "A1".parse().unwrap()
    }

    #[gpui::test]
    fn a_symbol_goes_into_the_cell_and_the_dialog_stays(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        assert_said(&[
            "Symbol",
            "Symbols",
            "Special Characters",
            "Font",
            "Subset",
            "Characters",
            "Recently used symbols",
            "Euro Sign",
            "Character code",
            "from",
            "Insert",
            "Cancel",
        ]);
        wb.update_in(vcx, |wb, window, cx| {
            wb.insert_symbol(window, cx);
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "\u{20AC}");
            // The code typed lights its character.
            wb.symbols.dialog.as_mut().unwrap().code = TextBuffer::new("e9");
            wb.symbol_code_typed();
            wb.insert_symbol(window, cx);
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "\u{20AC}\u{E9}");
            assert_eq!(wb.symbols.recent()[0], ('\u{E9}', None));
            assert_eq!(wb.symbols.recent()[1], ('\u{20AC}', None));
        });
        vcx.run_until_parked();
        assert_said(&["Close", "Latin Small Letter E With Acute"]);
        // Escape closes the dialog, not the entry, which goes on.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| assert!(!wb.symbols.is_open()));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            let s = &mut wb.state;
            assert_eq!(s.input(a1()).as_deref(), Some("\u{20AC}\u{E9}"));
            s.undo();
            assert_eq!(s.input(a1()), None);
        });
    }

    #[gpui::test]
    fn an_entry_in_progress_takes_it_at_its_caret(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.simulate_keystrokes("escape");
        wb.update_in(vcx, |wb, _, cx| {
            wb.apply(cx, |s| {
                s.type_text("5 10");
                s.edit_text(|b| b.move_to(1, false));
            });
        });
        show(&wb, vcx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_symbols(cx, |d| {
                d.page = Page::Special;
                d.special = SPECIAL.iter().position(|s| s.0 == "En Dash").unwrap();
            });
            let recent = wb.symbols.recent().clone();
            wb.insert_symbol(window, cx);
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "5\u{2013} 10");
            // Special characters are not among the symbols used last.
            assert_eq!(*wb.symbols.recent(), recent);
        });
        vcx.run_until_parked();
        assert_said(&["Character", "Em Dash", "Pop Directional Formatting"]);
    }

    #[gpui::test]
    fn the_arrows_go_over_the_chart_and_space_inserts(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        // To the chart with Shift+Tab from the code.
        for _ in 0..20 {
            let on = wb.update_in(vcx, |wb, _, _| wb.focused_stop_kind());
            if on == Some(crate::workbook::dialog_keys::Kind::Chart) {
                break;
            }
            vcx.simulate_keystrokes("shift-tab");
            vcx.run_until_parked();
        }
        vcx.simulate_keystrokes("home right right");
        vcx.run_until_parked();
        assert_said(&["Quotation Mark"]);
        vcx.simulate_keystrokes("down space");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            assert_eq!(wb.state.editor().unwrap().buffer.text(), "2");
        });
    }

    #[gpui::test]
    fn a_font_of_symbols_gives_its_own_character_in_that_font(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.edit_symbols(cx, |d| {
                d.fonts = vec![SharedString::from(NORMAL_TEXT), "Wingdings".into()].into();
                d.font = 1;
                d.wanted = '\u{FC}';
            });
            let found = FontCharacters {
                characters: (' '..='~').chain('\u{A1}'..='\u{FF}').collect(),
                symbol: true,
            };
            wb.symbols_read(1, Some(found), cx);
            wb.insert_symbol(window, cx);
            assert!(wb.state.commit());
            let sheet = wb.state.sheet();
            let rich = wb.state.book.rich_text(sheet, a1());
            let style = wb.state.book.style_at(sheet, a1());
            let run = rich.and_then(|r| r.runs[0].font.as_ref()?.family);
            let family = run.or(style.font_family);
            assert_eq!(family, Some(FontFamily::named("Wingdings")));
            assert_eq!(wb.state.input(a1()).as_deref(), Some("\u{FC}"));
            assert_eq!(wb.symbols.recent()[0].0, '\u{F0FC}');
        });
        vcx.run_until_parked();
        // No subsets, and the character is said by its font and place.
        assert_said(&["Wingdings: 252"]);
        assert!(!said().iter().any(|n| n == "Subset"));
    }
}
