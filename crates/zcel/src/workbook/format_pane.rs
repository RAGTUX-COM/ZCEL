//! The Format Shape pane, which Excel calls after what is selected: Format
//! Picture, Format Slicer (`docs/design.md`, 3.19). Its tabs Shape Options
//! and Text Options, the pages behind their pictures and the sections of a
//! page are drawn from the rows of `state/format_object.rs`, so this file
//! holds no knowledge of what a control changes. The pane follows the
//! selection; each change is made as soon as it is done, as one step.

use std::collections::HashSet;

use gpui::accesskit::Role;
use gpui::{
    Action, AnyElement, Context, Div, ElementId, SharedString, Stateful, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, prelude::*, px,
};
use zcel_core::chart::Part;
use zcel_core::shape::color::ShapeColor;
use zcel_core::shape::pattern;
use zcel_core::{DrawingId, TextBuffer};

use super::a11y_shell::Access;
use super::chrome::icon;
use super::controls::{self, Button};
use super::dialog_field::disabled_choice;
use super::picture_tools::PictureChange;
use super::shape_tools::{STANDARD, theme_palette};
use super::task_pane::{self, PaneId};
use super::text_input::TextTarget;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::state::format_object::{
    Control, FormatMemory, FormatPage, Number, PATTERNS, Row, Section, Value, What, format_effects,
    same_color,
};

/// Opens the pane on `page`, as the dialog launchers of the ribbon and the
/// menu of an object do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FormatObjectOn {
    pub page: FormatPage,
}

/// Measured of Excel's pane: a tab's height, the pictures of the pages and
/// how far one is from the next, and a section's heading.
const TABS_H: f32 = 32.;
const PAGE_BUTTON: f32 = 32.;
const PAGE_GAP: f32 = 6.;
const SECTION_H: f32 = 28.;
/// Where a row's label starts and where its control ends.
const ROW_LEFT: f32 = 24.;
const ROW_RIGHT: f32 = 12.;
const ROW_H: f32 = 28.;
const SPIN_W: f32 = 80.;
const SLIDER_W: f32 = 55.;
const COMBO_W: f32 = 112.;
const COLOR_W: f32 = 64.;
/// Options longer than this have a box of the pane's whole width, under
/// its label.
const LONG_OPTION: usize = 18;
const WIDE_W: f32 = 230.;
/// The bar of a gradient's stops, and a stop on it.
const STOP_W: f32 = 10.;
const STOP_H: f32 = 18.;
/// The patterns, so many to a row, and how large a dot is.
const PATTERN_COLUMNS: usize = 8;
const DOT: f32 = 2.;

/// A number or words being typed.
struct Typing {
    what: What,
    text: TextBuffer,
    /// What the box had before.
    was: String,
    /// The objects it is of, and the part of a chart.
    of: (Vec<DrawingId>, Option<Part>),
}

/// What the pane keeps between frames.
pub(super) struct FormatUi {
    /// Text Options is the tab shown.
    text: bool,
    /// The page of each tab.
    page: FormatPage,
    text_page: FormatPage,
    /// The sections that are not as they are at first: the first of a page
    /// open and the others closed.
    turned: HashSet<(FormatPage, &'static str)>,
    typing: Option<Typing>,
    memory: FormatMemory,
}

impl Default for FormatUi {
    fn default() -> Self {
        Self {
            text: false,
            page: FormatPage::FillLine,
            text_page: FormatPage::TextFill,
            turned: HashSet::new(),
            typing: None,
            memory: FormatMemory::default(),
        }
    }
}

impl FormatUi {
    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.typing.as_ref().map(|t| &t.text)
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.typing.as_mut().map(|t| &mut t.text)
    }
}

fn page_icon(page: FormatPage) -> &'static str {
    match page {
        FormatPage::FillLine => "color_fill",
        FormatPage::Effects => "image_shadow",
        FormatPage::Size => "resize_image",
        FormatPage::Picture => "image",
        FormatPage::TextFill => "text_color",
        FormatPage::TextEffects => "text_effects",
        FormatPage::TextBox => "textbox",
        FormatPage::Options => "data_bar_vertical",
    }
}

fn page_id(page: FormatPage) -> ElementId {
    ("format-page", page as usize).into()
}

impl Workbook {
    pub(super) fn format_pane_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, on: &FormatObjectOn, window, cx| {
            this.open_format_pane(on.page, window, cx);
        }))
    }

    /// Ctrl+1 with an object selected: Format Control for a control, the
    /// pane for any other. False with none selected, when it is the cells'
    /// format that is asked for.
    pub(super) fn format_selected_object(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.state.selected_drawings().first().copied() else {
            return false;
        };
        let pages = self.state.format_pages(false);
        if self.state.is_control(id) {
            if !self.is_modal() {
                self.open_format_control(window, cx);
            }
        } else if let Some(page) = [
            FormatPage::Options,
            FormatPage::Picture,
            FormatPage::FillLine,
        ]
        .into_iter()
        .find(|page| pages.contains(page))
        .or_else(|| pages.first().copied())
        {
            self.open_format_pane(page, window, cx);
        }
        true
    }

    fn open_format_pane(&mut self, page: FormatPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        // The size is the whole chart's, whichever part is selected.
        if page == FormatPage::Size && self.state.chart_part().is_some() {
            self.update(cx, |s| s.select_chart_part(Some(Part::ChartArea)));
        }
        self.show_format_page(page);
        self.open_task_pane(PaneId::FormatShape, window, cx);
    }

    /// A debug start-up check: `ZCEL_FORMAT_PAGE=effects` has the pane
    /// `ZCEL_TASK_PANE=formatshape` opens on the page with that title, in
    /// lower case and letters only, its sections open.
    pub(super) fn format_start_up(&mut self) {
        let word = std::env::var("ZCEL_FORMAT_PAGE").unwrap_or_default();
        let mut pages = self.state.format_pages(false);
        pages.extend(self.state.format_pages(true));
        let letters = |title: &str| -> String {
            let letters = title.chars().filter(|c| c.is_ascii_alphabetic());
            letters.collect::<String>().to_lowercase()
        };
        let Some(page) = pages
            .into_iter()
            .find(|p| letters(self.state.format_page_title(*p)) == word)
        else {
            return;
        };
        self.show_format_page(page);
        let ui = &mut self.task_panes.format;
        let sections = self.state.format_sections(page, &ui.memory);
        ui.turned
            .extend(sections.iter().skip(1).map(|s| (page, s.title)));
    }

    fn show_format_page(&mut self, page: FormatPage) {
        let ui = &mut self.task_panes.format;
        ui.text = page.is_text();
        *(if page.is_text() {
            &mut ui.text_page
        } else {
            &mut ui.page
        }) = page;
    }

    /// The pages of the tab shown and the page: another than the one asked
    /// for when what is selected has not got that.
    fn format_view(&self) -> (Vec<FormatPage>, FormatPage) {
        let ui = &self.task_panes.format;
        let text = match ui.text {
            true => self.state.format_pages(true),
            false => Vec::new(),
        };
        let (pages, wanted) = match text.is_empty() {
            false => (text, ui.text_page),
            true => (self.state.format_pages(false), ui.page),
        };
        let page = if pages.contains(&wanted) {
            wanted
        } else {
            pages.first().copied().unwrap_or(FormatPage::Size)
        };
        (pages, page)
    }

    /// Does what a control of the pane was asked for.
    fn set_format(&mut self, what: What, value: Value, cx: &mut Context<Self>) {
        // What a picture's image is made with may take a while to make.
        let picture = self.state.selected_drawing().and_then(|d| {
            let object = d.kind.object()?;
            format_effects(object.picture()?, what, &value)
        });
        if picture.is_some() {
            self.change_images(PictureChange::Format(what, value), cx);
            return;
        }
        let mut memory = std::mem::take(&mut self.task_panes.format.memory);
        self.update(cx, |s| {
            s.set_format(&mut memory, what, value);
        });
        self.task_panes.format.memory = memory;
        cx.notify();
    }

    // ---- Numbers -------------------------------------------------------

    /// The number the box of `what` has now.
    fn format_number(&self, what: What) -> Option<Number> {
        let (_, page) = self.format_view();
        let memory = &self.task_panes.format.memory;
        let sections = self.state.format_sections(page, memory);
        sections
            .into_iter()
            .flat_map(|s| s.rows)
            .find_map(|row| match row.control {
                Control::Number(number) if row.what == what && row.enabled => Some(number),
                _ => None,
            })
    }

    /// What is typed in now, in the box of `what`: a number or words.
    fn format_text(&self, what: What) -> Option<String> {
        if let Some(number) = self.format_number(what) {
            return Some(number.shown());
        }
        let (_, page) = self.format_view();
        let memory = &self.task_panes.format.memory;
        let sections = self.state.format_sections(page, memory);
        sections
            .into_iter()
            .flat_map(|s| s.rows)
            .find_map(|row| match row.control {
                Control::Edit(text) if row.what == what && row.enabled => Some(text),
                _ => None,
            })
    }

    /// What the pane is of: the objects selected, and the part of a chart.
    fn format_of(&self) -> (Vec<DrawingId>, Option<Part>) {
        (self.state.selected_drawings(), self.state.chart_part())
    }

    /// Puts the caret in the box of `what`, what it has selected.
    fn type_format(&mut self, what: What, cx: &mut Context<Self>) {
        if self
            .task_panes
            .format
            .typing
            .as_ref()
            .is_some_and(|t| t.what == what)
        {
            return;
        }
        self.commit_format(cx);
        let Some(was) = self.format_text(what) else {
            return;
        };
        let mut text = TextBuffer::new(was.clone());
        text.select_all();
        self.task_panes.format.typing = Some(Typing {
            what,
            text,
            was,
            of: self.format_of(),
        });
        cx.notify();
    }

    /// Sets what was typed, and ends the typing. What is no number is let
    /// go of, as Excel does. What was typed for objects that are no longer
    /// the ones selected is set for those it was typed for, as in Excel,
    /// and the selection stays as it is now.
    fn commit_format(&mut self, cx: &mut Context<Self>) {
        let Some(typing) = self.task_panes.format.typing.take() else {
            return;
        };
        cx.notify();
        if typing.text.text() == typing.was || self.is_modal() {
            return;
        }
        let now = self.format_of();
        if typing.of == now {
            self.commit_typed(&typing, cx);
            return;
        }
        // For the time of the change they are the ones selected again; on
        // another sheet, or gone, they are not to be had.
        self.state.select_drawings(&typing.of.0);
        self.state.select_chart_part(typing.of.1);
        if self.format_of() == typing.of {
            self.commit_typed(&typing, cx);
        }
        self.state.select_drawings(&now.0);
        self.state.select_chart_part(now.1);
    }

    fn commit_typed(&mut self, typing: &Typing, cx: &mut Context<Self>) {
        let Some(number) = self.format_number(typing.what) else {
            let text = Value::Text(typing.text.text().to_owned());
            self.set_format(typing.what, text, cx);
            return;
        };
        if let Some(value) = number.unit.parse(typing.text.text()) {
            self.set_format(typing.what, Value::Number(number.bound(value)), cx);
        }
    }

    /// One press of an arrow of the box of `what`, from what is typed in
    /// it.
    fn step_format(&mut self, what: What, up: bool, cx: &mut Context<Self>) {
        self.commit_format(cx);
        if let Some(number) = self.format_number(what) {
            self.set_format(what, Value::Number(number.stepped(up)), cx);
        }
        self.type_format(what, cx);
    }

    /// Before the pane is drawn: ends the typing once the keyboard has
    /// left its box, and keeps up with what is selected.
    fn sync_format(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.state.follow_format(&mut self.task_panes.format.memory);
        let Some(typing) = &self.task_panes.format.typing else {
            return;
        };
        let left = self.dialog_keys.on_control() || !self.task_panes.focus.is_focused(window);
        if left {
            // Not while the window is drawn.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |this, cx| this.commit_format(cx)));
        } else if typing.text.text() == typing.was {
            // Undone, say, or another object of the same kind.
            let now = self.format_text(typing.what);
            let of = self.format_of();
            if let Some((typing, now)) = self.task_panes.format.typing.as_mut().zip(now)
                && (typing.was != now || typing.of != of)
            {
                typing.text = TextBuffer::new(now.clone());
                typing.text.select_all();
                (typing.was, typing.of) = (now, of);
            }
        }
    }

    // ---- Drawing -------------------------------------------------------

    pub(super) fn render_format_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.sync_format(window, cx);
        let (pages, page) = self.format_view();
        let sections = self
            .state
            .format_sections(page, &self.task_panes.format.memory);
        let has_text = !self.state.format_pages(true).is_empty();
        let tabs = has_text.then(|| {
            let ui = &self.task_panes.format;
            let (first, second) = (ui.page, ui.text_page);
            let tab = |label: &'static str, to: FormatPage, cx: &mut Context<Self>| {
                widgets::tab(
                    label,
                    to.is_text() == page.is_text(),
                    cx,
                    move |this, _, cx| {
                        this.commit_format(cx);
                        this.show_format_page(to);
                        cx.notify();
                    },
                )
                .h(px(TABS_H))
            };
            let tabs = [
                tab(self.state.format_options(), first, cx),
                tab("Text Options", second, cx),
            ];
            widgets::tabs("Options", tabs)
                .flex_none()
                .px(px(task_pane::BODY_INSET))
        });
        let count = pages.len();
        let pictures: Vec<Stateful<Div>> = pages
            .iter()
            .enumerate()
            .map(|(i, &to)| {
                let title = self.state.format_page_title(to);
                let access = Access::new(Role::Tab, title)
                    .selected(to == page)
                    .place(i, count);
                let el = task_pane::button(
                    page_id(to),
                    access,
                    Button::Subtle { on: to == page },
                    cx,
                    move |this, _, cx| {
                        this.commit_format(cx);
                        this.show_format_page(to);
                        cx.notify();
                    },
                )
                .size(px(PAGE_BUTTON))
                .child(icon(page_icon(to), tokens::ICON, colors::fg2()));
                controls::tooltip(el, title)
            })
            .collect();
        let pictures = Access::new(Role::TabList, "Pages")
            .apply(div().id("format-pages"))
            .flex()
            .flex_none()
            .gap(px(PAGE_GAP))
            .px(px(task_pane::BODY_INSET))
            .py(px(tokens::SPACE_8))
            .children(pictures);
        let scroll = self.task_panes.scroll.clone();
        let parts: Vec<AnyElement> = dialog::scrolled(&scroll, || {
            sections
                .into_iter()
                .enumerate()
                .map(|(i, section)| {
                    self.format_section(page, i, section, window, cx)
                        .into_any_element()
                })
                .collect()
        });
        let body = task_pane::body("format-body")
            .track_scroll(&scroll)
            .children(parts);
        let focus = self.task_panes.focus.clone();
        let pane = self
            .task_pane(PaneId::FormatShape, &focus, Some(page_id(page)), window, cx)
            .children(tabs)
            .child(pictures)
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                } else if let Some(what) = this.task_panes.format.typing.as_ref().map(|t| t.what) {
                    this.commit_format(cx);
                    this.type_format(what, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                // First what is typed is taken back, then the pane left.
                let typing = this.task_panes.format.typing.take();
                match typing.filter(|t| t.text.text() != t.was) {
                    Some(typing) if !this.dialog_keys.on_control() => {
                        this.type_format(typing.what, cx);
                    }
                    _ => this.leave_task_pane(window, cx),
                }
            }));
        self.text_keys(pane, TextTarget::FormatPane, cx)
    }

    fn format_section(
        &self,
        page: FormatPage,
        index: usize,
        Section { title, rows }: Section,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let turned = self.task_panes.format.turned.contains(&(page, title));
        let open = (index == 0) != turned;
        let look = Button::Subtle { on: false };
        let heading = task_pane::button(
            ("format-section", index),
            Access::new(Role::Button, title).expanded(open),
            look,
            cx,
            move |this, _, cx| {
                this.commit_format(cx);
                let turned = &mut this.task_panes.format.turned;
                if !turned.remove(&(page, title)) {
                    turned.insert((page, title));
                }
                cx.notify();
            },
        )
        .w_full()
        .h(px(SECTION_H))
        .justify_start()
        .gap(px(tokens::SPACE_8))
        .child(icon(
            if open {
                "chevron_down"
            } else {
                "chevron_right"
            },
            tokens::ICON,
            colors::fg2(),
        ))
        .child(div().type_body_strong().child(title));
        // Controls of two sections may have the same name.
        div()
            .id(title)
            .flex()
            .flex_none()
            .flex_col()
            .child(heading)
            .when(open, |d| {
                let rows = rows.into_iter().enumerate();
                d.pb(px(tokens::SPACE_8)).children(
                    rows.map(|(i, row)| self.format_row(i, row, window, cx))
                        .collect::<Vec<_>>(),
                )
            })
    }

    fn format_row(
        &self,
        index: usize,
        row: Row,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Row {
            what,
            label,
            enabled,
            control,
        } = row;
        let line = || {
            div()
                .id(index)
                .min_h(px(ROW_H))
                .pl(px(ROW_LEFT))
                .pr(px(ROW_RIGHT))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_8))
        };
        // A label and its control.
        let named = |control: Vec<AnyElement>| {
            line()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .when(!enabled, |d| d.text_color(colors::fg_disabled()))
                        .child(label),
                )
                .children(control)
        };
        // One under its label, as wide as the pane.
        let under = |control: AnyElement| {
            line()
                .flex_col()
                .items_start()
                .gap(px(tokens::SPACE_4))
                .py(px(tokens::SPACE_4))
                .child(
                    div()
                        .when(!enabled, |d| d.text_color(colors::fg_disabled()))
                        .child(label),
                )
                .child(control)
        };
        match control {
            Control::Heading => {
                let el = Access::new(Role::Heading, label).apply(line());
                el.type_body_strong().child(label)
            }
            Control::Text(text) => {
                let said = Access::new(Role::Label, format!("{label} {text}"))
                    .apply(div().id("text"))
                    .child(SharedString::from(text));
                named(vec![said.into_any_element()])
            }
            Control::Number(number) => {
                named(self.number_box(what, label, enabled, number, window, cx))
            }
            Control::Edit(text) if !enabled => {
                under(widgets::disabled_combo(label, text, WIDE_W).into_any_element())
            }
            Control::Edit(text) => {
                let typing = self.task_panes.format.typing.as_ref();
                let typing = typing.filter(|t| t.what == what);
                let text = typing.map_or(text, |t| t.text.text().to_owned());
                let current = typing.is_some() && !self.dialog_keys.on_control();
                let el = self.dialog_field(
                    TextTarget::FormatPane,
                    label,
                    &text,
                    current,
                    false,
                    window,
                    cx,
                    move |this, _, cx| this.type_format(what, cx),
                );
                under(el.w(px(WIDE_W)).into_any_element())
            }
            Control::Check(state) if enabled => line().child(dialog::tri_checkbox(
                label,
                state,
                cx,
                move |this, _, cx| {
                    this.set_format(what, Value::On(state != Some(true)), cx);
                },
            )),
            Control::Check(state) => {
                line().child(dialog::disabled_checkbox(label, state == Some(true)))
            }
            Control::Radios(options, chosen) => {
                let options: Vec<Stateful<Div>> = options
                    .into_iter()
                    .enumerate()
                    .map(|(i, (name, can))| {
                        let on = chosen == Some(i);
                        if !(enabled && can) {
                            return disabled_choice(name, on);
                        }
                        dialog::choice(name, on, cx, move |this, _, cx| {
                            this.set_format(what, Value::Choice(i), cx);
                        })
                    })
                    .collect();
                line().child(dialog::group(label, options).flex_col().items_start())
            }
            Control::Combo(options, chosen) => {
                let long = options.iter().any(|o| o.chars().count() > LONG_OPTION);
                let width = if long { WIDE_W } else { COMBO_W };
                let shown = chosen.and_then(|i| options.get(i)).copied();
                let options: Vec<SharedString> =
                    options.into_iter().map(SharedString::new_static).collect();
                let el = match enabled {
                    true => widgets::combo(
                        label,
                        &options,
                        chosen,
                        &[],
                        width,
                        cx,
                        move |this, to, _, cx| {
                            this.set_format(what, Value::Choice(to), cx);
                        },
                    ),
                    false => widgets::disabled_combo(label, shown.unwrap_or_default(), width),
                }
                .into_any_element();
                if long { under(el) } else { named(vec![el]) }
            }
            Control::Color(color) => named(vec![self.color_box(what, label, enabled, color, cx)]),
            Control::Button => {
                let el = match enabled {
                    true => dialog::button(label, cx, move |this, _, cx| {
                        this.set_format(what, Value::Press, cx);
                    }),
                    false => dialog::disabled_button(label),
                };
                line().child(el)
            }
            Control::Stops(stops, chosen) => {
                line().child(self.gradient_bar(what, label, &stops, chosen, cx))
            }
            Control::Patterns(ink, ground, chosen) => {
                under(self.pattern_cells(what, enabled, &ink, &ground, chosen, cx))
            }
        }
    }

    fn number_box(
        &self,
        what: What,
        label: &'static str,
        enabled: bool,
        number: Number,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shown = number.shown();
        let mut out = Vec::new();
        if !enabled {
            out.push(widgets::disabled_spin(label, shown, SPIN_W).into_any_element());
            return out;
        }
        if number.slider {
            let value = number.value.unwrap_or(number.least) as f32;
            let ends = (number.least as f32, number.most as f32);
            let step = number.step as f32;
            let el = widgets::slider(label, value, ends, step, SLIDER_W, cx, {
                move |this, to, _, cx| {
                    this.set_format(what, Value::Number(f64::from(to)), cx);
                }
            });
            out.push(el.into_any_element());
        }
        let typing = self.task_panes.format.typing.as_ref();
        let typing = typing.filter(|t| t.what == what);
        let text = typing.map_or(shown, |t| t.text.text().to_owned());
        let current = typing.is_some() && !self.dialog_keys.on_control();
        let el = self.dialog_spin(
            TextTarget::FormatPane,
            label,
            &text,
            current,
            SPIN_W,
            window,
            cx,
            move |this, _, cx| this.type_format(what, cx),
            move |this, up, _, cx| this.step_format(what, up, cx),
        );
        out.push(el.into_any_element());
        out
    }

    fn color_box(
        &self,
        what: What,
        label: &'static str,
        enabled: bool,
        color: Option<ShapeColor>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut palette = theme_palette();
        palette.extend(
            STANDARD
                .iter()
                .map(|(name, rgb)| ((*name).to_owned(), ShapeColor::rgb(*rgb))),
        );
        let place = color
            .as_ref()
            .and_then(|c| palette.iter().position(|(_, p)| same_color(p, c)));
        if !enabled {
            let name = place.map_or("", |at| palette[at].0.as_str()).to_owned();
            return widgets::disabled_combo(label, name, COLOR_W).into_any_element();
        }
        let swatches: Vec<_> = palette
            .iter()
            .map(|(name, c)| (SharedString::from(name.clone()), self.shown_color(c)))
            .collect();
        let other = color.filter(|_| place.is_none()).map(|c| {
            (
                SharedString::new_static("Custom color"),
                self.shown_color(&c),
            )
        });
        widgets::color_combo(
            label,
            "",
            &swatches,
            place.map(|at| at + 1),
            other,
            10,
            true,
            COLOR_W,
            cx,
            move |this, to, window, cx| {
                if let Some((_, color)) = to.checked_sub(1).and_then(|at| palette.get(at)) {
                    this.set_format(what, Value::Color(color.clone()), cx);
                    return;
                }
                let done = move |this: &mut Self,
                                 color: zcel_core::Color,
                                 _: &mut Window,
                                 cx: &mut Context<Self>| {
                    let color = ShapeColor::rgb(color.to_rgb());
                    this.set_format(what, Value::Color(color), cx);
                };
                this.open_more_colors(None, done, window, cx);
            },
        )
        .into_any_element()
    }

    /// A gradient from its first colour to its last, with its stops on it.
    fn gradient_bar(
        &self,
        what: What,
        label: &'static str,
        stops: &[(f64, ShapeColor)],
        chosen: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let count = stops.len();
        let along = |at: f64| at.clamp(0., 1.) as f32 * (WIDE_W - STOP_W);
        let mut pieces: Vec<Div> = Vec::new();
        for pair in stops.windows(2) {
            let (from, to) = (along(pair[0].0), along(pair[1].0));
            let (a, b) = (self.shown_color(&pair[0].1), self.shown_color(&pair[1].1));
            pieces.push(
                div()
                    .absolute()
                    .left(px(from + STOP_W / 2.))
                    .w(px((to - from).max(0.)))
                    .top(px(STOP_H / 4.))
                    .h(px(STOP_H / 2.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(a, 0.),
                        linear_color_stop(b, 1.),
                    )),
            );
        }
        let handles: Vec<Stateful<Div>> = stops
            .iter()
            .enumerate()
            .map(|(i, (at, color))| {
                let name = format!("Stop {} of {count}, {:.0}%", i + 1, at * 100.);
                let inside = div().size_full().bg(self.shown_color(color));
                widgets::radio_cell(name, i == chosen, inside, cx, move |this, _, cx| {
                    this.commit_format(cx);
                    this.set_format(what, Value::Choice(i), cx);
                })
                .absolute()
                .left(px(along(*at)))
                .top_0()
                .p_0()
                .w(px(STOP_W))
                .h(px(STOP_H))
            })
            .collect();
        let mut handles = handles;
        let ids: Vec<ElementId> = handles
            .iter_mut()
            .filter_map(|h| h.interactivity().element_id.clone())
            .collect();
        dialog::join_radios(&ids);
        Access::new(Role::RadioGroup, label)
            .apply(div().id("stops"))
            .relative()
            .w(px(WIDE_W))
            .h(px(STOP_H))
            .children(pieces)
            .children(handles)
    }

    fn pattern_cells(
        &self,
        what: What,
        enabled: bool,
        ink: &ShapeColor,
        ground: &ShapeColor,
        chosen: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !enabled {
            let name = chosen.map_or("", |at| PATTERNS[at].0);
            return widgets::disabled_combo("Pattern", name, WIDE_W).into_any_element();
        }
        let (ink, ground) = (self.shown_color(ink), self.shown_color(ground));
        widgets::gallery("Pattern", || {
            PATTERNS
                .iter()
                .enumerate()
                .map(|(i, (name, file))| {
                    let tile = pattern::tile(file);
                    // The dots of a row that touch are painted at once.
                    let dots = canvas(
                        |_, _, _| {},
                        move |at, (), window, _| {
                            window.paint_quad(fill(at, ground));
                            for (y, row) in tile.iter().enumerate() {
                                let mut x = 0;
                                while x < 8 {
                                    let run = (x..8).take_while(|x| row & (0x80 >> x) != 0).count();
                                    if run > 0 {
                                        let origin = at.origin
                                            + gpui::point(px(x as f32 * DOT), px(y as f32 * DOT));
                                        let size = gpui::size(px(run as f32 * DOT), px(DOT));
                                        window.paint_quad(fill(gpui::Bounds { origin, size }, ink));
                                    }
                                    x += run + 1;
                                }
                            }
                        },
                    )
                    .size(px(8. * DOT));
                    widgets::gallery_cell(
                        *name,
                        chosen == Some(i),
                        PATTERN_COLUMNS,
                        dots,
                        cx,
                        move |this, _, cx| this.set_format(what, Value::Choice(i), cx),
                    )
                    .into_any_element()
                })
                .collect()
        })
        .w(px(WIDE_W))
        .into_any_element()
    }
}

#[cfg(test)]
mod chart_tests;
#[cfg(test)]
mod tests;
