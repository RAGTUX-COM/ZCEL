//! Commands of the ribbon over what the grid already models, which need
//! no dialog of their own: Home's Orientation list, AutoFit and Move or
//! Copy Sheet; Page Layout's margins, orientation, paper, Scale to Fit
//! and what prints of the gridlines and headings; Formulas' Calculation
//! Options; and Review's way through the notes and comments. What each
//! does to the book is in `state/` (`styling.rs`, `sizes.rs`, `notes.rs`,
//! `print.rs`).

use std::borrow::Cow;

use gpui::{
    Action, Context, Div, MenuItem, MouseButton, MouseDownEvent, SharedString, Stateful, Window,
    actions, div, prelude::*,
};
use zcel_core::print::{Margins, Orientation};
use zcel_core::{Rotation, SheetVisibility};

use super::dialog_field::column;
use super::document::Notice;
use super::forms::Form;
use super::{Cancel, Confirm, Workbook, controls, dialog, widgets};

actions!(
    zcel,
    [
        AutoFitRowHeight,
        AutoFitColumnWidth,
        MoveOrCopySheet,
        PreviousNote,
        NextNote,
        PreviousComment,
        NextComment,
        ToggleNoteShown,
        ShowAllNotes,
        TogglePrintGridlines,
        TogglePrintHeadings,
    ]
);

/// An item of Home > Orientation: turns the selection's text so.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct TurnText {
    pub rotation: Rotation,
}

/// The margins of Page Layout > Margins' list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarginPreset {
    Normal,
    Wide,
    Narrow,
}

impl MarginPreset {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Wide, Self::Narrow];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Wide => "Wide",
            Self::Narrow => "Narrow",
        }
    }

    /// The margins, in inches, as Excel's list gives them.
    pub fn margins(self) -> Margins {
        let (side, top, header) = match self {
            Self::Normal => (0.7, 0.75, 0.3),
            Self::Wide => (1., 1., 0.5),
            Self::Narrow => (0.25, 0.75, 0.3),
        };
        Margins {
            left: side,
            right: side,
            top,
            bottom: top,
            header,
            footer: header,
        }
    }

    /// The preset these margins are, if they are one.
    pub fn of(margins: &Margins) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.margins() == *margins)
    }
}

/// Page Layout > Margins: one of the list's three.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetMargins {
    pub preset: MarginPreset,
}

/// Page Layout > Orientation: Portrait or Landscape.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetPageOrientation {
    pub landscape: bool,
}

/// Page Layout > Size: a paper, by the number files give it.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetPaper {
    pub paper: u32,
}

/// Scale to Fit's Width (`tall` false) and Height: so many pages, or
/// with 0 as many as it takes (Automatic).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FitPages {
    pub tall: bool,
    pub pages: u32,
}

/// Scale to Fit's Scale, in percent.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetPrintScale {
    pub percent: u16,
}

/// How the workbook calculates, as Calculation Options lists it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum CalcMode {
    #[default]
    Automatic,
    ExceptTables,
    Manual,
}

impl CalcMode {
    pub const ALL: [Self; 3] = [Self::Automatic, Self::ExceptTables, Self::Manual];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::ExceptTables => "Automatic Except for Data Tables",
            Self::Manual => "Manual",
        }
    }

    pub fn of(settings: &zcel_core::CalcSettings) -> Self {
        match (settings.automatic, settings.tables_on_request) {
            (false, _) => Self::Manual,
            (true, true) => Self::ExceptTables,
            (true, false) => Self::Automatic,
        }
    }
}

/// Formulas > Calculation Options: one of the list's three.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SetCalculation {
    pub mode: CalcMode,
}

/// The papers Page Layout > Size lists, by the numbers files give them:
/// Excel lists the printer's, and these are the ones most printers have.
const PAPERS: [u32; 12] = [1, 5, 7, 8, 9, 11, 12, 13, 20, 27, 28, 37];

/// The scale a sheet prints at, as Excel takes it: 10 to 400 percent.
pub const SCALES: std::ops::RangeInclusive<u16> = 10..=400;

/// The percent typed into the Scale box ("80" or "80%"), if Excel takes
/// it.
pub fn typed_scale(typed: &str) -> Option<u16> {
    let percent: u16 = typed.trim().trim_end_matches('%').trim().parse().ok()?;
    SCALES.contains(&percent).then_some(percent)
}

/// What the ribbon shows of how the sheet prints.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageFacts {
    pub landscape: bool,
    pub paper: u32,
    pub margins: Option<MarginPreset>,
    /// The pages it is fitted to across and down; `None` is Automatic.
    pub wide: Option<u32>,
    pub tall: Option<u32>,
    pub scale: u16,
    pub gridlines: bool,
    pub headings: bool,
}

impl PageFacts {
    pub fn read(setup: &zcel_core::print::PageSetup) -> Self {
        let fit = |pages: u32| (setup.fit_to_page && pages > 0).then_some(pages);
        Self {
            landscape: setup.orientation == Orientation::Landscape,
            paper: setup.paper,
            margins: MarginPreset::of(&setup.margins),
            wide: fit(setup.fit_width),
            tall: fit(setup.fit_height),
            scale: setup.scale,
            gridlines: setup.gridlines,
            headings: setup.headings,
        }
    }

    /// What the Width or Height box reads.
    pub fn fit_label(pages: Option<u32>) -> SharedString {
        match pages {
            None => "Automatic".into(),
            Some(1) => "1 page".into(),
            Some(n) => format!("{n} pages").into(),
        }
    }
}

/// Home > Orientation's list, the item the active cell's text is turned
/// by ticked.
pub fn orientation_menu(now: Rotation) -> Vec<MenuItem> {
    let items = [
        ("Angle Counterclockwise", Rotation::Degrees(45)),
        ("Angle Clockwise", Rotation::Degrees(-45)),
        ("Vertical Text", Rotation::Stacked),
        ("Rotate Text Up", Rotation::Degrees(90)),
        ("Rotate Text Down", Rotation::Degrees(-90)),
    ];
    let mut menu: Vec<MenuItem> = items
        .into_iter()
        .map(|(name, rotation)| {
            MenuItem::action(name, TurnText { rotation }).checked(rotation == now)
        })
        .collect();
    menu.push(MenuItem::separator());
    menu.push(MenuItem::action(
        "Format Cell Alignment",
        super::format_cells::FormatCellsOn {
            page: super::format_cells::Tab::Alignment,
        },
    ));
    menu
}

/// Page Layout > Margins' list.
pub fn margins_menu(page: &PageFacts) -> Vec<MenuItem> {
    let mut menu: Vec<MenuItem> = MarginPreset::ALL
        .into_iter()
        .map(|preset| {
            MenuItem::action(preset.label(), SetMargins { preset })
                .checked(page.margins == Some(preset))
        })
        .collect();
    menu.push(MenuItem::separator());
    menu.push(MenuItem::action(
        "Custom Margins\u{2026}",
        super::print::PageSetupOn {
            page: super::print::Tab::Margins,
        },
    ));
    menu
}

/// Page Layout > Orientation's list.
pub fn page_orientation_menu(page: &PageFacts) -> Vec<MenuItem> {
    [("Portrait", false), ("Landscape", true)]
        .into_iter()
        .map(|(name, landscape)| {
            MenuItem::action(name, SetPageOrientation { landscape })
                .checked(page.landscape == landscape)
        })
        .collect()
}

/// Page Layout > Size's list.
pub fn paper_menu(page: &PageFacts) -> Vec<MenuItem> {
    let mut menu: Vec<MenuItem> = PAPERS
        .into_iter()
        .filter_map(zcel_core::print::paper_size)
        .map(|paper| {
            MenuItem::action(paper.name, SetPaper { paper: paper.code })
                .checked(page.paper == paper.code)
        })
        .collect();
    menu.push(MenuItem::separator());
    menu.push(MenuItem::action(
        "More Paper Sizes\u{2026}",
        super::print::PageSetupOn {
            page: super::print::Tab::Page,
        },
    ));
    menu
}

/// The list of Scale to Fit's Width (`tall` false) or Height box.
pub fn fit_menu(page: &PageFacts, tall: bool) -> Vec<MenuItem> {
    let now = if tall { page.tall } else { page.wide };
    let mut menu: Vec<MenuItem> = (0..=9)
        .map(|pages| {
            let chosen = (pages > 0).then_some(pages);
            MenuItem::action(PageFacts::fit_label(chosen), FitPages { tall, pages })
                .checked(now == chosen)
        })
        .collect();
    menu.push(MenuItem::separator());
    menu.push(MenuItem::action(
        "More Pages\u{2026}",
        super::print::PageSetupOn {
            page: super::print::Tab::Page,
        },
    ));
    menu
}

/// Formulas > Calculation Options' list, then zcel's dialog for the
/// rest (iterative calculation and its limits).
pub fn calculation_menu(now: CalcMode) -> Vec<MenuItem> {
    let mut menu: Vec<MenuItem> = CalcMode::ALL
        .into_iter()
        .map(|mode| MenuItem::action(mode.label(), SetCalculation { mode }).checked(mode == now))
        .collect();
    menu.push(MenuItem::separator());
    menu.push(MenuItem::action(
        "Calculation Options\u{2026}",
        super::calc::CalculationOptions,
    ));
    menu
}

/// Width of Excel's Move or Copy dialog, and the height of its list.
const MOVE_W: f32 = 260.;
const MOVE_LIST_H: f32 = 150.;

/// Move or Copy, open: the sheets with a tab, each by its place in tab
/// order, and after them the end; the one picked; and whether a copy is
/// made.
pub(super) struct MoveOrCopyDialog {
    before: Vec<(usize, SharedString)>,
    picked: usize,
    copy: bool,
}

impl Workbook {
    /// The handlers of this file's commands.
    pub(super) fn command_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, turn: &TurnText, _, cx| {
            let rotation = turn.rotation;
            this.update(cx, |s| s.toggle_rotation(rotation));
        }))
        .on_action(cx.listener(|this, _: &AutoFitColumnWidth, window, cx| {
            this.update(cx, |s| {
                s.fit_selected_cols(|s, at| {
                    let text = if s.show_formulas() {
                        s.input(at).map(Cow::into_owned)
                    } else {
                        s.display(at)
                    }?;
                    let width = super::text_width(window, &text).ceil();
                    Some(width + crate::state::CELL_CHROME + 1.)
                });
            });
        }))
        .on_action(cx.listener(|this, _: &AutoFitRowHeight, _, cx| {
            this.update(cx, crate::state::GridState::fit_selected_rows);
        }))
        .on_action(cx.listener(|this, _: &MoveOrCopySheet, window, cx| {
            this.open_move_or_copy(window, cx);
        }))
        .on_action(cx.listener(|this, set: &SetMargins, _, cx| {
            let margins = set.preset.margins();
            this.set_up_page(cx, |p| p.margins = margins);
        }))
        .on_action(cx.listener(|this, set: &SetPageOrientation, _, cx| {
            let orientation = if set.landscape {
                Orientation::Landscape
            } else {
                Orientation::Portrait
            };
            this.set_up_page(cx, |p| p.orientation = orientation);
        }))
        .on_action(cx.listener(|this, set: &SetPaper, _, cx| {
            let paper = set.paper;
            this.set_up_page(cx, |p| p.paper = paper);
        }))
        .on_action(cx.listener(|this, fit: &FitPages, _, cx| {
            let (tall, pages) = (fit.tall, fit.pages);
            this.set_up_page(cx, |p| {
                // The other way keeps its pages; without any it is
                // Automatic, and with both Automatic the scale counts.
                if !p.fit_to_page {
                    (p.fit_width, p.fit_height) = (0, 0);
                }
                if tall {
                    p.fit_height = pages;
                } else {
                    p.fit_width = pages;
                }
                p.fit_to_page = p.fit_width > 0 || p.fit_height > 0;
            });
        }))
        .on_action(cx.listener(|this, set: &SetPrintScale, _, cx| {
            let percent = set.percent;
            if SCALES.contains(&percent) {
                this.set_up_page(cx, |p| {
                    p.scale = percent;
                    p.fit_to_page = false;
                });
            }
        }))
        .on_action(cx.listener(|this, _: &TogglePrintGridlines, _, cx| {
            this.set_up_page(cx, |p| p.gridlines ^= true);
        }))
        .on_action(cx.listener(|this, _: &TogglePrintHeadings, _, cx| {
            this.set_up_page(cx, |p| p.headings ^= true);
        }))
        .on_action(cx.listener(|this, set: &SetCalculation, _, cx| {
            let mode = set.mode;
            this.update(cx, |s| {
                let mut settings = s.calc_settings();
                settings.automatic = mode != CalcMode::Manual;
                settings.tables_on_request = mode == CalcMode::ExceptTables;
                s.set_calc_settings(settings);
            });
        }))
        .on_action(cx.listener(|this, _: &NextNote, _, cx| {
            this.go_to_note(true, false, cx);
        }))
        .on_action(cx.listener(|this, _: &PreviousNote, _, cx| {
            this.go_to_note(false, false, cx);
        }))
        .on_action(cx.listener(|this, _: &NextComment, _, cx| {
            this.go_to_note(true, true, cx);
        }))
        .on_action(cx.listener(|this, _: &PreviousComment, _, cx| {
            this.go_to_note(false, true, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleNoteShown, _, cx| {
            let mut result = Ok(true);
            this.update(cx, |s| result = s.toggle_note_shown());
            match result {
                Ok(true) => {}
                Ok(false) => this.notice = Some(Notice::info("The active cell has no note")),
                Err(e) => this.notice = Some(Notice::error(e)),
            }
        }))
        .on_action(cx.listener(|this, _: &ShowAllNotes, _, cx| {
            let mut result = Ok(());
            this.update(cx, |s| result = s.toggle_all_notes_shown());
            if let Err(e) = result {
                this.notice = Some(Notice::error(e));
            }
        }))
    }

    /// Changes how the sheet shown prints.
    fn set_up_page(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut zcel_core::print::PageSetup),
    ) {
        self.update(cx, |s| {
            let mut setup = s.page_setup().clone();
            f(&mut setup);
            s.set_page_setup(setup);
        });
    }

    /// Goes to the next or previous note or comment and shows it, as
    /// the pointer resting on its cell would.
    fn go_to_note(&mut self, forward: bool, threaded: bool, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let mut found = false;
        self.update(cx, |s| found = s.go_to_note(forward, threaded));
        if found {
            self.hover = Some(self.state.active());
        } else if self.state.editor().is_none() {
            self.notice = Some(Notice::info(if threaded {
                "This workbook has no comments"
            } else {
                "This workbook has no notes"
            }));
        }
        cx.notify();
    }

    fn open_move_or_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let book = &self.state.book;
        let ids = book.sheet_ids();
        let mut before: Vec<(usize, SharedString)> = ids
            .iter()
            .enumerate()
            .filter(|(_, id)| book.sheet_visibility(**id) == SheetVisibility::Visible)
            .map(|(index, id)| (index, book.sheet_name(*id).to_owned().into()))
            .collect();
        let here = book.sheet_index(self.state.sheet());
        let picked = before
            .iter()
            .position(|(index, _)| Some(*index) == here)
            .unwrap_or(0);
        before.push((ids.len(), "(move to end)".into()));
        let form = Form::MoveOrCopy(MoveOrCopyDialog {
            before,
            picked,
            copy: false,
        });
        self.open_form(form, window, cx);
    }

    fn edit_move_or_copy(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut MoveOrCopyDialog)) {
        if let Some(Form::MoveOrCopy(d)) = &mut self.forms.dialog {
            f(d);
            cx.notify();
        }
    }

    fn apply_move_or_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::MoveOrCopy(d)) = &self.forms.dialog else {
            return;
        };
        let (copy, before) = (d.copy, d.before.get(d.picked).map(|(index, _)| *index));
        self.close_form(window, cx);
        let Some(before) = before else {
            return;
        };
        let mut result = Ok(());
        self.update(cx, |s| {
            if copy {
                result = s.copy_sheet_to(before);
            } else {
                s.move_sheet_before(before);
            }
        });
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    pub(super) fn move_or_copy_panel(
        &self,
        d: &MoveOrCopyDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let rows: Vec<_> = d
            .before
            .iter()
            .enumerate()
            .map(|(i, (_, name))| {
                let picked = d.picked == i;
                let pick = move |this: &mut Self, cx: &mut Context<Self>| {
                    this.edit_move_or_copy(cx, |d| d.picked = i);
                };
                let option = dialog::option(
                    div(),
                    i,
                    name.clone(),
                    picked,
                    picked,
                    cx,
                    move |this, _, cx| pick(this, cx),
                );
                controls::list_row(option, picked, false)
                    .truncate()
                    .child(name.clone())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            pick(this, cx);
                            if event.click_count >= 2 {
                                this.apply_move_or_copy(window, cx);
                            }
                        }),
                    )
            })
            .collect();
        let book: SharedString = self.display_name().into();
        let list = widgets::list_box("Before sheet", MOVE_LIST_H).children(rows);
        let copy = dialog::checkbox("&Create a copy", d.copy, cx, |this, _, cx| {
            this.edit_move_or_copy(cx, |d| d.copy = !d.copy);
        });
        self.form_panel("Move or Copy", MOVE_W, window, cx)
            .child(
                column()
                    .gap_1()
                    .child("Move selected sheets")
                    .child(div().child("To book:"))
                    .child(div().pl_2().truncate().child(book))
                    .child(dialog::label("&Before sheet:"))
                    .child(list)
                    .child(copy),
            )
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_move_or_copy),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_move_or_copy(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::print::PageSetup;
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    #[gpui::test]
    fn the_page_layout_commands_set_up_the_page(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let page = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| PageFacts::read(wb.state.page_setup()))
        };
        assert_eq!(page(vcx).margins, Some(MarginPreset::Normal));
        vcx.dispatch_action(SetMargins {
            preset: MarginPreset::Narrow,
        });
        vcx.dispatch_action(SetPageOrientation { landscape: true });
        vcx.dispatch_action(SetPaper { paper: 9 });
        vcx.dispatch_action(TogglePrintGridlines);
        vcx.dispatch_action(TogglePrintHeadings);
        let now = page(vcx);
        assert_eq!(now.margins, Some(MarginPreset::Narrow));
        assert!(now.landscape && now.gridlines && now.headings);
        assert_eq!(now.paper, 9);
        // One page wide leaves the height automatic; both automatic
        // again, the scale counts.
        vcx.dispatch_action(FitPages {
            tall: false,
            pages: 1,
        });
        assert_eq!((page(vcx).wide, page(vcx).tall), (Some(1), None));
        vcx.dispatch_action(FitPages {
            tall: true,
            pages: 2,
        });
        assert_eq!((page(vcx).wide, page(vcx).tall), (Some(1), Some(2)));
        vcx.dispatch_action(FitPages {
            tall: false,
            pages: 0,
        });
        assert_eq!((page(vcx).wide, page(vcx).tall), (None, Some(2)));
        vcx.dispatch_action(FitPages {
            tall: true,
            pages: 0,
        });
        assert_eq!((page(vcx).wide, page(vcx).tall), (None, None));
        vcx.dispatch_action(SetPrintScale { percent: 80 });
        vcx.dispatch_action(SetPrintScale { percent: 5 });
        assert_eq!(page(vcx).scale, 80, "Excel takes 10 to 400");
        // The lists tick what holds.
        let ticked = |items: Vec<MenuItem>| -> Vec<String> {
            let ticked = items.into_iter().filter_map(|item| match item {
                MenuItem::Action { name, checked, .. } if checked => Some(name.to_string()),
                _ => None,
            });
            ticked.collect()
        };
        let now = page(vcx);
        assert_eq!(ticked(margins_menu(&now)), ["Narrow"]);
        assert_eq!(ticked(page_orientation_menu(&now)), ["Landscape"]);
        assert_eq!(ticked(paper_menu(&now)), ["A4"]);
        assert_eq!(ticked(fit_menu(&now, false)), ["Automatic"]);
        assert_eq!(
            ticked(orientation_menu(Rotation::Stacked)),
            ["Vertical Text"]
        );
    }

    #[gpui::test]
    fn calculation_options_and_orientation_run(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let mode = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| CalcMode::of(&wb.state.calc_settings()))
        };
        assert_eq!(mode(vcx), CalcMode::Automatic);
        for set in [
            CalcMode::Manual,
            CalcMode::ExceptTables,
            CalcMode::Automatic,
        ] {
            vcx.dispatch_action(SetCalculation { mode: set });
            assert_eq!(mode(vcx), set);
        }
        vcx.dispatch_action(TurnText {
            rotation: Rotation::Degrees(45),
        });
        let turned = wb.read_with(vcx, |wb, _| wb.state.style_at(CellRef::new(0, 0)).rotation);
        assert_eq!(turned, Rotation::Degrees(45));
    }

    #[gpui::test]
    fn move_or_copy_lists_the_sheets_and_copies_before_the_one_picked(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| wb.apply(cx, |s| s.add_sheet()));
        vcx.dispatch_action(MoveOrCopySheet);
        vcx.run_until_parked();
        let frame = seen::last_frame();
        assert!(
            frame
                .iter()
                .any(|a| a.role == Role::Dialog && a.label == "Move or Copy")
        );
        let options: Vec<String> = frame
            .iter()
            .filter(|a| a.role == Role::ListBoxOption)
            .map(|a| a.label.to_string())
            .collect();
        // The dialog's, before the ribbon's galleries'.
        assert_eq!(options[..3], ["Sheet1", "Sheet2", "(move to end)"]);
        let copy = frame
            .iter()
            .find(|a| a.role == Role::CheckBox && a.label == "Create a copy")
            .unwrap();
        assert_eq!(copy.shortcut.as_deref(), Some("Alt+C"));
        // The sheet shown is the one picked: a copy goes before it.
        vcx.simulate_keystrokes("alt-c enter");
        vcx.run_until_parked();
        let names = wb.read_with(vcx, |wb, _| {
            let book = &wb.state.book;
            let ids = book.sheet_ids();
            let names = ids.iter().map(|id| book.sheet_name(*id).to_owned());
            names.collect::<Vec<_>>()
        });
        assert_eq!(names, ["Sheet1", "Sheet2 (2)", "Sheet2"]);
    }

    #[gpui::test]
    fn next_note_goes_to_the_note_and_shows_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                s.select(CellRef::new(3, 2), false);
                s.set_note("here").unwrap();
                s.select(CellRef::new(0, 0), false);
            });
        });
        vcx.dispatch_action(NextNote);
        let (active, hover) = wb.read_with(vcx, |wb, _| (wb.state.active(), wb.hover));
        assert_eq!(active, CellRef::new(3, 2));
        assert_eq!(hover, Some(active), "its box is shown");
        vcx.dispatch_action(ShowAllNotes);
        assert!(wb.read_with(vcx, |wb, _| wb.state.all_notes_shown()));
        vcx.dispatch_action(ToggleNoteShown);
        assert!(!wb.read_with(vcx, |wb, _| wb.state.all_notes_shown()));
    }

    #[test]
    fn the_margins_lists_three_are_excels() {
        assert_eq!(MarginPreset::Normal.margins(), Margins::default());
        let wide = MarginPreset::Wide.margins();
        assert_eq!((wide.left, wide.top, wide.header), (1., 1., 0.5));
        let narrow = MarginPreset::Narrow.margins();
        assert_eq!(
            (
                narrow.left,
                narrow.right,
                narrow.top,
                narrow.bottom,
                narrow.footer
            ),
            (0.25, 0.25, 0.75, 0.75, 0.3)
        );
        assert_eq!(MarginPreset::of(&narrow), Some(MarginPreset::Narrow));
        let mut own = narrow;
        own.left = 0.3;
        assert_eq!(MarginPreset::of(&own), None);
    }

    #[test]
    fn the_scale_box_takes_ten_to_four_hundred_percent() {
        assert_eq!(typed_scale("80"), Some(80));
        assert_eq!(typed_scale(" 125 % "), Some(125));
        assert_eq!(typed_scale("9"), None);
        assert_eq!(typed_scale("401"), None);
        assert_eq!(typed_scale("big"), None);
    }

    #[test]
    fn the_fit_boxes_read_automatic_unless_fitted() {
        let mut setup = PageSetup::default();
        let page = PageFacts::read(&setup);
        assert_eq!((page.wide, page.tall, page.scale), (None, None, 100));
        setup.fit_to_page = true;
        setup.fit_height = 0;
        let page = PageFacts::read(&setup);
        assert_eq!((page.wide, page.tall), (Some(1), None));
        assert_eq!(PageFacts::fit_label(page.wide), "1 page");
        assert_eq!(PageFacts::fit_label(Some(3)), "3 pages");
        assert_eq!(PageFacts::fit_label(None), "Automatic");
    }
}
