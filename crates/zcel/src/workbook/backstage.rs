//! The backstage view: what the File tab opens over the whole window, as
//! in Excel. A navigation column at the left lists Home, New, Open, Info,
//! Save, Save As, Print, Export, Close and, at its foot, Options; the page
//! chosen is beside it. The back arrow or Escape returns to the workbook.
//!
//! Which items there are, which of them are pages and which run a command
//! at once, and where each lands is plain data and functions ([`Item`],
//! [`landing`]), tested without a window. The view shares the dialogs'
//! keyboard (`dialog::surface`): the navigation is one stop whose items
//! the arrows walk, Enter or Space shows the one the ring is on, and Tab
//! goes on into the page. The pages are in `backstage/pages.rs` and
//! `backstage/save_as.rs`; the Print page is `preview.rs`, the print
//! preview that used to be a view of its own.
//!
//! The title bar stays above the view (`docs/design.md`, 3.15): its
//! caption buttons, and its search box, which lists the view's commands
//! ([`command_menu`]). KeyTips: [`Item::keytip`] is Excel's letter for each
//! item and [`Workbook::backstage_press`] is what the letter runs.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    Action, Context, Div, ElementId, FocusHandle, MenuItem, ScrollHandle, Stateful, Window,
    actions, div, prelude::*, px,
};
use zcel_core::TextBuffer;

use super::a11y_shell::{Access, Press};
use super::chrome::icon;
use super::dialog::{self, Extra};
use super::dialog_keys::Kind;
use super::text_input::TextTarget;
use super::title_bar::CornerSides;
use super::tokens::{self, TokenStyle};
use super::{Cancel, CloseWindow, Confirm, NewWindow, Open, Quit, Save, SaveAs, Workbook, colors};

mod info;
mod pages;
mod save_as;

actions!(zcel, [Backstage]);

/// Opens the backstage view on an item of its navigation, or runs the
/// item when it is a command (Save, Close, Options).
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ShowBackstage {
    pub item: Item,
}

const BACKSTAGE_CONTEXT: &str = "Backstage";

/// Width of the navigation column (`docs/design.md`, 3.15).
pub(super) const NAV_W: f32 = 160.;
/// Height of an item of the navigation, and of the back arrow's.
const NAV_ITEM_H: f32 = 41.;
const BACK_H: f32 = 45.;
/// Where an item's icon and its text start.
const NAV_ICON_X: f32 = 18.;
const NAV_TEXT_X: f32 = 43.;
/// The circle of the back arrow: its width and where it starts.
const BACK: f32 = 22.;
const BACK_X: f32 = 14.;
/// The bar beside the item of the page shown.
const NAV_BAR_X: f32 = 4.;
const NAV_BAR_W: f32 = 2.;
const NAV_BAR_H: f32 = 36.;
/// The gap a separator of the navigation takes, the line in its middle,
/// and how far the line is from the column's sides.
const NAV_SEPARATOR: f32 = 16.;
const NAV_SEPARATOR_INSET: f32 = 20.;
/// The room under the last item of the column.
const NAV_FOOT: f32 = 16.;
/// Where a page starts, from the navigation column, and where its
/// title does, from the top; the title's box is 42 high.
pub(super) const PAGE_X: f32 = 40.;
pub(super) const PAGE_TOP: f32 = 16.;
pub(super) const TITLE_H: f32 = 42.;

/// The navigation column's colours (`docs/design.md`, 3.15): the window
/// chrome's, so that it and the title bar read as one frame, and an item
/// under the pointer, which Excel's captures did not show and is zcel's.
fn nav_bg() -> gpui::Rgba {
    colors::bg4()
}

fn nav_hover() -> gpui::Rgba {
    colors::bg1_selected()
}

/// An item of the backstage's navigation, in Excel's words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Home,
    New,
    Open,
    Info,
    Save,
    SaveAs,
    Print,
    Export,
    Close,
    Options,
}

impl Item {
    /// The navigation, top to bottom. Excel has more between (Get
    /// Add-ins, Share, Publish, Account); zcel has nothing true to show
    /// under them.
    pub(super) const NAV: [Item; 10] = [
        Item::Home,
        Item::New,
        Item::Open,
        Item::Info,
        Item::Save,
        Item::SaveAs,
        Item::Print,
        Item::Export,
        Item::Close,
        Item::Options,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::New => "New",
            Self::Open => "Open",
            Self::Info => "Info",
            Self::Save => "Save",
            Self::SaveAs => "Save As",
            Self::Print => "Print",
            Self::Export => "Export",
            Self::Close => "Close",
            Self::Options => "Options",
        }
    }

    /// The letter Excel's KeyTip shows on the item after Alt, F.
    pub(super) fn keytip(self) -> &'static str {
        match self {
            Self::Home => "H",
            Self::New => "N",
            Self::Open => "O",
            Self::Info => "I",
            Self::Save => "S",
            Self::SaveAs => "A",
            Self::Print => "P",
            Self::Export => "E",
            Self::Close => "C",
            Self::Options => "T",
        }
    }

    /// The item a word names: its label in lower case without spaces
    /// (`saveas`), as the debug start-up check `ZCEL_BACKSTAGE` gives it.
    pub(super) fn from_word(word: &str) -> Option<Self> {
        Self::NAV.into_iter().find(|item| {
            item.label()
                .replace(' ', "")
                .eq_ignore_ascii_case(word.trim())
        })
    }

    /// The icon before the item's text, for the three Excel gives one.
    fn icon(self) -> Option<&'static str> {
        match self {
            Self::Home => Some("grid"),
            Self::New => Some("document_one_page"),
            Self::Open => Some("book_open"),
            _ => None,
        }
    }

    /// Whether a line is drawn above the item: before Info, where the
    /// commands on the open workbook start.
    fn starts_group(self) -> bool {
        self == Self::Info
    }

    /// Whether the item stands at the foot of the column.
    fn at_foot(self) -> bool {
        self == Self::Options
    }
}

/// What choosing an item of the navigation does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Landing {
    /// The view shows this page.
    Page(Item),
    /// The view closes and the workbook is saved to its file.
    Save,
    /// The view closes and the window is asked to close.
    Close,
    /// The view closes and the Options dialog opens.
    Options,
}

/// Where `item` lands. Save on a workbook that has no file it can be
/// written to shows Save As, as Excel's does.
pub(super) fn landing(item: Item, can_save_in_place: bool) -> Landing {
    match item {
        Item::Save if can_save_in_place => Landing::Save,
        Item::Save => Landing::Page(Item::SaveAs),
        Item::Close => Landing::Close,
        Item::Options => Landing::Options,
        page => Landing::Page(page),
    }
}

/// The greeting over the Home page at `hour` of the day (0 to 23), as
/// Excel words it.
pub(super) fn greeting(hour: u32) -> &'static str {
    match hour {
        0..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    }
}

/// A file of the recent list as the pages show it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Recent {
    pub path: PathBuf,
    pub name: String,
    /// The folder it is in, as text.
    pub folder: String,
    /// When it was last written, in local time; empty when it is gone.
    pub modified: String,
}

impl Recent {
    fn of(path: PathBuf) -> Self {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let folder = path
            .parent()
            .map_or_else(String::new, |p| shown_folder(&p.display().to_string()));
        let modified = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .map(|t| zcel_core::comment_time_shown(&iso_utc(t)))
            .unwrap_or_default();
        Self {
            path,
            name,
            folder,
            modified,
        }
    }
}

/// A folder's path as the pages show it: without the prefix Windows puts
/// before a path it has made canonical.
pub(super) fn shown_folder(path: &str) -> String {
    match path.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
    }
}

/// `time` as an ISO 8601 stamp in UTC, to the second.
pub(super) fn iso_utc(time: std::time::SystemTime) -> String {
    let secs = time
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (days, rest) = (secs / 86_400, secs % 86_400);
    // Days since 1970 to a date of the Gregorian calendar (Howard
    // Hinnant's `civil_from_days`).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// The backstage view of one window.
pub(super) struct BackstageUi {
    /// The page shown, while the view is open.
    pub(super) page: Option<Item>,
    pub(super) focus: FocusHandle,
    /// The view has just opened or changed page by a command: the
    /// keyboard starts on the page's item of the navigation.
    opening: bool,
    /// The recent files, read when the view opens.
    recent: Vec<Recent>,
    /// The person's own templates, read when New is shown.
    templates: Vec<PathBuf>,
    /// The Save As page's form.
    pub(super) save: save_as::Form,
    /// The Info page's properties.
    pub(super) info: info::Form,
    /// The page's own scrolling.
    scroll: ScrollHandle,
}

impl BackstageUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            page: None,
            focus: cx.focus_handle(),
            opening: false,
            recent: Vec::new(),
            templates: Vec::new(),
            save: save_as::Form::default(),
            info: info::Form::default(),
            scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.page.is_some()
    }

    /// The text being typed in the view: the file name of Save As, or a
    /// property of Info.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        match self.page {
            Some(Item::SaveAs) => Some(&mut self.save.name),
            Some(Item::Info) => self.info.editing.as_mut().map(|(_, text)| text),
            _ => None,
        }
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        match self.page {
            Some(Item::SaveAs) => Some(&self.save.name),
            Some(Item::Info) => self.info.editing.as_ref().map(|(_, text)| text),
            _ => None,
        }
    }
}

/// The view's commands as a menu, for the title bar's search box and
/// for anything else that lists what File holds: the items of the
/// navigation, what their pages offer, and each setting of Options.
pub(super) fn command_menu() -> Vec<MenuItem> {
    use super::print::PrintPreview;
    let show = |item: Item| MenuItem::action(item.label(), ShowBackstage { item });
    let submenu = |name: &'static str, items: Vec<MenuItem>| {
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: name.into(),
            items,
        })
    };
    let print = PrintPreview.name();
    let printing = super::print::menu_items()
        .into_iter()
        .filter(|item| match item {
            MenuItem::Action { action, .. } => action.name() != print,
            MenuItem::Submenu(_) => true,
            _ => false,
        });
    let mut items = vec![
        show(Item::Home),
        show(Item::New),
        submenu(
            "New",
            vec![
                MenuItem::action("Blank workbook", NewWindow),
                MenuItem::action(
                    "From a Template File\u{2026}",
                    super::templates::NewFromTemplate,
                ),
            ],
        ),
        show(Item::Open),
        submenu(
            "Open",
            vec![
                MenuItem::action("Browse\u{2026}", Open),
                super::recent::menu(&super::recent::recent_files()),
            ],
        ),
        show(Item::Info),
        submenu(
            "Info",
            vec![
                MenuItem::action("Mark as Final", super::final_mark::MarkAsFinal),
                MenuItem::action(
                    "Encrypt with Password\u{2026}",
                    super::encryption::EncryptWithPassword,
                ),
                MenuItem::action("Inspect Document", super::inspect::InspectDocument),
                MenuItem::action(
                    "Check Compatibility",
                    super::compatibility::CheckCompatibility,
                ),
            ],
        ),
        MenuItem::action("Save", Save),
        show(Item::SaveAs),
        submenu("Save As", vec![MenuItem::action("Browse\u{2026}", SaveAs)]),
        MenuItem::action("Print", PrintPreview),
    ];
    items.push(submenu("Print", printing.collect()));
    items.extend([
        show(Item::Export),
        MenuItem::action("Close", CloseWindow),
        MenuItem::action("Options", super::options::OpenOptions),
        submenu("Options", super::options::command_items()),
        MenuItem::action("Exit", Quit),
    ]);
    items
}

/// The id of the `index`th item of the navigation, which the keyboard's
/// focus is put on by.
fn nav_id(index: usize) -> ElementId {
    ElementId::from(("backstage-nav", index))
}

impl Workbook {
    pub(super) fn backstage_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &Backstage, window, cx| {
            this.toggle_backstage(window, cx);
        }))
        .on_action(cx.listener(|this, show: &ShowBackstage, window, cx| {
            this.backstage_press(show.item, window, cx);
        }))
    }

    /// Where each item of the navigation is drawn in a window `height`
    /// tall: the item, and its left edge, top and height. For the
    /// KeyTips' badges (`ribbon_view.rs`).
    pub(super) fn backstage_nav_places(&self, height: f32) -> Vec<(Item, (f32, f32, f32))> {
        let mut y = self.title_bar_height() + BACK_H;
        let foot = Item::NAV.iter().filter(|i| i.at_foot()).count() as f32;
        let mut foot_y = height - NAV_FOOT - foot * NAV_ITEM_H;
        let mut out = Vec::new();
        for item in Item::NAV {
            if item.at_foot() {
                out.push((item, (0., foot_y, NAV_ITEM_H)));
                foot_y += NAV_ITEM_H;
                continue;
            }
            if item.starts_group() {
                y += NAV_SEPARATOR;
            }
            out.push((item, (0., y, NAV_ITEM_H)));
            y += NAV_ITEM_H;
        }
        out
    }

    /// Whether the backstage view covers the window.
    pub(super) fn backstage_open(&self) -> bool {
        self.backstage.is_open()
    }

    /// The File tab: opens the view on Home, or closes it when open.
    pub(super) fn toggle_backstage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.backstage.is_open() {
            self.close_backstage(window, cx);
        } else {
            self.backstage_press(Item::Home, window, cx);
        }
    }

    /// Whether Save writes the workbook where it is, without asking.
    fn can_save_in_place(&self) -> bool {
        self.path.as_deref().is_some_and(|p| {
            !zcel_io::Format::from_path(p).is_ok_and(zcel_io::Format::is_read_only)
        })
    }

    /// Chooses `item` of the navigation: with the pointer, with Enter or
    /// Space, by its KeyTip, from the search box or by a screen reader.
    /// A page is shown, the view opening for it when it is closed; a
    /// command runs and the view closes. It waits while a dialog is open
    /// over the grid.
    pub(super) fn backstage_press(
        &mut self,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item == Item::Save && self.final_and_saved() {
            return;
        }
        let open = self.backstage.is_open();
        if !open && (self.is_modal() || !self.state.commit()) {
            cx.notify();
            return;
        }
        match landing(item, self.can_save_in_place()) {
            Landing::Page(page) => self.show_backstage_page(page, window, cx),
            Landing::Save => {
                self.close_backstage(window, cx);
                self.save(false, window, cx).detach();
            }
            Landing::Close => {
                self.close_backstage(window, cx);
                self.close_window(window, cx);
            }
            Landing::Options => {
                self.close_backstage(window, cx);
                self.open_options(window, cx);
            }
        }
    }

    /// Shows `page`, opening the view if need be.
    fn show_backstage_page(&mut self, page: Item, window: &mut Window, cx: &mut Context<Self>) {
        if !self.backstage.is_open() {
            self.close_menu(cx);
            self.ribbon_ran(cx);
            self.release_shell(cx);
            self.backstage.recent = super::recent::recent_files()
                .into_iter()
                .map(Recent::of)
                .collect();
        }
        let before = self.backstage.page.replace(page);
        if before != Some(page) {
            self.backstage.scroll.set_offset(Default::default());
            // The page left takes what it held with it, and the page
            // shown is made ready.
            if before == Some(Item::Print) {
                self.leave_print_page();
            }
            if before == Some(Item::Info) {
                self.leave_info(cx);
            }
            match page {
                Item::Print => {
                    self.enter_print_page();
                    self.look_for_printers(cx);
                }
                Item::SaveAs => self.enter_save_as(),
                Item::New => {
                    self.backstage.templates = super::templates::folder()
                        .map(|f| super::templates::templates_in(&f))
                        .unwrap_or_default();
                }
                _ => {}
            }
            self.backstage.opening = true;
        }
        window.focus(&self.backstage.focus, cx);
        cx.notify();
    }

    /// Opens a file of the recent list (see [`Workbook::open_path`],
    /// which brings forward a window that has it open already).
    pub(super) fn open_recent(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_path(path, window, cx);
    }

    /// The back arrow and Escape: back to the workbook. A dialog opened
    /// from the view (Page Setup, from Print) is answered first: the
    /// grid would take the keyboard from under it.
    pub(super) fn close_backstage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.print_ui.dialog.is_some() || self.print_ui.is_exporting() {
            cx.notify();
            return;
        }
        match self.backstage.page.take() {
            Some(Item::Print) => self.leave_print_page(),
            Some(Item::Info) => self.leave_info(cx),
            _ => {}
        }
        self.backstage.opening = false;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// An item of the navigation: the selected one is the page shown.
    fn nav_item(&self, index: usize, page: Item, cx: &mut Context<Self>) -> Stateful<Div> {
        let item = Item::NAV[index];
        let off = item == Item::Save && self.final_and_saved();
        let selected = item == page;
        let press: Press = Rc::new(move |this, window, cx| this.backstage_press(item, window, cx));
        let id = nav_id(index);
        let kind = Kind::Cell {
            chosen: selected,
            grid: 0,
            columns: 1,
        };
        let (focused, stop_id) =
            dialog::stop_with(&id, kind, false, press.clone(), Extra::default());
        // Excel's navigation is a list whose items are selected; the one
        // of a command is never the selected one.
        let el = Access::new(Role::ListItem, item.label())
            .selected(selected)
            .place(index, Item::NAV.len())
            .access_key(Some(format!("Alt, F, {}", item.keytip())))
            .current(focused)
            .disabled(off)
            .apply(div().id(id));
        let el = dialog::pressed(el, &stop_id, cx, press);
        let color = if off {
            colors::fg_disabled()
        } else if selected {
            colors::brand_stroke()
        } else {
            colors::fg1()
        };
        dialog::focus_ring(el, focused)
            .relative()
            .h(px(NAV_ITEM_H))
            .flex()
            .flex_none()
            .items_center()
            .pl(px(NAV_TEXT_X))
            .cursor_pointer()
            .text_color(color)
            .when(selected, |d| d.semibold())
            .hover(|d| d.bg(nav_hover()))
            // The bar of the page shown, beside its item.
            .when(selected, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(NAV_BAR_X))
                        .top(px((NAV_ITEM_H - NAV_BAR_H) / 2.))
                        .w(px(NAV_BAR_W))
                        .h(px(NAV_BAR_H))
                        .radius_small()
                        .bg(colors::brand_stroke()),
                )
            })
            .children(item.icon().map(|name| {
                let tint = if selected || off {
                    color
                } else {
                    colors::fg2()
                };
                icon(name, tokens::ICON, tint)
                    .absolute()
                    .left(px(NAV_ICON_X))
            }))
            .child(item.label())
    }

    /// The navigation column: the back arrow, the items, and Options at
    /// its foot.
    fn backstage_nav(&self, page: Item, cx: &mut Context<Self>) -> Stateful<Div> {
        let back: Press = Rc::new(|this, window, cx| this.close_backstage(window, cx));
        let back_id = ElementId::from("backstage-back");
        // The arrow is the first item of the list, as in Excel: the Up
        // key reaches it from Home.
        dialog::new_set();
        let kind = Kind::Cell {
            chosen: false,
            grid: 0,
            columns: 1,
        };
        let (focused, stop_id) =
            dialog::stop_with(&back_id, kind, false, back.clone(), Extra::default());
        let back_el = Access::new(Role::Button, "Back")
            .shortcut(Some("Esc"))
            .current(focused)
            .apply(div().id(back_id));
        let back_el = dialog::focus_ring(dialog::pressed(back_el, &stop_id, cx, back), focused)
            .h(px(BACK_H))
            .pl(px(BACK_X))
            .flex()
            .flex_none()
            .items_center()
            .cursor_pointer()
            .hover(|d| d.bg(nav_hover()))
            .child(
                div()
                    .size(px(BACK))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(colors::fg1())
                    .child(icon("chevron_left", 12., colors::fg1())),
            );
        let separator = || {
            div()
                .h(px(NAV_SEPARATOR))
                .flex()
                .flex_none()
                .items_center()
                .px(px(NAV_SEPARATOR_INSET))
                .child(
                    div()
                        .h(px(tokens::STROKE_THIN))
                        .w_full()
                        .bg(colors::stroke1()),
                )
        };
        let mut top = div().flex().flex_col();
        let mut foot = div().flex().flex_col().pb(px(NAV_FOOT)).child(separator());
        for (index, item) in Item::NAV.iter().enumerate() {
            let el = self.nav_item(index, page, cx);
            if item.at_foot() {
                foot = foot.child(el);
                continue;
            }
            if item.starts_group() {
                top = top.child(separator());
            }
            top = top.child(el);
        }
        Access::new(Role::List, "File")
            .apply(div().id("backstage-nav-column"))
            .w(px(NAV_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .justify_between()
            .bg(nav_bg())
            .radius_window(self.window_corners().bottom().left())
            .child(div().flex().flex_col().child(back_el).child(top))
            .child(foot)
    }

    /// The backstage view, while it is open: over everything below the
    /// title bar.
    pub(super) fn render_backstage(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let page = self.backstage.page?;
        if page == Item::Info {
            self.summarise_inspection();
        }
        let nav = self.backstage_nav(page, cx);
        // A control of the page a key moves the focus to is scrolled
        // into view.
        let scroll = self.backstage.scroll.clone();
        let body = dialog::scrolled(&scroll, || match page {
            Item::Home => self.home_page(cx),
            Item::New => self.new_page(cx),
            Item::Open => self.open_page(cx),
            Item::Info => self.info_page(window, cx),
            Item::SaveAs => self.save_as_page(window, cx),
            Item::Export => self.export_page(cx),
            Item::Print => self.print_page(window, cx),
            Item::Save | Item::Close | Item::Options => div(),
        });
        // The Print page fills the view and scrolls its own column; the
        // others scroll whole.
        let page_el = div()
            .id("backstage-page")
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(colors::bg3())
            .radius_window(self.window_corners().bottom().right())
            .when(page != Item::Print, |d| {
                d.overflow_y_scroll().track_scroll(&self.backstage.scroll)
            })
            .child(body);
        let surface = dialog::surface("backstage", cx)
            .key_context(BACKSTAGE_CONTEXT)
            .track_focus(&self.backstage.focus)
            // Ctrl+S is the navigation's Save, as in Excel: the workbook
            // is saved and the view closes, or Save As shows for one
            // with no file.
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                this.backstage_press(Item::Save, window, cx);
            }));
        let surface = Access::new(Role::Group, "Backstage view")
            .apply(surface)
            .absolute()
            .left_0()
            .top(px(self.title_bar_height()))
            .bottom_0()
            .w_full()
            .flex()
            .occlude()
            .bg(colors::bg3())
            .radius_window(self.window_corners().bottom())
            .text_color(colors::fg1())
            .type_body()
            .child(nav)
            .child(page_el)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                // Enter shows the item or presses the control the ring
                // is on; in the file name of Save As it saves.
                if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                } else if this.backstage.page == Some(Item::SaveAs) {
                    this.save_from_backstage(window, cx);
                } else {
                    this.take_property(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                if this.dialog_keys.on_control() || !this.drop_property(cx) {
                    this.close_backstage(window, cx);
                }
            }));
        let surface = self.print_page_keys(surface, cx);
        let surface = self.text_keys(surface, TextTarget::Backstage, cx);
        if std::mem::take(&mut self.backstage.opening) {
            let at = Item::NAV.iter().position(|i| *i == page).unwrap_or(0);
            self.dialog_keys.start_on(nav_id(at));
            // Drawn again, with the ring where it now is.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
        Some(surface)
    }
}

#[cfg(test)]
mod tests;
