//! Insert Function and Function Arguments: the dialog that finds a
//! function by category or by words, and the one that writes its call
//! argument by argument, showing each value and the result as it goes.
//! What the entry holds is the grid's (`state/functions.rs`); the values
//! and the arguments' names are the engine's.
//!
//! While Function Arguments is open the grid can be pointed at: a press
//! or a drag over cells writes their reference into the current box, as
//! in Excel. The dialog keeps the keyboard.

use std::cell::RefCell;
use std::ops::Range;

use gpui::{
    Action, Context, Div, KeyBinding, MenuItem, ScrollHandle, SharedString, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::formula::{ArgumentKind, Category, FunctionInfo, function_info, functions};
use zcel_core::{ArgumentValue, CellRef, TextBuffer};

use super::dialog_field::{column, error_line, framed, row};
use super::forms::Form;
use super::formula_aids::ToggleAbsolute;
use super::text_input::TextTarget;
use super::{CONTEXT, Cancel, Confirm, Workbook, colors, controls, dialog, settings, widgets};
use crate::state::{CallPlace, GridState};
use crate::workbook::tokens::{self, TokenStyle};

actions!(zcel, [InsertFunction]);

/// Puts the function `name` into the active cell's formula and asks for
/// its arguments, as the Function Library's menus do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertNamedFunction {
    pub name: &'static str,
}

/// Excel's Insert Function is 438 wide, its search box 34 high, its
/// categories 226 wide and its list 102 high.
const INSERT_W: f32 = 464.;
const SEARCH_H: f32 = 34.;
const CATEGORY_W: f32 = 226.;
const LIST_H: f32 = 112.;
const ABOUT_H: f32 = 75.;
/// Function Arguments is 602 to 621 wide by the function; its boxes are
/// 201 wide in rows 25 high, five of which show.
const ARGUMENTS_W: f32 = 634.;
const NAME_W: f32 = 150.;
const BOX_W: f32 = 201.;
const ROW_H: f32 = 25.;
const ROWS_SHOWN: f32 = 5.;
/// A function without arguments needs less room.
const NO_ARGUMENTS_W: f32 = 344.;
/// How many functions are remembered as used last.
const RECENT: usize = 10;
/// How many functions Go lists at most.
const FOUND: usize = 40;
const HINT: &str = "Type a brief description of what you want to do and then click Go";
/// The ids of the list's rows, apart from any other list's.
const ROW_IDS: usize = 2000;

thread_local! {
    /// The functions used last, once read from the settings.
    static USED: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

fn recent() -> Vec<&'static FunctionInfo> {
    USED.with(|used| {
        used.borrow_mut()
            .get_or_insert_with(settings::recent_functions)
            .iter()
            .filter_map(|name| function_info(name))
            .collect()
    })
}

fn remember(name: &str) {
    let mut names: Vec<String> = recent().iter().map(|f| f.name.to_owned()).collect();
    names.retain(|n| n != name);
    names.insert(0, name.to_owned());
    names.truncate(RECENT);
    settings::set_recent_functions(&names);
    USED.with(|used| *used.borrow_mut() = Some(names));
}

pub(super) fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("shift-f3", InsertFunction, Some(CONTEXT))]
}

fn function_items(functions: impl IntoIterator<Item = &'static FunctionInfo>) -> Vec<MenuItem> {
    let mut items: Vec<MenuItem> = functions
        .into_iter()
        .map(|f| MenuItem::action(f.name, InsertNamedFunction { name: f.name }))
        .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action("Insert Function\u{2026}", InsertFunction));
    items
}

/// The functions of `category`, then Insert Function: a menu of the
/// Function Library.
pub(super) fn category_menu(category: Category) -> Vec<MenuItem> {
    function_items(functions().iter().filter(|f| f.category == category))
}

/// The Recently Used menu.
pub(super) fn recent_menu() -> Vec<MenuItem> {
    function_items(recent())
}

/// The functions whose name or description has the words of `text`, the
/// best matches first.
fn search(text: &str) -> Vec<&'static FunctionInfo> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric() && c != '.')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    // Words that say nothing count only when there are no others.
    let says_little = |w: &str| w.len() < 3 || matches!(w, "the" | "and" | "for" | "from" | "with");
    let telling: Vec<&String> = words.iter().filter(|w| !says_little(w)).collect();
    let words: Vec<&String> = if telling.is_empty() {
        words.iter().collect()
    } else {
        telling
    };
    let mut found: Vec<(u32, &'static FunctionInfo)> = functions()
        .iter()
        .filter_map(|f| {
            let name = f.name.to_lowercase();
            let about = f.description.to_lowercase();
            let described = |w: &str| {
                about
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|part| part.starts_with(w))
            };
            let score: u32 = words
                .iter()
                .map(|w| match w.as_str() {
                    w if name == w => 100,
                    w if name.starts_with(w) => 20,
                    w if described(w) => 10,
                    w if name.contains(w) => 5,
                    _ => 0,
                })
                .sum();
            (score > 0).then_some((score, f))
        })
        .collect();
    found.sort_by_key(|(score, f)| (std::cmp::Reverse(*score), f.name));
    found.truncate(FOUND);
    found.into_iter().map(|(_, f)| f).collect()
}

/// What the list of Insert Function shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Listed {
    /// What Go found.
    Recommended,
    #[default]
    Recent,
    All,
    In(Category),
}

impl Listed {
    fn label(self) -> &'static str {
        match self {
            Self::Recommended => "Recommended",
            Self::Recent => "Most Recently Used",
            Self::All => "All",
            Self::In(category) => category.label(),
        }
    }
}

pub(super) struct InsertFunctionDialog {
    search: TextBuffer,
    /// Whether typing goes to the search box, or the list has the
    /// keyboard.
    searching: bool,
    listed: Listed,
    found: Option<Vec<&'static FunctionInfo>>,
    list: Vec<&'static FunctionInfo>,
    picked: usize,
    scroll: ScrollHandle,
    error: Option<&'static str>,
}

impl InsertFunctionDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.searching.then_some(&mut self.search)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.searching.then_some(&self.search)
    }

    fn show(&mut self, listed: Listed) {
        self.listed = listed;
        self.list = match listed {
            Listed::Recommended => self.found.clone().unwrap_or_default(),
            Listed::Recent => recent(),
            Listed::All => functions().iter().collect(),
            Listed::In(category) => functions()
                .iter()
                .filter(|f| f.category == category)
                .collect(),
        };
        self.picked = 0;
        self.scroll.set_offset(gpui::Point::default());
    }

    /// Goes to the next function that starts with the letter typed.
    fn jump(&mut self, letter: char) {
        let n = self.list.len();
        let starts = |i: &usize| {
            let first = self.list[*i].name.chars().next();
            first.is_some_and(|c| c.eq_ignore_ascii_case(&letter))
        };
        let next = (1..=n).map(|i| (self.picked + i) % n).find(starts);
        if let Some(at) = next {
            self.picked = at;
        }
    }
}

pub(super) struct ArgumentsDialog {
    place: CallPlace,
    info: &'static FunctionInfo,
    names: Vec<String>,
    /// The arguments as typed, in the formula language.
    boxes: Vec<TextBuffer>,
    current: usize,
    /// What the entry was last written from.
    written: Vec<String>,
    /// The reference being pointed at on the grid: where it started and
    /// where its text is in the current box.
    pointed: Option<(CellRef, Range<usize>)>,
    scroll: ScrollHandle,
    error: Option<String>,
}

impl ArgumentsDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.boxes.get_mut(self.current)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.boxes.get(self.current)
    }

    /// One more box when the last one of a function that takes any
    /// number of arguments is entered.
    fn grow(&mut self) {
        if self.info.arguments_repeat() && self.current + 1 >= self.boxes.len() {
            self.names = self.info.argument_boxes(self.boxes.len() + 1);
            let boxes = self.boxes.len().max(self.names.len());
            self.boxes.resize_with(boxes, TextBuffer::default);
        }
    }
}

impl Workbook {
    pub(super) fn on_function_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertFunction, window, cx| {
            this.open_function(window, cx);
        }))
        .on_action(cx.listener(|this, f: &InsertNamedFunction, window, cx| {
            let name = f.name;
            if this.begin_function(window, cx) {
                this.place_function(name, window, cx);
            }
        }))
    }

    /// Opens the entry the function goes into. A formula zcel only keeps
    /// is asked about first, and nothing else is done.
    fn begin_function(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_modal() {
            return false;
        }
        let active = self.state.active();
        if self.state.editor().is_none() && self.state.kept_formula(active).is_some() {
            self.edit_active(GridState::begin_edit, window, cx);
            return false;
        }
        let mut open = false;
        self.apply(cx, |s| open = s.begin_function_entry());
        open
    }

    /// The fx button and Shift+F3: Function Arguments for the call the
    /// caret is in (or the last one of a cell not being edited), else
    /// Insert Function.
    pub(super) fn open_function(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.state.editor().is_some();
        if !self.begin_function(window, cx) {
            return;
        }
        if let Some((place, args)) = self.state.call_in_entry(editing)
            && let Some(info) = function_info(&place.name)
        {
            self.show_arguments(place, info, &args, window, cx);
            return;
        }
        let mut dialog = InsertFunctionDialog {
            search: TextBuffer::new(HINT),
            searching: true,
            listed: Listed::Recent,
            found: None,
            list: Vec::new(),
            picked: 0,
            scroll: ScrollHandle::new(),
            error: None,
        };
        dialog.search.select_all();
        dialog.show(self.forms.functions_listed);
        self.show_form(Form::InsertFunction(dialog), None, window, cx);
    }

    /// Puts the function into the entry and asks for its arguments.
    fn place_function(&mut self, name: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let mut place = None;
        self.apply(cx, |s| place = s.insert_call(name));
        if let (Some(place), Some(info)) = (place, function_info(name)) {
            remember(name);
            self.show_arguments(place, info, &[], window, cx);
        }
    }

    fn show_arguments(
        &mut self,
        place: CallPlace,
        info: &'static FunctionInfo,
        args: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let locale = self.state.formula_locale();
        let names = info.argument_boxes(args.len());
        // Arguments past those the function has stay, without a name.
        let mut boxes: Vec<TextBuffer> = args
            .iter()
            .map(|a| TextBuffer::new(locale.localize(a)))
            .collect();
        boxes.resize_with(names.len().max(args.len()), TextBuffer::default);
        if let Some(b) = boxes.first_mut() {
            b.select_all();
        }
        let dialog = ArgumentsDialog {
            place,
            info,
            names,
            boxes,
            current: 0,
            written: args.to_vec(),
            pointed: None,
            scroll: ScrollHandle::new(),
            error: None,
        };
        self.show_form(Form::Arguments(Box::new(dialog)), None, window, cx);
    }

    fn insert_function_mut(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut InsertFunctionDialog),
    ) {
        if let Some(Form::InsertFunction(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    /// Letters typed on the list of functions go to the next that starts
    /// with them.
    pub(super) fn function_list_typed(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(letter) = text.chars().next().filter(|c| c.is_alphanumeric()) else {
            return;
        };
        let mut row = None;
        self.insert_function_mut(cx, |d| {
            if !d.searching {
                d.jump(letter);
                row = Some(d.picked);
            }
        });
        if let Some(row) = row {
            self.focus_stop_by_id(&(ROW_IDS + row).into(), window, cx);
        }
    }

    /// Go: the functions the words describe, as the category Recommended.
    fn find_functions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut found = false;
        self.insert_function_mut(cx, |d| {
            let text = d.search.text().trim();
            let list = if text == HINT {
                Vec::new()
            } else {
                search(text)
            };
            found = !list.is_empty();
            d.searching = !found;
            if found {
                d.found = Some(list);
                d.show(Listed::Recommended);
            } else {
                d.error = Some("Please rephrase your question.");
                d.search.select_all();
            }
        });
        if found {
            self.dialog_keys.start_on(ROW_IDS.into());
        } else {
            self.dialog_keys.enter_field();
        }
        window.focus(&self.forms.focus, cx);
    }

    fn accept_insert_function(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::InsertFunction(d)) = &self.forms.dialog else {
            return;
        };
        let Some(name) = d.list.get(d.picked).map(|f| f.name) else {
            return;
        };
        self.keep_listed();
        self.place_function(name, window, cx);
    }

    /// The category is where Insert Function opens next time.
    fn keep_listed(&mut self) {
        if let Some(Form::InsertFunction(d)) = &self.forms.dialog
            && d.listed != Listed::Recommended
        {
            self.forms.functions_listed = d.listed;
        }
    }

    /// Cancel, of either dialog: the entry goes and the cell stays as it
    /// was.
    fn cancel_function(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_listed();
        self.close_form(window, cx);
        self.apply(cx, GridState::cancel);
    }

    /// After a box has changed: the entry is written anew.
    fn arguments_edited(&mut self, cx: &mut Context<Self>) {
        let locale = self.state.formula_locale();
        let Some(Form::Arguments(d)) = &mut self.forms.dialog else {
            return;
        };
        let args: Vec<String> = d
            .boxes
            .iter()
            .map(|b| locale.delocalize(b.text()).into_owned())
            .collect();
        if args == d.written {
            return;
        }
        d.error = None;
        self.state.write_call(&d.place, &args);
        d.written = args;
        cx.notify();
    }

    /// Goes to box `to`. Words left in the one before are put in quotes
    /// where the argument takes text.
    fn enter_argument(&mut self, to: usize, cx: &mut Context<Self>) {
        self.settle_argument();
        if let Some(Form::Arguments(d)) = &mut self.forms.dialog {
            d.current = to;
            d.pointed = None;
            d.grow();
            if let Some(b) = d.boxes.get_mut(to) {
                b.select_all();
            }
            d.scroll.scroll_to_item(to);
        }
        self.arguments_edited(cx);
        cx.notify();
    }

    fn settle_argument(&mut self) {
        let locale = self.state.formula_locale();
        let Some(Form::Arguments(d)) = &mut self.forms.dialog else {
            return;
        };
        let takes_text = matches!(
            d.info.argument_kind(d.current),
            ArgumentKind::Text | ArgumentKind::Any
        );
        if takes_text
            && let Some(b) = d.boxes.get_mut(d.current)
            && let Some(quoted) = self.state.argument_quoted(&locale.delocalize(b.text()))
        {
            *b = TextBuffer::new(quoted);
        }
    }

    /// OK: enters the formula, or says what is wrong with it.
    fn accept_arguments(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_argument();
        self.arguments_edited(cx);
        let mut entered = false;
        self.apply(cx, |s| entered = s.commit());
        if entered {
            self.close_form(window, cx);
            return;
        }
        // The dialog stays, to put it right.
        let error = self.state.take_error();
        if let Some(Form::Arguments(d)) = &mut self.forms.dialog {
            d.error = error;
        }
        cx.notify();
    }

    /// Whether a press on the grid writes a reference into the dialog.
    pub(super) fn arguments_open(&self) -> bool {
        matches!(&self.forms.dialog, Some(Form::Arguments(_)))
    }

    /// A press on `cell`, or a drag to it with `extend`, while Function
    /// Arguments is open.
    pub(super) fn point_argument(
        &mut self,
        cell: CellRef,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Form::Arguments(d)) = &mut self.forms.dialog else {
            return;
        };
        let Some(b) = d.boxes.get_mut(d.current) else {
            return;
        };
        let at = b.cursor();
        let (anchor, range) = match d.pointed.take() {
            Some((anchor, range)) if extend => (anchor, range),
            Some((_, range)) => (cell, range),
            None => (cell, b.selection().unwrap_or(at..at)),
        };
        let text = self.state.entry_reference(anchor, cell);
        let end = range.start + text.len();
        b.replace(range.clone(), &text);
        d.pointed = Some((anchor, range.start..end));
        self.dialog_keys.enter_field();
        window.focus(&self.forms.focus, cx);
        self.arguments_edited(cx);
    }

    /// Typing in a box ends the pointing.
    pub(super) fn argument_typed(&mut self, cx: &mut Context<Self>) {
        if let Some(Form::Arguments(d)) = &mut self.forms.dialog {
            d.pointed = None;
            self.arguments_edited(cx);
        }
    }

    /// F4 in a box: the `$` signs of the reference at its caret.
    fn cycle_argument(&mut self, cx: &mut Context<Self>) {
        let locale = self.state.formula_locale();
        if let Some(Form::Arguments(d)) = &mut self.forms.dialog
            && let Some(b) = d.boxes.get_mut(d.current)
            && let Some((text, caret)) = locale.toggle_absolute(b.text(), b.cursor())
        {
            *b = TextBuffer::new(text);
            b.move_to(caret, false);
        }
        self.argument_typed(cx);
        cx.notify();
    }

    /// A function's name and arguments, as the foot of the list shows
    /// them.
    fn syntax(&self, f: &FunctionInfo) -> String {
        let locale = self.state.formula_locale();
        let args: Vec<&str> = f
            .arg_list()
            .iter()
            .map(|a| match a.trim_matches(['[', ']', ',']) {
                "…" => "...",
                a => a,
            })
            .collect();
        let separator = locale.list_separator().to_string();
        format!(
            "{}({})",
            locale.function_name(f.name),
            args.join(&separator)
        )
    }

    pub(super) fn insert_function_panel(
        &self,
        d: &InsertFunctionDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let locale = self.state.formula_locale();
        let search_label = dialog::label("&Search for a function:");
        let search = self.dialog_text_box(
            TextTarget::Form,
            "Search for a function",
            d.search.text(),
            d.searching,
            SEARCH_H,
            window,
            cx,
            |this, _, cx| {
                this.insert_function_mut(cx, |d| {
                    d.searching = true;
                    if d.search.text() == HINT {
                        d.search.select_all();
                    }
                });
            },
        );
        // While words are typed Enter is Go, and else OK.
        let asking = d.searching && d.search.text() != HINT;
        let go = if asking {
            dialog::default_button("&Go", cx, Self::find_functions)
        } else {
            dialog::button("&Go", cx, Self::find_functions)
        };
        let category_label = dialog::label("Or select a &category:");
        let mut lists = vec![Listed::Recent, Listed::All];
        lists.extend(Category::ALL.map(Listed::In));
        if d.found.is_some() {
            lists.insert(0, Listed::Recommended);
        }
        let options: Vec<SharedString> = lists.iter().map(|l| l.label().into()).collect();
        let at = lists.iter().position(|l| *l == d.listed);
        let category = widgets::combo(
            "Or select a category",
            &options,
            at,
            &[],
            CATEGORY_W,
            cx,
            move |this, i, _, cx| {
                let Some(listed) = lists.get(i).copied() else {
                    return;
                };
                this.insert_function_mut(cx, |d| {
                    d.searching = false;
                    d.show(listed);
                });
            },
        );
        let list_label = dialog::label("Select a functio&n:");
        let list = dialog::scrolled(&d.scroll, || {
            let rows: Vec<_> = d
                .list
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let picked = d.picked == i;
                    widgets::row(
                        ROW_IDS + i,
                        locale.function_name(f.name).to_owned(),
                        picked,
                        picked && !d.searching,
                        cx,
                        move |this, _, cx| {
                            this.insert_function_mut(cx, |d| {
                                d.searching = false;
                                d.picked = i;
                            });
                        },
                    )
                    .flex_none()
                })
                .collect();
            widgets::list_box("Select a function", LIST_H)
                .track_scroll(&d.scroll)
                .children(rows)
        });
        let picked = d.list.get(d.picked);
        let about = column()
            .mt_2()
            .h(px(ABOUT_H))
            .flex_none()
            .overflow_hidden()
            .children(picked.map(|f| div().semibold().truncate().child(self.syntax(f))))
            .children(picked.map(|f| div().child(f.description)));
        let ok = match picked {
            None => dialog::disabled_button("OK"),
            Some(_) if asking => dialog::button("OK", cx, Self::accept_insert_function),
            Some(_) => dialog::default_button("OK", cx, Self::accept_insert_function),
        };
        self.form_panel("Insert Function", INSERT_W, window, cx)
            .child(
                column().gap_1().child(search_label).child(
                    row()
                        .items_start()
                        .child(search.flex_1())
                        .child(go.min_w(px(controls::BUTTON_W))),
                ),
            )
            .children(error_line(d.error))
            .child(row().mt_2().child(category_label).child(category))
            .child(column().mt_2().gap_1().child(list_label).child(list))
            .child(about)
            .child(dialog::buttons([
                ok,
                dialog::button("Cancel", cx, Self::cancel_function),
            ]))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.cancel_function(window, cx)))
    }

    /// A row of Function Arguments: the argument's name, its box and its
    /// value.
    fn argument_row(
        &self,
        d: &ArgumentsDialog,
        i: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let locale = self.state.formula_locale();
        let text = d.boxes[i].text();
        let name = d.names.get(i).cloned().unwrap_or_default();
        let value = self.state.argument_value(&locale.delocalize(text));
        let empty = value == ArgumentValue::Empty;
        let shown = match value {
            ArgumentValue::Empty => d.info.argument_kind(i).word().to_owned(),
            ArgumentValue::Error(error) => locale.error_value(error).to_owned(),
            ArgumentValue::Invalid => "Invalid".to_owned(),
            value => value_text(value),
        };
        let field = self
            .dialog_field(
                TextTarget::Form,
                &name,
                text,
                d.current == i,
                false,
                window,
                cx,
                move |this, _, cx| this.enter_argument(i, cx),
            )
            .w(px(BOX_W))
            .flex_none();
        row()
            .h(px(ROW_H))
            .flex_none()
            .child(
                div()
                    .w(px(NAME_W))
                    .flex_none()
                    .truncate()
                    .when(d.info.argument_required(i), |d| d.semibold())
                    .child(name),
            )
            .child(field)
            .child("=")
            .child(value_cell(shown).when(empty, |d| d.text_color(colors::fg3())))
    }

    pub(super) fn arguments_panel(
        &self,
        d: &ArgumentsDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let none = d.boxes.is_empty();
        let arguments = (!none).then(|| {
            let rows = dialog::scrolled(&d.scroll, || {
                let rows: Vec<_> = (0..d.boxes.len())
                    .map(|i| self.argument_row(d, i, window, cx))
                    .collect();
                div()
                    .id("arguments")
                    .flex()
                    .flex_col()
                    .max_h(px(ROW_H * ROWS_SHOWN))
                    .overflow_y_scroll()
                    .track_scroll(&d.scroll)
                    .children(rows)
            });
            let locale = self.state.formula_locale();
            let name = locale.function_name(d.info.name).to_owned();
            framed(SharedString::from(name), rows)
        });
        // The call's own value stands under the arguments' values.
        let call = (!none).then(|| {
            let src = self.state.call_source(&d.place, &d.written);
            row()
                .mt_1()
                .child(div().w(px(NAME_W + BOX_W + 17.)).flex_none())
                .child("=")
                .child(value_cell(value_text(self.state.argument_value(&src))))
        });
        let about = d.names.get(d.current).map(|name| {
            let need = if d.info.argument_required(d.current) {
                "Required."
            } else {
                "May be left empty."
            };
            let kind = d.info.argument_kind(d.current).sentence();
            row()
                .mt_2()
                .items_start()
                .child(
                    div()
                        .w(px(NAME_W))
                        .flex_none()
                        .semibold()
                        .child(name.clone()),
                )
                .child(div().flex_1().min_w_0().child(format!("{kind} {need}")))
        });
        let width = if none { NO_ARGUMENTS_W } else { ARGUMENTS_W };
        self.form_panel("Function Arguments", width, window, cx)
            .children(arguments)
            .children(call)
            .child(div().mt_2().child(d.info.description))
            .when(none, |p| {
                p.child(div().mt_2().child("This function takes no arguments."))
            })
            .children(about)
            .child(
                div()
                    .mt_2()
                    .h(px(tokens::STROKE_THIN))
                    .flex_none()
                    .bg(colors::stroke1()),
            )
            .child(
                row()
                    .mt_2()
                    .child("Formula result =")
                    .child(value_cell(value_text(self.state.entry_result()))),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::accept_arguments),
                dialog::button("Cancel", cx, Self::cancel_function),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.accept_arguments(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.cancel_function(window, cx)))
            .on_action(cx.listener(|this, _: &ToggleAbsolute, _, cx| this.cycle_argument(cx)))
    }
}

fn value_text(value: ArgumentValue) -> String {
    match value {
        // As Excel, which leaves a result that is an error blank.
        ArgumentValue::Empty | ArgumentValue::Error(_) | ArgumentValue::Invalid => String::new(),
        ArgumentValue::Value(text) => text,
        ArgumentValue::Volatile => "Volatile".to_owned(),
    }
}

fn value_cell(text: String) -> Div {
    div().flex_1().min_w_0().truncate().child(text)
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::key_bindings;

    fn open<'a>(
        cells: &[(&str, &str)],
        cx: &'a mut TestAppContext,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, input) in cells {
            book.set_input(sheet, cell.parse().unwrap(), input).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    fn input(wb: &Entity<Workbook>, vcx: &mut VisualTestContext, cell: &str) -> String {
        vcx.update(|_, cx| {
            let state = &wb.read(cx).state;
            state
                .input(cell.parse().unwrap())
                .unwrap_or_default()
                .into_owned()
        })
    }

    fn dialog(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> &'static str {
        vcx.update(|_, cx| match &wb.read(cx).forms.dialog {
            Some(Form::InsertFunction(_)) => "insert",
            Some(Form::Arguments(_)) => "arguments",
            _ => "none",
        })
    }

    #[gpui::test]
    fn shift_f3_finds_a_function_and_its_arguments_are_filled_in(cx: &mut TestAppContext) {
        let (wb, vcx) = open(&[("A2", "4"), ("A3", "6")], cx);
        press(vcx, "shift-f3");
        assert_eq!(dialog(&wb, vcx), "insert");
        vcx.simulate_input("average");
        press(vcx, "enter");
        let picked = vcx.update(|_, cx| match &wb.read(cx).forms.dialog {
            Some(Form::InsertFunction(d)) => (d.listed, d.list[d.picked].name),
            _ => panic!("closed"),
        });
        assert_eq!(picked, (Listed::Recommended, "AVERAGE"));
        press(vcx, "enter");
        assert_eq!(dialog(&wb, vcx), "arguments");
        vcx.simulate_input("A2:A3");
        press(vcx, "tab");
        vcx.simulate_input("8");
        vcx.update(|_, cx| {
            let wb = wb.read(cx);
            let entry = wb.state.editor().unwrap().buffer.text();
            assert_eq!(entry, "=AVERAGE(A2:A3,8)");
            assert_eq!(wb.state.entry_result(), ArgumentValue::Value("6".into()));
            // The last box was entered: there is one more.
            let Some(Form::Arguments(d)) = &wb.forms.dialog else {
                panic!("closed");
            };
            assert_eq!(d.names, ["Number1", "Number2", "Number3"]);
        });
        press(vcx, "enter");
        assert_eq!(dialog(&wb, vcx), "none");
        assert_eq!(input(&wb, vcx, "A1"), "=AVERAGE(A2:A3,8)");
        // One step of undo.
        press(vcx, crate::workbook::primary("z"));
        assert_eq!(input(&wb, vcx, "A1"), "");
    }

    #[gpui::test]
    fn the_call_in_a_cell_is_edited_and_cancel_leaves_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(&[("A1", "=1+IF(B1,\"a\",\"b\")")], cx);
        press(vcx, "shift-f3");
        assert_eq!(dialog(&wb, vcx), "arguments");
        vcx.simulate_input("TRUE");
        press(vcx, "tab");
        // Words are put in quotes on leaving the box.
        vcx.simulate_input("north east");
        press(vcx, "tab");
        let entry = vcx.update(|_, cx| {
            let state = &wb.read(cx).state;
            state.editor().unwrap().buffer.text().to_owned()
        });
        assert_eq!(entry, "=1+IF(TRUE,\"north east\",\"b\")");
        press(vcx, "escape");
        assert_eq!(dialog(&wb, vcx), "none");
        assert_eq!(input(&wb, vcx, "A1"), "=1+IF(B1,\"a\",\"b\")");
        vcx.update(|_, cx| assert!(wb.read(cx).state.editor().is_none()));
    }

    #[gpui::test]
    fn cells_pointed_at_go_into_the_current_box(cx: &mut TestAppContext) {
        let (wb, vcx) = open(&[], cx);
        vcx.dispatch_action(InsertNamedFunction { name: "SUM" });
        vcx.run_until_parked();
        let at = |s: &str| s.parse::<CellRef>().unwrap();
        wb.update_in(vcx, |wb, window, cx| {
            wb.point_argument(at("C3"), false, window, cx);
            wb.point_argument(at("B2"), true, window, cx);
            wb.enter_argument(1, cx);
            wb.point_argument(at("D4"), false, window, cx);
            wb.point_argument(at("D5"), false, window, cx);
        });
        press(vcx, "enter");
        assert_eq!(input(&wb, vcx, "A1"), "=SUM(B2:C3,D5)");
    }

    #[gpui::test]
    fn a_formula_that_is_wrong_keeps_the_dialog_and_says_so(cx: &mut TestAppContext) {
        let (wb, vcx) = open(&[], cx);
        vcx.dispatch_action(InsertNamedFunction { name: "ABS" });
        vcx.run_until_parked();
        vcx.simulate_input("1+");
        press(vcx, "enter");
        vcx.update(|_, cx| {
            let Some(Form::Arguments(d)) = &wb.read(cx).forms.dialog else {
                panic!("closed");
            };
            assert!(d.error.is_some());
        });
        press(vcx, "escape");
        assert_eq!(input(&wb, vcx, "A1"), "");
    }

    #[test]
    fn words_find_functions_by_name_and_description() {
        assert_eq!(search("vlookup")[0].name, "VLOOKUP");
        assert!(search("loan payment").iter().any(|f| f.name == "PMT"));
        assert!(search("qqqq").is_empty());
    }
}
