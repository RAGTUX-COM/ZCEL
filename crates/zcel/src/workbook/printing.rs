//! Printing on a printer zcel chooses itself (`printers.rs`): what the
//! Print page's settings say of it, and the job they make. The page's
//! other settings, which are the sheet's, are in `preview.rs`, and the ways
//! to print that leave it to the system in `print.rs`.

use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*, px};
use zcel_core::TextBuffer;
use zcel_core::print::{PrintWhat, paper_size};

use super::document::Notice;
use super::print::too_many_pages;
use super::printers::{self, Abilities, Ended, Failure, Order, Pages, Printer, Printers, Sides};
use super::text_input::TextTarget;
use super::tokens;
use super::{Workbook, colors, widgets};

/// The most copies Excel's Print page takes.
const MOST_COPIES: u32 = 32_767;

/// The longest name of a job, in letters: some drivers have little room.
const LONGEST_TITLE: usize = 120;

/// A field of the Print page that is typed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Copies,
    From,
    To,
}

/// What is known of the system's printers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Known {
    #[default]
    Looking,
    /// The default printer first.
    Found(Vec<Printer>),
    Failed(Failure),
}

/// The Print page's settings of the printer and the job. The printer and
/// the sides stay as long as the window does, the rest while the page is
/// shown.
#[derive(Default)]
pub(super) struct Settings {
    known: Known,
    chosen: Option<String>,
    /// What the chosen printer can do, once it has said.
    abilities: Option<(String, Abilities)>,
    /// As chosen here; else as the printer does by itself.
    sides: Option<Sides>,
    uncollated: bool,
    texts: [TextBuffer; 3],
    typing: Option<Field>,
    /// Why the button did nothing.
    error: Option<String>,
}

impl Settings {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.error = None;
        let field = self.typing?;
        Some(&mut self.texts[field as usize])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        Some(&self.texts[self.typing? as usize])
    }

    fn text(&self, field: Field) -> &str {
        self.texts[field as usize].text()
    }

    fn printer(&self) -> Option<&Printer> {
        let Known::Found(printers) = &self.known else {
            return None;
        };
        let chosen = self.chosen.as_ref()?;
        printers.iter().find(|p| p.name == *chosen)
    }

    fn can(&self) -> Option<&Abilities> {
        let (name, can) = self.abilities.as_ref()?;
        (Some(name) == self.chosen.as_ref()).then_some(can)
    }

    /// The sides pages go on, as the printer can.
    fn sides(&self) -> Sides {
        match self.can() {
            Some(can) if can.two_sided => self.sides.unwrap_or(can.sides),
            Some(_) => Sides::One,
            None => self.sides.unwrap_or_default(),
        }
    }

    /// Takes the list of printers: the one chosen before is kept if it is
    /// still there.
    fn found(&mut self, printers: Result<Vec<Printer>, Failure>) {
        self.known = match printers {
            Ok(printers) => Known::Found(printers::listed(printers)),
            Err(why) => Known::Failed(why),
        };
        if self.printer().is_none() {
            self.chosen = match &self.known {
                Known::Found(printers) => printers.first().map(|p| p.name.clone()),
                _ => None,
            };
        }
    }

    /// Why the pages are opened as a PDF and not printed, once it is known
    /// that they cannot be.
    fn no_printer(&self) -> Option<String> {
        match &self.known {
            Known::Found(printers) if printers.is_empty() => {
                Some("There is no printer to print on.".to_owned())
            }
            Known::Failed(why) => Some(why.said("Windows")),
            _ => None,
        }
    }

    /// The copies and the pages asked for, the first and the one after the
    /// last from 0, of a job of `count`; or what is wrong with them.
    fn numbers(&self, count: usize) -> Result<(u32, (usize, usize)), String> {
        let copies = self.text(Field::Copies).trim().parse::<u32>().ok();
        let copies = copies.filter(|n| (1..=MOST_COPIES).contains(n));
        let copies =
            copies.ok_or_else(|| format!("Copies must be a number from 1 to {MOST_COPIES}."))?;
        let page = |field: Field, none: usize| match self.text(field).trim() {
            "" => Some(none),
            text => text.parse::<usize>().ok().filter(|n| *n > 0),
        };
        let (from, to) = (page(Field::From, 1), page(Field::To, count.max(1)));
        let (Some(from), Some(to)) = (from, to) else {
            return Err("Pages are numbers from 1 on.".to_owned());
        };
        if from > to && !self.text(Field::To).trim().is_empty() {
            return Err("The first page is after the last.".to_owned());
        }
        if from > count {
            return Err(match count {
                0 => "There is nothing to print.".to_owned(),
                1 => "There is only 1 page.".to_owned(),
                n => format!("There are only {n} pages."),
            });
        }
        let pages = (from - 1, to.min(count));
        if pages.1 - pages.0 > zcel_io::MAX_PAGES {
            return Err(too_many_pages(pages.1 - pages.0));
        }
        Ok((copies, pages))
    }

    fn step(&mut self, field: Field, up: bool, pages: usize) {
        let most = match field {
            Field::Copies => MOST_COPIES as usize,
            _ => pages.max(1),
        };
        let now = self.text(field).trim().parse::<usize>().ok();
        let next = match (now, up) {
            (Some(n), true) => n + 1,
            (Some(n), false) => n.saturating_sub(1),
            // From nothing: the first page, or the last.
            (None, _) if field == Field::To => most,
            (None, _) => 1,
        };
        let mut text = TextBuffer::new(next.clamp(1, most).to_string());
        text.select_all();
        self.texts[field as usize] = text;
        self.error = None;
    }
}

/// What the status bar says of a job that was sent.
fn sent(printer: &str, pages: usize, copies: u32) -> String {
    let pages = match pages {
        1 => "1 page".to_owned(),
        n => format!("{n} pages"),
    };
    match copies {
        1 => format!("Sent {pages} to \u{201c}{printer}\u{201d}."),
        n => format!("Sent {n} copies of {pages} to \u{201c}{printer}\u{201d}."),
    }
}

impl Workbook {
    /// What Print Active Sheets prints: the sheet shown, and those grouped
    /// with it.
    pub(super) fn active_sheets(&self) -> PrintWhat {
        match self.state.grouped_sheets() {
            sheets if sheets.is_empty() => PrintWhat::Sheet,
            sheets => PrintWhat::Sheets(sheets),
        }
    }

    /// The Print page is shown: one copy of all pages, and the printers
    /// asked for afresh, one may have come or gone.
    pub(super) fn look_for_printers(&mut self, cx: &mut Context<Self>) {
        let settings = &mut self.print_ui.printing;
        settings.texts = [
            TextBuffer::new("1"),
            TextBuffer::default(),
            TextBuffer::default(),
        ];
        settings.typing = None;
        settings.error = None;
        settings.uncollated = false;
        let Some(printers) = printers::of(cx) else {
            return;
        };
        let asked = cx.background_executor().spawn({
            let printers = printers.clone();
            async move { printers.list() }
        });
        cx.spawn(async move |this, cx| {
            let found = asked.await;
            let _ = this.update(cx, |wb, cx| {
                wb.print_ui.printing.found(found);
                wb.ask_printer(printers, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the chosen printer what it can do.
    fn ask_printer(&mut self, printers: Arc<dyn Printers>, cx: &mut Context<Self>) {
        let Some(name) = self.print_ui.printing.chosen.clone() else {
            return;
        };
        let asked = cx.background_executor().spawn({
            let name = name.clone();
            async move { printers.abilities(&name) }
        });
        cx.spawn(async move |this, cx| {
            // A printer that does not answer is asked again when it prints,
            // and says why then.
            let Ok(can) = asked.await else { return };
            let _ = this.update(cx, |wb, cx| {
                let settings = &mut wb.print_ui.printing;
                if settings.chosen.as_ref() == Some(&name) {
                    settings.abilities = Some((name, can));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn choose_printer(&mut self, name: String, cx: &mut Context<Self>) {
        self.print_ui.printing.chosen = Some(name);
        self.print_ui.printing.error = None;
        if let Some(printers) = printers::of(cx) {
            self.ask_printer(printers, cx);
        }
        cx.notify();
    }

    /// Whether the Print button does anything now: not while the printers
    /// are looked for.
    pub(super) fn can_print_now(&self, cx: &gpui::App) -> bool {
        printers::of(cx).is_none() || self.print_ui.printing.known != Known::Looking
    }

    /// The Print button. Leaves the page once a job is on its way.
    pub(super) fn print_pressed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let system = printers::of(cx);
        let settings = &self.print_ui.printing;
        let printer = settings.printer().map(|p| p.name.clone());
        let (Some(printers), Some(printer)) = (system.clone(), printer) else {
            // With the system's dialog, or as a PDF where there is no
            // printer.
            let instead = system.and_then(|_| settings.no_printer());
            self.print_pages(instead, window, cx);
            self.close_backstage(window, cx);
            return;
        };
        let count = self.print_ui.preview.as_ref().map_or(0, |p| p.pages());
        let (copies, pages) = match settings.numbers(count) {
            Ok(numbers) => numbers,
            Err(why) => {
                self.print_ui.printing.error = Some(why);
                cx.notify();
                return;
            }
        };
        let mut title = format!(
            "{} - {}",
            self.stem(),
            self.state.book.sheet_name(self.state.sheet())
        );
        if let Some((at, _)) = title.char_indices().nth(LONGEST_TITLE) {
            title.truncate(at);
        }
        let order = Order {
            printer,
            title,
            pages,
            copies,
            collated: !settings.uncollated,
            // As the printer does by itself, which it may not have said yet.
            sides: settings.sides,
        };
        self.print_on(printers, order, window, cx);
        self.close_backstage(window, cx);
    }

    /// Prints a copy of the book as it is now, off the UI thread.
    fn print_on(
        &mut self,
        printers: Arc<dyn Printers>,
        order: Order,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // One at a time.
        let Some(progress) = self.start_progress(true, window, cx) else {
            self.notice = Some(Notice::warning(
                "Something is being printed or exported still",
            ));
            cx.notify();
            return;
        };
        self.state.redraw_all_linked_pictures();
        let book = self.state.book.clone();
        let sheet = self.state.sheet();
        let context = super::print::header_context(self, sheet);
        let what = self.print_ui.preview.as_ref();
        let what = what.map_or_else(|| self.active_sheets(), |p| p.what.clone());
        self.notice = Some(Notice::info(format!(
            "Printing on \u{201c}{}\u{201d}\u{2026}",
            order.printer
        )));
        cx.notify();
        let job = cx.background_executor().spawn({
            let order = order.clone();
            async move {
                let pages = Pages::of(book, sheet, what, context);
                printers::print(&*printers, &order, &pages, &|done, of| {
                    progress.go_on(done, of)
                })
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let ended = job.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                wb.end_progress(window, cx);
                wb.notice = Some(match ended {
                    Ok(Ended::Sent) => {
                        let pages = order.pages.1 - order.pages.0;
                        Notice::info(sent(&order.printer, pages, order.copies))
                    }
                    Ok(Ended::Stopped(0)) => {
                        Notice::info("Printing was cancelled. Nothing was printed.")
                    }
                    // Many printers begin before they have all of a job.
                    Ok(Ended::Stopped(_)) => Notice::info(
                        "Printing was cancelled. Pages that were sent may still come out.",
                    ),
                    Err(why @ Failure::Cancelled) => Notice::info(why.said(&order.printer)),
                    Err(why) => Notice::error(why.said(&order.printer)),
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// A number of the page that is typed in, or shown greyed where the
    /// system's dialog asks for it.
    #[track_caller]
    fn number_spin(
        &self,
        field: Field,
        name: &'static str,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let settings = &self.print_ui.printing;
        if !self.chooses_printer(cx) {
            let text = if field == Field::Copies { "1" } else { "" };
            return widgets::disabled_spin(name, text, width);
        }
        let text = settings.text(field).to_owned();
        let pages = self.print_ui.preview.as_ref().map_or(0, |p| p.pages());
        self.dialog_spin(
            TextTarget::Backstage,
            name,
            &text,
            settings.typing == Some(field),
            width,
            window,
            cx,
            move |this, _, cx| {
                let settings = &mut this.print_ui.printing;
                if settings.typing != Some(field) {
                    settings.typing = Some(field);
                    settings.texts[field as usize].select_all();
                }
                cx.notify();
            },
            move |this, up, _, cx| {
                this.print_ui.printing.step(field, up, pages);
                cx.notify();
            },
        )
    }

    /// Whether the page's settings of the printer do anything: zcel prints
    /// by itself here, and there is a printer.
    fn chooses_printer(&self, cx: &gpui::App) -> bool {
        printers::of(cx).is_some() && self.print_ui.printing.printer().is_some()
    }

    pub(super) fn copies_spin(
        &self,
        width: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.number_spin(Field::Copies, "Copies", width, window, cx)
    }

    /// The Printer heading's combo box and what it says of the printer.
    pub(super) fn printer_choice(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let settings = &self.print_ui.printing;
        let shown = |text: &str| widgets::disabled_combo("Printer", text.to_owned(), width);
        let (combo, said) = if printers::of(cx).is_none() {
            let text = if cfg!(target_os = "windows") {
                "No printer"
            } else {
                "Chosen in the system's Print dialog"
            };
            (shown(text), None)
        } else {
            match &settings.known {
                Known::Looking => (shown("Looking for printers\u{2026}"), None),
                Known::Found(printers) if !printers.is_empty() => {
                    let names: Vec<SharedString> =
                        printers.iter().map(|p| p.name.clone().into()).collect();
                    let at = printers
                        .iter()
                        .position(|p| Some(&p.name) == settings.chosen.as_ref());
                    let combo = widgets::combo(
                        "Printer",
                        &names.clone(),
                        at,
                        &[],
                        width,
                        cx,
                        move |this, i, _, cx| {
                            if let Some(name) = names.get(i) {
                                this.choose_printer(name.to_string(), cx);
                            }
                        },
                    );
                    (combo, settings.printer().map(|p| p.state.said().to_owned()))
                }
                _ => {
                    let why = settings.no_printer().unwrap_or_default();
                    let said = format!("{why} Print opens the pages as a PDF.");
                    (shown("No printer"), Some(said))
                }
            }
        };
        div()
            .mb(px(tokens::SPACE_6))
            .flex()
            .flex_col()
            .child(combo)
            .children(said.map(|text| said_under(Role::Label, "printer-state", text, width)))
    }

    /// The Pages, Two-Sided and Collation settings.
    pub(super) fn job_settings(
        &self,
        (width, spin): (f32, f32),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let settings = &self.print_ui.printing;
        let chooses = self.chooses_printer(cx);
        let pages = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_6))
            .when(!chooses, |d| d.text_color(colors::fg_disabled()))
            .child("Pages:")
            .child(self.number_spin(Field::From, "Pages from", spin, window, cx))
            .child("to")
            .child(self.number_spin(Field::To, "Pages to", spin, window, cx));
        let row = |el: Stateful<Div>| div().mb(px(tokens::SPACE_6)).flex().child(el);
        let (sides, collated) = if chooses {
            let two_sided = settings.can().is_some_and(|can| can.two_sided);
            let offered = &Sides::ALL[..if two_sided { 3 } else { 1 }];
            let labels: Vec<SharedString> = offered.iter().map(|s| s.label().into()).collect();
            let at = offered.iter().position(|s| *s == settings.sides());
            let sides = widgets::combo("Sides", &labels, at, &[], width, cx, |this, i, _, cx| {
                this.print_ui.printing.sides = Sides::ALL.get(i).copied();
                cx.notify();
            });
            let collated = widgets::combo(
                "Collated",
                &[
                    "Collated (1,2,3 1,2,3)".into(),
                    "Uncollated (1,1 2,2 3,3)".into(),
                ],
                Some(usize::from(settings.uncollated)),
                &[],
                width,
                cx,
                |this, i, _, cx| {
                    this.print_ui.printing.uncollated = i == 1;
                    cx.notify();
                },
            );
            (sides, collated)
        } else {
            (
                widgets::disabled_combo("Sides", Sides::One.label(), width),
                widgets::disabled_combo("Collated", "Collated", width),
            )
        };
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .mb(px(tokens::SPACE_6))
                    .child(pages)
                    .children(settings.error.clone().map(|error| {
                        // Read out as it appears.
                        said_under(Role::Alert, "printing-error", error, width)
                            .text_color(colors::danger_fg())
                    })),
            )
            .child(row(sides))
            .child(row(collated))
    }

    /// Said under the paper sizes when the printer has not the one the
    /// sheet is set up for.
    pub(super) fn paper_said(
        &self,
        paper: u32,
        width: f32,
        cx: &gpui::App,
    ) -> Option<Stateful<Div>> {
        if !self.chooses_printer(cx) {
            return None;
        }
        let can = self.print_ui.printing.can()?;
        let paper = paper_size(paper)?;
        let lacks = !can.papers.is_empty() && !can.papers.contains(&paper.code);
        lacks.then(|| {
            let said = format!(
                "The printer does not list {} paper. Pages larger than its own are made to fit.",
                paper.name
            );
            said_under(Role::Label, "printer-paper", said, width)
        })
    }
}

/// A line of small print under a setting.
fn said_under(role: Role, id: &'static str, text: String, width: f32) -> Stateful<Div> {
    use super::a11y_shell::Access;
    Access::new(role, text.clone())
        .apply(div().id(id))
        .w(px(width))
        .mt(px(tokens::SPACE_4))
        .text_color(colors::fg3())
        .child(text)
}

#[cfg(test)]
mod tests;
