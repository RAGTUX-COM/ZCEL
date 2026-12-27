//! The backstage's pages that list and start things: Home, New, Open,
//! Info and Export, and the pieces they are made of: a page with its
//! title, the tile of a blank workbook, the list of recent files and the
//! column of places.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{Context, Div, SharedString, Stateful, Window, div, prelude::*, px};

use super::super::a11y_shell::{Access, Press};
use super::super::chrome::icon;
use super::super::compatibility::CheckCompatibility;
use super::super::dialog::{self, Extra};
use super::super::dialog_keys::Kind;
use super::super::encryption::EncryptWithPassword;
use super::super::inspect::InspectDocument;
use super::super::protection::{ProtectSheet, ProtectWorkbook, UnprotectSheet, UnprotectWorkbook};
use super::super::tokens::{self, TokenStyle};
use super::super::{Workbook, colors};
use super::{PAGE_TOP, PAGE_X, Recent, TITLE_H, greeting};

/// The tile of a blank workbook: the picture and, under it, its name
/// (`docs/design.md`, 3.15).
const TILE_W: f32 = 180.;
const TILE_PICTURE_H: f32 = 112.;
const TILE_H: f32 = 153.;
/// Height of a file of the recent list: its name over its folder.
const FILE_ROW_H: f32 = 56.;
/// The file's icon and the column it stands in.
const FILE_ICON: f32 = 24.;
const FILE_ICON_W: f32 = 44.;
/// Size of a file's name, and of a place's.
const NAME_SIZE: f32 = 15.;
/// Width of the list's column of dates.
const DATE_W: f32 = 150.;
/// Width of the column of places of Open and Save As, a place's height
/// and its icon.
pub(super) const PLACES_W: f32 = 280.;
pub(super) const PLACE_H: f32 = 44.;
const PLACE_ICON: f32 = 28.;
/// The room each side of the line between the places and what the place
/// chosen shows.
pub(super) const PLACES_GAP: f32 = 30.;
/// The most a page's text column is wide.
const TEXT_W: f32 = 570.;
/// The greeting of the Home page: 16 pt.
const GREETING_SIZE: f32 = 21.33;

/// A page's title element alone, for pages that lay themselves out.
pub(super) fn title(text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    Access::new(Role::Heading, text.clone())
        .apply(div().id("backstage-title"))
        .h(px(TITLE_H))
        .flex()
        .flex_none()
        .items_center()
        .type_style(tokens::TYPE_TITLE)
        .child(text)
}

/// A heading inside a page.
pub(super) fn heading(text: &'static str) -> Div {
    div()
        .flex_none()
        .mb(px(tokens::SPACE_8))
        .text_size(px(NAME_SIZE))
        .line_height(px(tokens::TYPE_SHEET.line))
        .semibold()
        .child(text)
}

/// A line of quieter text under a heading.
pub(super) fn note(text: impl Into<SharedString>) -> Div {
    div()
        .max_w(px(TEXT_W))
        .text_color(colors::fg3())
        .child(text.into())
}

/// A page's padding: 40 into the page and 16 under the title bar.
fn padded() -> Div {
    div()
        .pl(px(PAGE_X))
        .pr(px(PAGE_X))
        .pt(px(PAGE_TOP))
        .pb(px(tokens::SPACE_24))
        .flex()
        .flex_col()
}

/// A page under its title.
pub(super) fn titled(text: impl Into<SharedString>) -> Div {
    padded().child(title(text))
}

/// A row of the column of places: the place shown is `selected`. A
/// place that runs a command (Browse) is a button.
#[track_caller]
pub(super) fn place(
    label: &'static str,
    icon_name: &'static str,
    selected: Option<bool>,
    cx: &mut Context<Workbook>,
    press: impl Fn(&mut Workbook, &mut Window, &mut Context<Workbook>) + 'static,
) -> Stateful<Div> {
    let press: Press = Rc::new(press);
    let id = super::super::a11y_shell::widget_id(std::panic::Location::caller(), label);
    let (focused, stop_id) =
        dialog::stop_with(&id, Kind::Button, false, press.clone(), Extra::default());
    let access = match selected {
        Some(on) => Access::new(Role::Tab, label).selected(on),
        None => Access::new(Role::Button, label),
    };
    let el = access.current(focused).apply(div().id(id));
    let on = selected == Some(true);
    dialog::focus_ring(dialog::pressed(el, &stop_id, cx, press), focused)
        .h(px(PLACE_H))
        .px(px(tokens::SPACE_12))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(tokens::SPACE_12))
        .radius_medium()
        .cursor_pointer()
        .border_1()
        .border_color(gpui::transparent_black())
        .when(on, |d| {
            d.bg(colors::bg1_pressed())
                .border_color(colors::stroke_accessible())
        })
        .when(!on, |d| d.hover(|d| d.bg(colors::bg1_selected())))
        .child(icon(icon_name, PLACE_ICON, colors::fg2()))
        .child(div().text_size(px(NAME_SIZE)).child(label))
}

impl Workbook {
    /// The tile that starts a blank workbook in a new window.
    fn blank_tile(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let press: Press = Rc::new(|this, window, cx| {
            this.close_backstage(window, cx);
            this.new_window(cx);
        });
        self.tile("backstage-blank".into(), "Blank workbook".into(), press, cx)
    }

    /// The tile that starts a workbook from the template at `path`.
    fn template_tile(
        &self,
        index: usize,
        path: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = path
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let path = path.to_path_buf();
        let press: Press = Rc::new(move |this, window, cx| {
            this.close_backstage(window, cx);
            this.new_from_template(path.clone(), window, cx);
        });
        self.tile(("backstage-template", index).into(), name.into(), press, cx)
    }

    /// A tile of the New page: a picture of a sheet over its name.
    fn tile(
        &self,
        id: gpui::ElementId,
        name: SharedString,
        press: Press,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (focused, stop_id) =
            dialog::stop_with(&id, Kind::Button, false, press.clone(), Extra::default());
        let el = Access::new(Role::Button, name.clone())
            .current(focused)
            .apply(div().id(id));
        // A sheet of paper with a few gridlines, drawn here: no picture
        // of Excel's is used.
        let lines = (1..4).map(|i| {
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(px(i as f32 * TILE_PICTURE_H / 4.))
                .h(px(tokens::STROKE_THIN))
                .bg(colors::grid_line())
        });
        let columns = (1..4).map(|i| {
            div()
                .absolute()
                .top_0()
                .h_full()
                .left(px(i as f32 * (TILE_W - 2.) / 4.))
                .w(px(tokens::STROKE_THIN))
                .bg(colors::grid_line())
        });
        let picture = div()
            .relative()
            .w_full()
            .h(px(TILE_PICTURE_H))
            .flex_none()
            .bg(colors::paper())
            .border_1()
            .border_color(colors::stroke1())
            .overflow_hidden()
            .children(lines)
            .children(columns);
        dialog::focus_ring(dialog::pressed(el, &stop_id, cx, press), focused)
            .w(px(TILE_W))
            .h(px(TILE_H))
            .flex()
            .flex_none()
            .flex_col()
            .radius_medium()
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_selected()))
            .child(picture)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .px(px(tokens::SPACE_4))
                    .type_body_strong()
                    .child(div().truncate().child(name)),
            )
    }

    /// The recent files as a list: each row its name over its folder,
    /// and when it was last written. A press opens the file.
    pub(super) fn recent_list(&self, cx: &mut Context<Self>) -> Div {
        let recent: &[Recent] = &self.backstage.recent;
        if recent.is_empty() {
            return div().child(note(
                "No workbook has been opened yet. Files you open or save are listed here.",
            ));
        }
        let header = div()
            .h(px(tokens::CONTROL_H))
            .flex()
            .flex_none()
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .child(div().flex_1().pl(px(FILE_ICON_W)).child("Name"))
            .child(div().w(px(DATE_W)).flex_none().child("Date modified"));
        dialog::new_set();
        let count = recent.len();
        let rows = recent.iter().enumerate().map(|(i, file)| {
            let path = file.path.clone();
            let press: Press = Rc::new(move |this, window, cx| {
                this.close_backstage(window, cx);
                this.open_recent(path.clone(), window, cx);
            });
            let id = gpui::ElementId::from(("backstage-recent", i));
            let kind = Kind::Cell {
                chosen: i == 0,
                grid: 0,
                columns: 1,
            };
            let (focused, stop_id) =
                dialog::stop_with(&id, kind, false, press.clone(), Extra::default());
            let el = Access::new(Role::ListBoxOption, file.name.clone())
                .description(file.folder.clone())
                .place(i, count)
                .current(focused)
                .apply(div().id(id));
            dialog::revealed(
                dialog::focus_ring(dialog::pressed(el, &stop_id, cx, press), focused),
                focused,
            )
            .h(px(FILE_ROW_H))
            .flex()
            .flex_none()
            .items_center()
            .border_b_1()
            .border_color(colors::stroke1())
            .cursor_pointer()
            .hover(|d| d.bg(colors::bg1_selected()))
            .child(
                div()
                    .w(px(FILE_ICON_W))
                    .flex()
                    .flex_none()
                    .justify_center()
                    .child(icon("table_simple", FILE_ICON, colors::brand_fg())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(NAME_SIZE))
                            .line_height(px(tokens::TYPE_SHEET.line))
                            .child(SharedString::from(file.name.clone())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_color(colors::fg2())
                            .child(SharedString::from(file.folder.clone())),
                    ),
            )
            .child(
                div()
                    .w(px(DATE_W))
                    .flex_none()
                    .text_color(colors::fg2())
                    .child(SharedString::from(file.modified.clone())),
            )
        });
        let list = Access::new(Role::ListBox, "Recent")
            .apply(div().id("backstage-recent-list"))
            .flex()
            .flex_col()
            .children(rows);
        div().flex().flex_col().child(header).child(list)
    }

    /// Home: a greeting, a blank workbook to start, and the recent files.
    pub(super) fn home_page(&self, cx: &mut Context<Self>) -> Div {
        let hour = zcel_core::comment_time_shown(&super::iso_utc(std::time::SystemTime::now()))
            .get(11..13)
            .and_then(|h| h.parse().ok())
            .unwrap_or(12);
        let new = self.blank_tile(cx);
        let recent = self.recent_list(cx);
        padded()
            .child(
                Access::new(Role::Heading, greeting(hour))
                    .apply(div().id("backstage-title"))
                    .h(px(TITLE_H))
                    .flex()
                    .flex_none()
                    .items_center()
                    .text_size(px(GREETING_SIZE))
                    .line_height(px(tokens::TYPE_TITLE.line))
                    .semibold()
                    .child(greeting(hour)),
            )
            .child(heading("New"))
            .child(div().mb(px(tokens::SPACE_24)).flex().child(new))
            .child(heading("Recent"))
            .child(recent)
    }

    /// New: a blank workbook, the person's own templates and any other
    /// template file. The templates Excel fetches from its service are no
    /// part of zcel.
    pub(super) fn new_page(&self, cx: &mut Context<Self>) -> Div {
        let blank = self.blank_tile(cx);
        let own = self.backstage.templates.clone();
        let tiles: Vec<_> = own
            .iter()
            .enumerate()
            .map(|(i, path)| self.template_tile(i, path, cx))
            .collect();
        let personal = if tiles.is_empty() {
            note(
                "Workbooks saved as an Excel Template in the Custom Office Templates folder \
                 are listed here.",
            )
        } else {
            div()
                .flex()
                .flex_wrap()
                .gap(px(tokens::SPACE_16))
                .children(tiles)
        };
        titled("New")
            .child(div().mb(px(tokens::SPACE_24)).flex().child(blank))
            .child(heading("Personal"))
            .child(personal.mb(px(tokens::SPACE_16)))
            .child(div().flex().child(dialog::button(
                "From a Template File\u{2026}",
                cx,
                |this, window, cx| {
                    this.close_backstage(window, cx);
                    this.browse_for_template(window, cx);
                },
            )))
    }

    /// Open: the places at the left (the recent files, and Browse for
    /// the system's dialog) and the recent files beside them.
    pub(super) fn open_page(&self, cx: &mut Context<Self>) -> Div {
        let places = div()
            .w(px(PLACES_W))
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .child(place("Recent", "book_open", Some(true), cx, |_, _, _| {}))
            .child(place("Browse", "search", None, cx, |this, window, cx| {
                this.close_backstage(window, cx);
                this.open(window, cx);
            }));
        let recent = self.recent_list(cx);
        titled("Open").child(
            div().flex().child(places).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .ml(px(PLACES_GAP))
                    .pl(px(PLACES_GAP))
                    .border_l_1()
                    .border_color(colors::stroke1())
                    .flex()
                    .flex_col()
                    .child(heading("Workbooks"))
                    .child(recent),
            ),
        )
    }

    /// A block of the Info page: a button at the left and, beside it,
    /// a heading and what is so now.
    fn info_block(heading_text: &'static str, state: String, buttons: Vec<Stateful<Div>>) -> Div {
        div()
            .mb(px(tokens::SPACE_24))
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_8))
            .child(heading(heading_text).mb_0())
            .child(note(state))
            .child(div().flex().gap(px(tokens::SPACE_8)).children(buttons))
    }

    /// Info: where the workbook is, and how it is protected, with the
    /// protection commands, what it holds that a reader does not see, and
    /// its properties (`info.rs`). Excel's page has more (versions, browser
    /// view); zcel shows what it has.
    pub(super) fn info_page(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let run = |action: fn() -> Box<dyn gpui::Action>| {
            move |this: &mut Workbook, window: &mut Window, cx: &mut Context<Workbook>| {
                this.close_backstage(window, cx);
                window.dispatch_action(action(), cx);
            }
        };
        let sheet = self.state.book.sheet_name(self.state.sheet()).to_owned();
        let sheet_block = if self.state.sheet_protection().is_some() {
            Self::info_block(
                "Protect Sheet",
                format!(
                    "The sheet \u{201c}{sheet}\u{201d} is protected: its locked cells cannot be changed."
                ),
                vec![dialog::button(
                    "Unprotect Sheet\u{2026}",
                    cx,
                    run(|| Box::new(UnprotectSheet)),
                )],
            )
        } else {
            Self::info_block(
                "Protect Sheet",
                format!("The sheet \u{201c}{sheet}\u{201d} is not protected."),
                vec![dialog::button(
                    "Protect Sheet\u{2026}",
                    cx,
                    run(|| Box::new(ProtectSheet)),
                )],
            )
        };
        let book_block = if self.state.workbook_protected() {
            Self::info_block(
                "Protect Workbook",
                "The structure of the workbook is protected: sheets cannot be added, moved, \
                 renamed or deleted."
                    .to_owned(),
                vec![dialog::button(
                    "Unprotect Workbook\u{2026}",
                    cx,
                    run(|| Box::new(UnprotectWorkbook)),
                )],
            )
        } else {
            Self::info_block(
                "Protect Workbook",
                "The structure of the workbook is not protected.".to_owned(),
                vec![dialog::button(
                    "Protect Workbook\u{2026}",
                    cx,
                    run(|| Box::new(ProtectWorkbook)),
                )],
            )
        };
        let (is_final, is_signed) = (self.state.is_final(), self.state.is_signed());
        let final_block = Self::info_block(
            if is_signed {
                "Signed Workbook"
            } else {
                "Mark as Final"
            },
            if is_signed {
                "This workbook is digitally signed. zcel does not check the signatures, and \
                 editing or saving the workbook removes them."
            } else if is_final {
                "This workbook is marked as final: it can\u{2019}t be changed until someone \
                 chooses Edit Anyway."
            } else {
                "This workbook is not marked as final."
            }
            .to_owned(),
            vec![dialog::button(
                if is_final {
                    "Edit Anyway"
                } else {
                    "Mark as Final\u{2026}"
                },
                cx,
                |this, window, cx| this.mark_as_final(window, cx),
            )],
        );
        let password_block = Self::info_block(
            "Encrypt with Password",
            if self.is_encrypted() {
                "A password is required to open this workbook."
            } else {
                "This workbook opens without a password."
            }
            .to_owned(),
            vec![dialog::button(
                "Encrypt with Password\u{2026}",
                cx,
                run(|| Box::new(EncryptWithPassword)),
            )],
        );
        let inspect_block = Self::info_block(
            "Inspect Workbook",
            self.inspection_text(),
            vec![
                dialog::button(
                    "Inspect Document\u{2026}",
                    cx,
                    run(|| Box::new(InspectDocument)),
                ),
                dialog::button(
                    "Check Compatibility\u{2026}",
                    cx,
                    run(|| Box::new(CheckCompatibility)),
                ),
            ],
        );
        let place = match &self.path {
            Some(path) => super::shown_folder(&path.display().to_string()),
            None => "This workbook has not been saved yet.".to_owned(),
        };
        let properties = self.info_properties(window, cx);
        titled("Info")
            .child(
                div()
                    .mb(px(tokens::SPACE_4))
                    .type_sheet_selected()
                    .child(SharedString::from(self.display_name())),
            )
            .child(note(place).mb(px(tokens::SPACE_24)))
            .child(
                div()
                    .flex()
                    .gap(px(tokens::SPACE_32))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(sheet_block)
                            .child(book_block)
                            .child(final_block)
                            .child(password_block)
                            .child(inspect_block),
                    )
                    .child(properties),
            )
    }

    /// Export: the workbook's pages as a PDF.
    pub(super) fn export_page(&self, cx: &mut Context<Self>) -> Div {
        titled("Export")
            .child(heading("Create a PDF Document"))
            .child(
                note(
                    "Writes the pages of the sheet shown as they print: its page setup, \
                     its fonts and its pictures. The file can be opened in any PDF viewer.",
                )
                .mb(px(tokens::SPACE_12)),
            )
            .child(div().flex().child(dialog::default_button(
                "Create PDF\u{2026}",
                cx,
                |this, window, cx| {
                    this.close_backstage(window, cx);
                    this.export_pdf(window, cx);
                },
            )))
    }
}

/// A file's size as the Info page shows it.
pub(super) fn shown_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    match bytes {
        b if b < KB => format!("{b} bytes"),
        b if b < KB * KB => format!("{:.1} KB", b as f64 / KB as f64),
        b => format!("{:.1} MB", b as f64 / (KB * KB) as f64),
    }
}
