//! Review > Spelling (F7), as Excel's dialog: the word that is not in the
//! dictionary or is said twice, what may have been meant, and the buttons
//! that pass over it, add it or change it. What is checked, and what the
//! buttons do, is `state/spelling.rs`. Here too is the custom dictionary's
//! dialog (Options > Proofing).

use std::collections::HashSet;

use gpui::{Context, Div, PromptLevel, SharedString, Stateful, Window, actions, prelude::*, px};
use zcel_core::TextBuffer;
use zcel_core::spelling::{Fault, Speller, SpellingOptions};

use super::dialog_field::{column, error_line, row};
use super::forms::Form;
use super::text_input::TextTarget;
use super::{
    Cancel, Confirm, Notice, Workbook, controls, dialog, dictionaries, settings, tokens, widgets,
};
use crate::state::{GridState, SpellCheck, SpellingStep};

actions!(zcel, [CheckSpelling]);

/// Excel's dialog is 486 wide, its column of buttons 103 and its list of
/// suggestions 88 high.
const DIALOG_W: f32 = 486.;
const BUTTONS_W: f32 = 103.;
const LIST_H: f32 = 88.;
const LANGUAGE_W: f32 = 225.;
/// The rows' ids start here, apart from other dialogs'.
const ROW_IDS: usize = 3000;

const ASK_BEGINNING: &str = "Do you want to continue checking at the beginning of the sheet?";
const COMPLETE: &str = "Spell check complete. You\u{2019}re good to go!";

/// What Options > Proofing sets, for every window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SpellingChoices {
    pub(super) options: SpellingOptions,
    /// The dictionary's code (see `dictionaries.rs`).
    pub(super) language: String,
}

impl Default for SpellingChoices {
    fn default() -> Self {
        Self {
            options: SpellingOptions::default(),
            language: dictionaries::OWN.to_owned(),
        }
    }
}

pub(super) struct SpellingDialog {
    check: SpellCheck,
    title: SharedString,
    /// "Not in Dictionary", which can be typed in.
    word: TextBuffer,
    suggestions: Vec<String>,
    picked: Option<usize>,
    /// Whether typing goes to the word, and not to the list.
    in_word: bool,
}

impl SpellingDialog {
    fn new(check: SpellCheck, language: usize) -> Self {
        let name = &dictionaries::languages()[language].name;
        Self {
            check,
            title: format!("Spelling: {name}").into(),
            word: TextBuffer::default(),
            suggestions: Vec::new(),
            picked: None,
            in_word: true,
        }
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.in_word.then_some(&mut self.word)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.in_word.then_some(&self.word)
    }

    /// Shows the word the check stopped at.
    fn show(&mut self) {
        let Some(stop) = self.check.stop().cloned() else {
            return;
        };
        self.suggestions = match stop.fault {
            Fault::Unknown => self.check.speller.suggestions(&stop.word),
            Fault::Repeated => Vec::new(),
        };
        self.picked = (!self.suggestions.is_empty()).then_some(0);
        self.word = TextBuffer::new(stop.word);
        self.word.select_all();
        self.in_word = true;
    }

    fn repeated(&self) -> bool {
        self.check
            .stop()
            .is_some_and(|s| s.fault == Fault::Repeated)
    }

    fn edited(&self) -> bool {
        self.check
            .stop()
            .is_some_and(|s| s.word != self.word.text())
    }

    /// What Change puts in the word's place: what was typed over it, or
    /// else the suggestion chosen.
    fn with(&self) -> Option<String> {
        if self.edited() {
            let typed = self.word.text().trim();
            return (!typed.is_empty()).then(|| typed.to_owned());
        }
        self.suggestions.get(self.picked?).cloned()
    }
}

impl Workbook {
    pub(super) fn spelling_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CheckSpelling, window, cx| {
            this.check_spelling(window, cx);
        }))
    }

    fn check_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.can_check_spelling() {
            cx.notify();
            return;
        }
        let language = dictionaries::place_of(&self.spelling.language);
        let dictionary = match dictionaries::load(language) {
            Ok(dictionary) => dictionary,
            Err(e) => return self.refuse_dictionary(language, &e, cx),
        };
        let custom = dictionaries::custom_words();
        let speller = Speller::new(dictionary, self.spelling.options, custom);
        let Some(check) = SpellCheck::new(&mut self.state, speller) else {
            cx.notify();
            return;
        };
        let dialog = SpellingDialog::new(check, language);
        self.run_spelling(Box::new(dialog), window, cx, SpellCheck::advance);
    }

    fn refuse_dictionary(&mut self, language: usize, error: &str, cx: &mut Context<Self>) {
        let name = &dictionaries::languages()[language].name;
        let text = format!("The {name} dictionary cannot be read: {error}.");
        self.notice = Some(Notice::error(text));
        cx.notify();
    }

    /// Takes a step of the check and shows where it came to: the word, the
    /// question at the end of the sheet, or that it is complete.
    fn run_spelling(
        &mut self,
        mut dialog: Box<SpellingDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut SpellCheck, &mut GridState) -> SpellingStep,
    ) {
        let before = dialog.check.speller.custom.clone();
        let mut step = SpellingStep::Done;
        self.apply(cx, |s| step = run(&mut dialog.check, s));
        let now = &dialog.check.speller.custom;
        if *now != before {
            let added: Vec<String> = now.difference(&before).cloned().collect();
            let removed = before.difference(now).cloned().collect();
            self.keep_custom_words(added, &removed);
        }
        match step {
            SpellingStep::Stop => {
                dialog.show();
                let form = Form::Spelling(dialog);
                if matches!(self.forms.dialog, Some(Form::Spelling(_))) {
                    self.forms.dialog = Some(form);
                    cx.notify();
                } else {
                    self.show_form(form, None, window, cx);
                }
            }
            SpellingStep::AskBeginning => {
                self.close_form(window, cx);
                let answers = ["Yes", "No"];
                let answer = window.prompt(PromptLevel::Info, ASK_BEGINNING, None, &answers, cx);
                cx.spawn_in(window, async move |this, cx| {
                    if answer.await == Ok(0) {
                        let _ = this.update_in(cx, |wb, window, cx| {
                            wb.run_spelling(dialog, window, cx, SpellCheck::go_on_from_beginning);
                        });
                    }
                })
                .detach();
            }
            SpellingStep::Done => {
                self.close_form(window, cx);
                drop(window.prompt(PromptLevel::Info, COMPLETE, None, &["OK"], cx));
            }
        }
    }

    fn keep_custom_words(&mut self, added: Vec<String>, removed: &HashSet<String>) {
        if let Err(e) = dictionaries::change_custom_words(added, removed) {
            let text = format!("The custom dictionary could not be saved: {e}");
            self.notice = Some(Notice::error(text));
        }
    }

    /// Runs `run` on the dialog open.
    fn spell(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut SpellCheck, &mut GridState) -> SpellingStep,
    ) {
        match self.forms.dialog.take() {
            Some(Form::Spelling(dialog)) => {
                // Still open, for the keyboard to stay where it is.
                self.run_spelling(dialog, window, cx, run);
                if self.forms.dialog.is_some() {
                    window.focus(&self.forms.focus, cx);
                }
            }
            other => self.forms.dialog = other,
        }
    }

    fn edit_spelling(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut SpellingDialog)) {
        if let Some(Form::Spelling(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn spelling_with(&self) -> Option<String> {
        match &self.forms.dialog {
            Some(Form::Spelling(d)) if d.repeated() && !d.edited() => Some(String::new()),
            Some(Form::Spelling(d)) => d.with(),
            _ => None,
        }
    }

    /// Change, or Delete for a word said twice.
    fn change_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(with) = self.spelling_with() {
            self.spell(window, cx, |c, s| c.change(s, &with));
        }
    }

    fn change_all_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(with) = self.spelling_with() {
            self.spell(window, cx, |c, s| c.change_all(s, &with));
        }
    }

    /// Changes the word and has it corrected as it is typed from now on.
    fn autocorrect_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(with), Some(Form::Spelling(d))) = (self.spelling_with(), &self.forms.dialog)
        else {
            return;
        };
        let Some(word) = d.check.stop().map(|s| s.word.clone()) else {
            return;
        };
        let mut options = self.state.autocorrect().clone();
        options.entries.retain(|(from, _)| *from != word);
        options.entries.push((word, with.clone()));
        self.put_autocorrect(options, cx);
        self.spell(window, cx, |c, s| c.change(s, &with));
    }

    /// Options...: the dialog waits while Options is open.
    fn spelling_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.forms.dialog.take() {
            Some(Form::Spelling(dialog)) => {
                self.waiting_spelling = Some(dialog);
                self.open_options_on("Proofing", window, cx);
            }
            other => self.forms.dialog = other,
        }
    }

    /// Goes on with the check that waited for Options, by what it now
    /// says.
    pub(super) fn resume_spelling(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.waiting_spelling.take() {
            self.respell(dialog, window, cx);
        }
    }

    /// Looks at the word again by the options, the language and the custom
    /// dictionary as they are now.
    fn respell(
        &mut self,
        mut dialog: Box<SpellingDialog>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = dictionaries::place_of(&self.spelling.language);
        let old = &mut dialog.check.speller;
        match dictionaries::load(language) {
            Ok(dictionary) => {
                let custom = dictionaries::custom_words();
                let mut speller = Speller::new(dictionary, self.spelling.options, custom);
                speller.ignored = std::mem::take(&mut old.ignored);
                *old = speller;
                let name = &dictionaries::languages()[language].name;
                dialog.title = format!("Spelling: {name}").into();
            }
            Err(e) => self.refuse_dictionary(language, &e, cx),
        }
        self.run_spelling(dialog, window, cx, SpellCheck::advance);
    }

    /// Has every window check as `choices` say, and keeps them.
    pub(super) fn put_spelling(&mut self, choices: SpellingChoices, cx: &mut Context<Self>) {
        settings::set_spelling(&choices);
        self.spelling = choices.clone();
        let this = cx.entity();
        cx.defer(move |cx| {
            for handle in cx.windows() {
                if let Some(handle) = handle.downcast::<Workbook>() {
                    let choices = choices.clone();
                    let _ = handle.update(cx, |wb, _, cx| {
                        if cx.entity() != this {
                            wb.spelling = choices;
                        }
                    });
                }
            }
        });
    }

    fn choose_language(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        let language = &dictionaries::languages()[place];
        if let Err(e) = dictionaries::load(place) {
            return self.refuse_dictionary(place, &e, cx);
        }
        let choices = SpellingChoices {
            language: language.code.clone(),
            ..self.spelling.clone()
        };
        self.put_spelling(choices, cx);
        match self.forms.dialog.take() {
            Some(Form::Spelling(dialog)) => self.respell(dialog, window, cx),
            other => self.forms.dialog = other,
        }
    }

    pub(super) fn spelling_panel(
        &self,
        d: &SpellingDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let repeated = d.repeated();
        let changes = d.with().is_some() || repeated;
        let (word_label, word_name) = if repeated {
            ("Repeated &Word:", "Repeated Word")
        } else {
            ("Not in &Dictionary:", "Not in Dictionary")
        };
        let word_label = dialog::label(word_label);
        let word = self.dialog_field(
            TextTarget::Form,
            word_name,
            d.word.text(),
            d.in_word,
            false,
            window,
            cx,
            |this, _, cx| this.edit_spelling(cx, |d| d.in_word = true),
        );
        let list_label = dialog::label("Suggestio&ns:");
        let edited = d.edited();
        let rows: Vec<_> = d
            .suggestions
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let picked = d.picked == Some(i) && !edited;
                widgets::row(
                    ROW_IDS + i,
                    SharedString::from(text.clone()),
                    picked,
                    picked && !d.in_word,
                    cx,
                    move |this, _, cx| {
                        this.edit_spelling(cx, |d| {
                            d.picked = Some(i);
                            d.in_word = false;
                            if let Some(stop) = d.check.stop() {
                                d.word = TextBuffer::new(stop.word.clone());
                            }
                        });
                    },
                )
            })
            .collect();
        let none = rows.is_empty() && !repeated;
        let list = widgets::list_box("Suggestions", LIST_H)
            .children(rows)
            .when(none, |el| {
                el.child(widgets::disabled_label("(No Suggestions)").px_1())
            });
        let language_label = dialog::label("Dic&tionary language:");
        let names: Vec<SharedString> = dictionaries::languages()
            .iter()
            .map(|l| l.name.clone())
            .collect();
        let language = widgets::combo(
            "Dictionary language",
            &names,
            Some(dictionaries::place_of(&self.spelling.language)),
            &[],
            LANGUAGE_W,
            cx,
            |this, i, window, cx| this.choose_language(i, window, cx),
        );
        let ignore = |this: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            this.spell(w, cx, SpellCheck::ignore_once);
        };
        // Enter changes the word when there is something to change it to.
        let ignore = if changes {
            dialog::button("&Ignore Once", cx, ignore)
        } else {
            dialog::default_button("&Ignore Once", cx, ignore)
        };
        let press = |label: &'static str,
                     on: bool,
                     cx: &mut Context<Self>,
                     press: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let el = if on {
                dialog::button(label, cx, press)
            } else {
                dialog::disabled_button(label)
            };
            el.w_full()
        };
        let ignore_all = press("I&gnore All", !repeated, cx, |this, w, cx| {
            this.spell(w, cx, SpellCheck::ignore_all);
        });
        let add = press("&Add to Dictionary", !repeated, cx, |this, w, cx| {
            this.spell(w, cx, SpellCheck::add);
        });
        let (change_label, all_label) = if repeated {
            ("&Delete", "D&elete All")
        } else {
            ("&Change", "Change A&ll")
        };
        let change = if changes {
            dialog::default_button(change_label, cx, Self::change_spelling)
        } else {
            dialog::disabled_button(change_label)
        };
        let all = changes && !repeated;
        let change_all = press(all_label, all, cx, Self::change_all_spelling);
        let auto = press("AutoCo&rrect", all, cx, Self::autocorrect_spelling);
        let options = dialog::button("&Options...", cx, Self::spelling_options);
        let undo = press("&Undo Last", d.check.can_undo(), cx, |this, w, cx| {
            this.spell(w, cx, SpellCheck::undo_last);
        });
        let cancel = if d.check.changed() { "Close" } else { "Cancel" };
        let cancel = dialog::button(cancel, cx, Self::close_form);
        let gap = px(tokens::SPACE_6);
        self.form_panel(d.title.clone(), DIALOG_W, window, cx)
            .child(
                row()
                    .items_start()
                    .gap(px(tokens::SPACE_12))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(word_label)
                            .child(word)
                            .child(list_label.mt_2())
                            .child(list)
                            .child(row().mt_2().child(language_label).child(language)),
                    )
                    .child(
                        column()
                            .w(px(BUTTONS_W))
                            .flex_none()
                            .mt_4()
                            .gap(gap)
                            .child(ignore.w_full())
                            .child(ignore_all)
                            .child(add)
                            .child(change.w_full().mt_3())
                            .child(change_all)
                            .child(auto),
                    ),
            )
            .child(dialog::buttons([options, undo.w_auto(), cancel]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.spelling_with().is_some() {
                    this.change_spelling(window, cx);
                } else {
                    this.spell(window, cx, SpellCheck::ignore_once);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

/// The custom dictionary's words, to look at and change.
pub(super) struct CustomDictionaryDialog {
    words: Vec<String>,
    was: HashSet<String>,
    word: TextBuffer,
    in_word: bool,
    error: Option<String>,
}

impl CustomDictionaryDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.in_word.then_some(&mut self.word)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.in_word.then_some(&self.word)
    }

    fn current(&self) -> Option<usize> {
        let word = self.word.text().trim();
        self.words.iter().position(|w| w == word)
    }

    fn sort(&mut self) {
        self.words
            .sort_by_cached_key(|w| (w.to_lowercase(), w.clone()));
    }

    /// Whether there was a word to add; one with a space is refused.
    fn add(&mut self) {
        let word = self.word.text().trim().to_owned();
        if word.contains(char::is_whitespace) {
            self.error = Some("A word cannot have a space in it.".to_owned());
            return;
        }
        if !word.is_empty() && self.current().is_none() {
            self.words.push(word);
            self.sort();
        }
        self.word = TextBuffer::default();
        self.in_word = true;
    }

    fn delete(&mut self) {
        if let Some(at) = self.current() {
            self.words.remove(at);
            self.word = TextBuffer::default();
            self.in_word = true;
        }
    }
}

impl Workbook {
    pub(super) fn open_custom_dictionary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let was = dictionaries::custom_words();
        let mut dialog = CustomDictionaryDialog {
            words: was.iter().cloned().collect(),
            was,
            word: TextBuffer::default(),
            in_word: true,
            error: None,
        };
        dialog.sort();
        self.open_form_over(Form::CustomDictionary(dialog), window, cx);
    }

    fn edit_custom_dictionary(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut CustomDictionaryDialog),
    ) {
        if let Some(Form::CustomDictionary(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    fn apply_custom_dictionary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A word typed and not yet added is added.
        self.edit_custom_dictionary(cx, CustomDictionaryDialog::add);
        let Some(Form::CustomDictionary(d)) = &self.forms.dialog else {
            return;
        };
        if d.error.is_some() {
            return;
        }
        let now: HashSet<String> = d.words.iter().cloned().collect();
        let added = now.difference(&d.was).cloned().collect();
        let removed = d.was.difference(&now).cloned().collect();
        self.close_form(window, cx);
        self.keep_custom_words(added, &removed);
    }

    pub(super) fn custom_dictionary_panel(
        &self,
        d: &CustomDictionaryDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let label = dialog::label("&Word:");
        let word = self.dialog_field(
            TextTarget::Form,
            "Word",
            d.word.text(),
            d.in_word,
            false,
            window,
            cx,
            |this, _, cx| this.edit_custom_dictionary(cx, |d| d.in_word = true),
        );
        let current = d.current();
        let rows: Vec<_> = d
            .words
            .iter()
            .enumerate()
            .map(|(i, text)| {
                let picked = current == Some(i);
                widgets::row(
                    ROW_IDS + i,
                    SharedString::from(text.clone()),
                    picked,
                    picked && !d.in_word,
                    cx,
                    move |this, _, cx| {
                        this.edit_custom_dictionary(cx, |d| {
                            d.word = TextBuffer::new(d.words[i].clone());
                            d.in_word = false;
                        });
                    },
                )
            })
            .collect();
        let list = widgets::list_box("Dictionary", LIST_H * 2.).children(rows);
        let add = dialog::button("&Add", cx, |this, _, cx| {
            this.dialog_keys.enter_field();
            this.edit_custom_dictionary(cx, CustomDictionaryDialog::add);
        });
        let delete = if current.is_some() {
            dialog::button("&Delete", cx, |this, _, cx| {
                this.dialog_keys.enter_field();
                this.edit_custom_dictionary(cx, CustomDictionaryDialog::delete);
            })
        } else {
            dialog::disabled_button("&Delete")
        };
        let width = px(controls::BUTTON_W);
        self.form_panel("Custom Dictionary", 320., window, cx)
            .child(column().gap_1().child(label).child(word))
            .child(list.mt_2())
            .child(
                row()
                    .mt_1()
                    .justify_end()
                    .child(add.min_w(width))
                    .child(delete.min_w(width)),
            )
            .children(error_line(d.error.as_deref()))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_custom_dictionary),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_custom_dictionary(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open<'a>(
        cx: &'a mut TestAppContext,
        cells: &[(&str, &str)],
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (at, text) in cells {
            book.set_input(sheet, at.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        wb.update_in(vcx, |wb, window, cx| window.focus(&wb.focus, cx));
        vcx.run_until_parked();
        press(vcx, "f7");
        (wb, vcx)
    }

    fn press(vcx: &mut VisualTestContext, keys: &str) {
        vcx.simulate_keystrokes(keys);
        vcx.run_until_parked();
    }

    fn input(wb: &Entity<Workbook>, vcx: &VisualTestContext, cell: &str) -> String {
        let at: CellRef = cell.parse().unwrap();
        wb.read_with(vcx, |wb, _| {
            wb.state.input(at).unwrap_or_default().to_string()
        })
    }

    fn is_open(wb: &Entity<Workbook>, vcx: &VisualTestContext) -> bool {
        wb.read_with(vcx, |wb, _| {
            matches!(wb.forms.dialog, Some(Form::Spelling(_)))
        })
    }

    #[gpui::test]
    fn f7_shows_the_word_and_what_was_meant(cx: &mut TestAppContext) {
        let (wb, vcx) = open(
            cx,
            &[
                ("A1", "Quarterly"),
                ("B2", "We recieved it"),
                ("B3", "xqzt"),
            ],
        );
        let frame = seen::last_frame();
        let of = |role: Role, name: &str| {
            frame
                .iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Spelling: English (United States)");
        let word = of(Role::TextInput, "Not in Dictionary");
        assert_eq!(word.value.as_deref(), Some("recieved"));
        of(Role::ListBoxOption, "received");
        of(Role::ComboBox, "Dictionary language");
        for name in [
            "Ignore Once",
            "Ignore All",
            "Add to Dictionary",
            "Change",
            "Change All",
            "AutoCorrect",
            "Options...",
            "Cancel",
        ] {
            assert!(!of(Role::Button, name).disabled, "{name}");
        }
        assert!(of(Role::Button, "Undo Last").disabled);
        let active = wb.read_with(vcx, |wb, _| wb.state.active());
        assert_eq!(active, "B2".parse().unwrap());

        // Enter changes the word, as one step to undo.
        press(vcx, "enter");
        assert_eq!(input(&wb, vcx, "B2"), "We received it");
        let frame = seen::last_frame();
        let button = |name: &str| frame.iter().find(|a| a.label == name).unwrap();
        assert!(button("Change").disabled && button("Change All").disabled);
        assert!(!button("Close").disabled && !button("Undo Last").disabled);
        press(vcx, "alt-u");
        assert_eq!(input(&wb, vcx, "B2"), "We recieved it");
        press(vcx, "alt-c escape");
        assert!(!is_open(&wb, vcx));
        press(vcx, crate::workbook::primary("z"));
        assert_eq!(input(&wb, vcx, "B2"), "We recieved it");
        wb.read_with(vcx, |wb, _| assert!(!wb.state.can_undo()));
    }

    #[gpui::test]
    fn a_word_typed_over_the_wrong_one_is_put_in_its_place(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "xqzt sales"), ("A2", "the the end")]);
        vcx.simulate_input("Net");
        press(vcx, "alt-c");
        assert_eq!(input(&wb, vcx, "A1"), "Net sales");
        let frame = seen::last_frame();
        assert!(frame.iter().any(|a| a.label == "Repeated Word"));
        press(vcx, "alt-d");
        assert_eq!(input(&wb, vcx, "A2"), "the  end");
        assert!(!is_open(&wb, vcx));
        assert_eq!(vcx.pending_prompt().unwrap().0, COMPLETE);
    }

    #[gpui::test]
    fn at_the_end_it_asks_whether_to_go_on_from_the_beginning(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "helo"), ("A2", "wrld"), ("A3", "fine")]);
        press(vcx, "escape");
        wb.update(vcx, |wb, _| {
            wb.state.select("A2".parse().unwrap(), false);
        });
        press(vcx, "f7 alt-i");
        assert_eq!(vcx.pending_prompt().unwrap().0, ASK_BEGINNING);
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| match &wb.forms.dialog {
            Some(Form::Spelling(d)) => assert_eq!(d.word.text(), "helo"),
            _ => panic!("no dialog"),
        });
        press(vcx, "alt-g");
        assert_eq!(vcx.pending_prompt().unwrap().0, COMPLETE);
    }

    #[gpui::test]
    fn autocorrect_changes_the_word_and_keeps_the_pair(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "wrld")]);
        press(vcx, "alt-r");
        assert_eq!(input(&wb, vcx, "A1"), "world");
        wb.read_with(vcx, |wb, _| {
            let pair = ("wrld".to_owned(), "world".to_owned());
            assert!(wb.state.autocorrect().entries.contains(&pair));
        });
    }

    #[gpui::test]
    fn options_go_back_to_the_check(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "wrld HELO")]);
        press(vcx, "alt-o");
        let frame = seen::last_frame();
        let flag = "Ignore words in UPPERCASE";
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::CheckBox && a.label == flag)
        );
        assert!(!is_open(&wb, vcx));
        press(vcx, "alt-u enter");
        assert!(is_open(&wb, vcx));
        press(vcx, "alt-i");
        wb.read_with(vcx, |wb, _| {
            assert!(!wb.spelling.options.ignore_uppercase);
            match &wb.forms.dialog {
                Some(Form::Spelling(d)) => assert_eq!(d.word.text(), "HELO"),
                _ => panic!("no dialog"),
            }
        });
    }

    #[gpui::test]
    fn words_go_into_the_custom_dictionary_and_out(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "xqaddword")]);
        press(vcx, "alt-a");
        assert!(!is_open(&wb, vcx));
        assert!(dictionaries::custom_words().contains("xqaddword"));
        vcx.simulate_prompt_answer("OK");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_options_on("Proofing", window, cx);
        });
        vcx.run_until_parked();
        press(vcx, "alt-c");
        assert!(
            seen::last_frame()
                .iter()
                .any(|a| a.label == "Custom Dictionary")
        );
        vcx.simulate_input("xqaddword");
        press(vcx, "alt-d enter");
        assert!(!dictionaries::custom_words().contains("xqaddword"));
    }

    #[gpui::test]
    fn a_protected_sheet_is_not_checked(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, &[("A1", "wrld")]);
        press(vcx, "escape");
        wb.update(vcx, |wb, _| {
            wb.state.protect_sheet(Default::default(), "");
        });
        press(vcx, "f7");
        assert!(!is_open(&wb, vcx));
        assert!(!vcx.has_pending_prompt());
    }
}
