//! The workbook's theme on the Page Layout tab: the Themes, Colors, Fonts
//! and Effects galleries, each of Excel's built-in ones drawn in itself
//! with the current one marked and tried on the sheet while the pointer
//! is on it; Customize Colors and Customize Fonts, whose sets are kept
//! for every workbook (`kept.rs`); and theme files opened and saved. The
//! same lists by name are menus, for the menu bar and the command search.

mod kept;

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    Action, AnyElement, Context, Div, ElementId, FocusHandle, InteractiveElement, MenuItem,
    MouseButton, MouseDownEvent, PathPromptOptions, Pixels, Point, PromptLevel, RenderImage, Rgba,
    ScrollHandle, SharedString, Stateful, Window, actions, canvas, div, prelude::*, px,
};
use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
use zcel_core::{Color, TextBuffer, Theme, ThemeColors};
use zcel_io::themes::{self, EFFECT_LABELS};

use super::dialog_field::error_line;
use super::text_input::TextTarget;
use super::{
    Cancel, Confirm, ContextMenu, Notice, Workbook, colors, dialog, format_cells, styling, widgets,
};
use crate::ribbon::facts::Facts;
use crate::state::ThemeChoice;
use crate::state::metrics::PX_PER_POINT;
use crate::workbook::tokens::TokenStyle;

actions!(
    zcel,
    [
        /// Open the galleries of the Themes group.
        ThemesGallery,
        ThemeColorsGallery,
        ThemeFontsGallery,
        ThemeEffectsGallery,
        /// Apply the theme of a file, and save the workbook's as one.
        BrowseForThemes,
        SaveCurrentTheme,
        /// The menu of a set the person made.
        ApplyKeptTheme,
        EditKeptTheme,
        DeleteKeptTheme,
        /// Open Create New Theme Colors and Create New Theme Fonts.
        CustomizeThemeColors,
        CustomizeThemeFonts
    ]
);

const DIALOG_CONTEXT: &str = "StyleDialog";
/// A theme's picture in the Themes gallery and how many go in a row, as
/// Excel's: four across, the name under the picture.
const THEME_CELL: (f32, f32) = (72., 44.);
const THEME_COLUMNS: usize = 4;
/// What `widgets::gallery` leaves between cells, and a cell's border
/// and the room inside it.
const GAP: f32 = 4.;
const FRAME: f32 = 3.;
const THEMES_W: f32 = THEME_COLUMNS as f32 * (THEME_CELL.0 + 2. * FRAME + 2. + GAP) - GAP;
/// A row of the Colors gallery: eight swatches side by side, then the
/// name. Excel's rows are 25 high and its swatches 12 and a half wide.
const COLOR_ROW: (f32, f32) = (230., 19.);
const SWATCH: f32 = 12.;
/// A row of the Fonts gallery: "Aa", then the name over the heading
/// font's and the body font's, each in itself.
const FONT_ROW: (f32, f32) = (230., 56.);
/// How high a gallery's list is before it scrolls.
const LIST_H: f32 = 420.;
const COLORS_W: f32 = 478.;
const FONTS_W: f32 = 466.;
/// Excel's colour buttons and font boxes.
const COLOR_W: f32 = 56.;
const FONT_W: f32 = 210.;
/// What the dialog's width leaves beside the two boxes.
const FONT_SAMPLE_W: f32 = FONTS_W - FONT_W - 40.;
/// The labels of Create New Theme Colors with the place of each colour
/// in the theme as files number it: Excel lists the dark one of a pair
/// first.
const COLOR_ROWS: [(&str, usize); 12] = [
    ("&Text/Background - Dark 1", 1),
    ("Text/&Background - Light 1", 0),
    ("Text/Background - &Dark 2", 3),
    ("Text/Background - &Light 2", 2),
    ("Accent &1", 4),
    ("Accent &2", 5),
    ("Accent &3", 6),
    ("Accent &4", 7),
    ("Accent &5", 8),
    ("Accent &6", 9),
    ("&Hyperlink", 10),
    ("&Followed Hyperlink", 11),
];
/// The colours a row of the Colors gallery shows, as Excel orders them:
/// dark 2 and light 2, then the accents... after dark 1 and light 1.
const SHOWN: [usize; 8] = [3, 2, 4, 5, 6, 7, 8, 9];
/// The sizes in points of the samples: a heading, body text and the
/// body font's name in a row of the Fonts gallery.
const HEADING_PT: f32 = 14.;
const BODY_PT: f32 = 11.;
const SMALL_PT: f32 = 9.;
/// The name Excel offers for a theme's file.
const NEW_THEME: &str = "Theme1.thmx";

/// One of the four galleries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gallery {
    Themes,
    Colors,
    Fonts,
    Effects,
}

/// What a cell of a gallery gives the workbook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Built(ThemeChoice),
    /// The set the person made at this place of the gallery's.
    Kept(usize),
    /// What the workbook has, which is no set of the gallery's.
    Own,
}

impl Gallery {
    /// The gallery the ribbon control `id` opens.
    pub(super) fn of(id: &str) -> Option<Self> {
        match id {
            "page_layout.themes.themes" => Some(Self::Themes),
            "page_layout.themes.colors" => Some(Self::Colors),
            "page_layout.themes.fonts" => Some(Self::Fonts),
            "page_layout.themes.effects" => Some(Self::Effects),
            _ => None,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Themes => "Themes",
            Self::Colors => "Colors",
            Self::Fonts => "Fonts",
            Self::Effects => "Effects",
        }
    }
}

/// Create New Theme Colors.
struct ColorsDialog {
    /// The set being edited, by its name; a new one has none.
    old: Option<String>,
    name: TextBuffer,
    colors: [u32; 12],
    /// The colours it opened with, which Reset gives back.
    start: [u32; 12],
    error: Option<&'static str>,
}

/// Create New Theme Fonts.
struct FontsDialog {
    /// The set being edited, by its name; a new one has none.
    old: Option<String>,
    name: TextBuffer,
    /// The installed fonts, and the two chosen of them.
    fonts: std::rc::Rc<[SharedString]>,
    major: usize,
    minor: usize,
    error: Option<&'static str>,
}

/// What of the theme's galleries and dialogs is open.
pub(super) struct ThemesUi {
    gallery: Option<Gallery>,
    /// The gallery was opened and has not been drawn yet: the keyboard
    /// starts on the current one.
    opening: bool,
    colors: Option<ColorsDialog>,
    fonts: Option<FontsDialog>,
    scroll: ScrollHandle,
    /// The sets the person made, as they were when the gallery opened.
    kept: kept::Kept,
    /// The one whose menu is open.
    target: Option<(Gallery, usize)>,
    /// What the pointer is on, which the sheet is shown in.
    tried: Option<Pick>,
    pictures: EffectPictures,
    pub(super) focus: FocusHandle,
}

/// The pictures of the Effects gallery, drawn once for the colours and
/// the scale they are in.
#[derive(Default)]
struct EffectPictures {
    of: Option<([u32; 12], f32)>,
    images: Vec<Option<(Arc<RenderImage>, [f64; 4])>>,
}

impl ThemesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            gallery: None,
            opening: false,
            colors: None,
            fonts: None,
            scroll: ScrollHandle::new(),
            kept: kept::Kept::default(),
            target: None,
            tried: None,
            pictures: EffectPictures::default(),
            focus: cx.focus_handle(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.gallery.is_some() || self.colors.is_some() || self.fonts.is_some()
    }

    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let colors = self.colors.as_mut().map(|d| &mut d.name);
        colors.or(self.fonts.as_mut().map(|d| &mut d.name))
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let colors = self.colors.as_ref().map(|d| &d.name);
        colors.or(self.fonts.as_ref().map(|d| &d.name))
    }
}

/// Gives the workbook the built-in theme, colours or fonts of `choice`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ApplyTheme {
    pub choice: ThemeChoice,
}

fn item(label: &str, choice: ThemeChoice, facts: &Facts) -> MenuItem {
    MenuItem::Action {
        name: label.to_owned().into(),
        action: Box::new(ApplyTheme { choice }),
        os_action: None,
        checked: facts.theme.contains(&choice),
        disabled: false,
    }
}

/// The Themes list: Excel's themes that are installed with it.
pub fn themes_menu(facts: &Facts) -> Vec<MenuItem> {
    let themes = THEMES.iter().enumerate();
    let mut items: Vec<_> = themes
        .map(|(i, t)| item(t.label, ThemeChoice::Theme(i), facts))
        .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action(
        "Browse for Themes\u{2026}",
        BrowseForThemes,
    ));
    items.push(MenuItem::action(
        "Save Current Theme\u{2026}",
        SaveCurrentTheme,
    ));
    items
}

/// The Effects list.
pub fn effects_menu(facts: &Facts) -> Vec<MenuItem> {
    let sets = EFFECT_LABELS.iter().enumerate();
    sets.map(|(i, label)| item(label, ThemeChoice::Effects(i), facts))
        .collect()
}

/// The Colors list.
pub fn colors_menu(facts: &Facts) -> Vec<MenuItem> {
    let sets = COLOR_SETS.iter().enumerate();
    let mut items: Vec<_> = sets
        .map(|(i, s)| item(s.label, ThemeChoice::Colors(i), facts))
        .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action(
        "Customize Colors\u{2026}",
        CustomizeThemeColors,
    ));
    items
}

/// The Fonts list: each pair by its name and its heading and body fonts.
pub fn fonts_menu(facts: &Facts) -> Vec<MenuItem> {
    let sets = FONT_SETS.iter().enumerate();
    let mut items: Vec<_> = sets
        .map(|(i, s)| {
            let label = if s.major == s.minor {
                format!("{}: {}", s.label, s.major)
            } else {
                format!("{}: {}, {}", s.label, s.major, s.minor)
            };
            item(&label, ThemeChoice::Fonts(i), facts)
        })
        .collect();
    items.push(MenuItem::separator());
    items.push(MenuItem::action(
        "Customize Fonts\u{2026}",
        CustomizeThemeFonts,
    ));
    items
}

fn rgb(color: u32) -> Rgba {
    gpui::rgb(color)
}

/// A theme's picture: "Aa" in its heading font on its light colour, its
/// six accents under it and a band of its dark 2 at the side. (Excel's
/// band is a picture of each theme's own.)
fn theme_picture(colors: &[u32; 12], major: &str) -> Div {
    let accents = colors[4..10].iter().map(|c| {
        div()
            .w(px(7.))
            .h(px(7.))
            .bg(rgb(*c))
            .border_1()
            .border_color(rgb(colors[0]))
    });
    let face = div()
        .flex_1()
        .h_full()
        .px_1()
        .flex()
        .flex_col()
        .justify_between()
        .child(
            div()
                .font_family(styling::shown_name(major))
                .text_size(px(HEADING_PT * PX_PER_POINT))
                .line_height(px(22.))
                .text_color(rgb(colors[1]))
                .child("Aa"),
        )
        .child(div().pb_0p5().flex().children(accents));
    div()
        .w(px(THEME_CELL.0))
        .h(px(THEME_CELL.1))
        .flex()
        .bg(rgb(colors[0]))
        .border_1()
        .border_color(colors::stroke1())
        .child(face)
        .child(div().w(px(12.)).h_full().bg(rgb(colors[3])))
}

/// A row of the Colors gallery: the swatches, then `label`.
fn colors_picture(colors: &[u32; 12], label: &str) -> Div {
    let swatches = SHOWN.iter().map(|i| {
        div()
            .w(px(SWATCH))
            .h(px(SWATCH))
            .bg(rgb(colors[*i]))
            .border_1()
            .border_color(colors::stroke1())
    });
    div()
        .w(px(COLOR_ROW.0))
        .h(px(COLOR_ROW.1))
        .flex()
        .items_center()
        .child(div().flex().flex_none().children(swatches))
        .child(
            div()
                .ml_2()
                .whitespace_nowrap()
                .child(SharedString::from(label.to_owned())),
        )
}

/// A row of the Fonts gallery.
fn fonts_picture(label: &str, major: &str, minor: &str) -> Div {
    let line = |text: &str, family: &str, size: f32| {
        div()
            .font_family(styling::shown_name(family))
            .text_size(px(size))
            .line_height(px(size + 5.))
            .whitespace_nowrap()
            .child(SharedString::from(text.to_owned()))
    };
    let sample = div()
        .w(px(40.))
        .h(px(40.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(colors::stroke1())
        .child(line("Aa", major, HEADING_PT * PX_PER_POINT));
    let names = div()
        .ml_2()
        .flex()
        .flex_col()
        .child(div().child(SharedString::from(label.to_owned())))
        .child(line(major, major, BODY_PT * PX_PER_POINT))
        .child(line(minor, minor, SMALL_PT * PX_PER_POINT));
    div()
        .w(px(FONT_ROW.0))
        .h(px(FONT_ROW.1))
        .flex()
        .items_center()
        .child(sample)
        .child(names)
}

/// A cell of the Themes and Effects galleries: `picture` over its name.
fn named_picture(picture: impl IntoElement, label: &str) -> Div {
    let name = div()
        .w_full()
        .type_caption()
        .text_center()
        .truncate()
        .child(SharedString::from(label.to_owned()));
    div()
        .w(px(THEME_CELL.0))
        .flex()
        .flex_col()
        .items_center()
        .child(picture)
        .child(name)
}

/// A picture of the Effects gallery.
fn effects_picture(image: Option<(Arc<RenderImage>, [f64; 4])>) -> Div {
    let paint = canvas(
        |_, _, _| {},
        move |frame, (), window, _| {
            if let Some((image, [x, y, w, h])) = image {
                let at = gpui::point(px(x as f32), px(y as f32));
                let size = gpui::size(px(w as f32), px(h as f32));
                let place = gpui::Bounds::new(frame.origin + at, size);
                let _ = window.paint_image(place, place, gpui::Corners::default(), image, 0, false);
            }
        },
    );
    div()
        .w(px(THEME_CELL.0))
        .h(px(THEME_CELL.1))
        .child(paint.size_full())
}

/// What a screen reader is told a pair of fonts is, as Excel says it.
fn fonts_said(label: &str, major: &str, minor: &str) -> String {
    format!("{label}, Heading Font: {major}, Body Font: {minor}")
}

impl Workbook {
    pub(super) fn theme_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &ApplyTheme, window, cx| {
            let choice = action.choice;
            this.pick_theme(choice, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ThemesGallery, window, cx| {
            this.open_theme_gallery(Gallery::Themes, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ThemeColorsGallery, window, cx| {
            this.open_theme_gallery(Gallery::Colors, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ThemeFontsGallery, window, cx| {
            this.open_theme_gallery(Gallery::Fonts, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ThemeEffectsGallery, window, cx| {
            this.open_theme_gallery(Gallery::Effects, window, cx);
        }))
        .on_action(cx.listener(|this, _: &BrowseForThemes, window, cx| {
            this.browse_for_themes(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SaveCurrentTheme, window, cx| {
            this.save_current_theme(window, cx);
        }))
        .on_action(cx.listener(|this, _: &ApplyKeptTheme, window, cx| {
            if let Some((gallery, at)) = this.themes.target {
                this.pick(gallery, Pick::Kept(at), window, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &EditKeptTheme, window, cx| {
            this.edit_kept_theme(window, cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteKeptTheme, window, cx| {
            this.delete_kept_theme(window, cx);
        }))
        .on_action(cx.listener(|this, _: &CustomizeThemeColors, window, cx| {
            this.customize_theme_colors(window, cx);
        }))
        .on_action(cx.listener(|this, _: &CustomizeThemeFonts, window, cx| {
            this.customize_theme_fonts(window, cx);
        }))
    }

    /// Whether nothing stands in the way of a gallery or dialog of the
    /// theme: what was open of them closes.
    fn themes_ready(&mut self, cx: &mut Context<Self>) -> bool {
        self.stop_trying_themes();
        let ui = &mut self.themes;
        (ui.gallery, ui.colors, ui.fonts) = (None, None, None);
        let ready = !self.is_modal() && self.state.commit();
        cx.notify();
        ready
    }

    pub(super) fn open_theme_gallery(
        &mut self,
        gallery: Gallery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.themes_ready(cx) {
            self.themes.gallery = Some(gallery);
            self.themes.kept = kept::read();
            self.themes.opening = true;
            self.themes.scroll = ScrollHandle::new();
            window.focus(&self.themes.focus, cx);
        }
    }

    fn close_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_trying_themes();
        let ui = &mut self.themes;
        (ui.gallery, ui.colors, ui.fonts) = (None, None, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Shows the workbook in its own theme again.
    fn stop_trying_themes(&mut self) {
        self.themes.tried = None;
        self.state.end_theme_preview();
    }

    /// The pointer came on a cell of `gallery`, or left it: the sheet is
    /// shown as the cell would have it.
    fn try_theme(&mut self, gallery: Gallery, pick: Pick, on: bool, cx: &mut Context<Self>) {
        if on && self.themes.gallery == Some(gallery) {
            // A menu open over the gallery is what is pointed at.
            if self.menu_is_open() {
                return;
            }
            self.stop_trying_themes();
            if let Some(theme) = self.picked_theme(gallery, pick) {
                self.themes.tried = Some(pick);
                self.state.preview_theme(theme);
            }
        } else if self.themes.tried == Some(pick) {
            self.stop_trying_themes();
        } else {
            return;
        }
        cx.notify();
    }

    /// The workbook's theme as `pick` of `gallery` makes it.
    fn picked_theme(&self, gallery: Gallery, pick: Pick) -> Option<Theme> {
        let at = match pick {
            Pick::Built(choice) => return self.state.theme_of(choice),
            Pick::Kept(at) => at,
            Pick::Own => return None,
        };
        let now = self.state.book.theme().clone();
        let kept = &self.themes.kept;
        Some(match gallery {
            Gallery::Themes => kept.themes.get(at)?.1.clone(),
            Gallery::Colors => Theme {
                colors: kept.colors.get(at)?.clone(),
                ..now
            },
            Gallery::Fonts => Theme {
                fonts: kept.fonts.get(at)?.clone(),
                ..now
            },
            Gallery::Effects => return None,
        })
    }

    /// Gives the workbook what `pick` of `gallery` is.
    fn pick(&mut self, gallery: Gallery, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        // The gallery's sets are the workbook's own theme changed.
        self.stop_trying_themes();
        let theme = self.picked_theme(gallery, pick);
        self.close_themes(window, cx);
        if let Some(theme) = theme {
            self.update(cx, |s| s.apply_theme(theme));
        }
    }

    /// Gives the workbook the built-in theme, colours, fonts or effects
    /// chosen.
    fn pick_theme(&mut self, choice: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        if self.themes.gallery.is_some() {
            self.close_themes(window, cx);
        }
        self.update(cx, |s| s.apply_theme_choice(choice));
    }

    /// The menu of the set at `at` of those the person made.
    fn open_kept_menu(
        &mut self,
        gallery: Gallery,
        at: usize,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.stop_trying_themes();
        self.themes.target = Some((gallery, at));
        let mut items = vec![MenuItem::action("Apply", ApplyKeptTheme)];
        if gallery != Gallery::Themes {
            items.push(MenuItem::action("Edit\u{2026}", EditKeptTheme));
        }
        items.push(MenuItem::action("Delete\u{2026}", DeleteKeptTheme));
        self.open_menu(items, position, cx);
    }

    /// Shift+F10 in a gallery: the menu of the set the keyboard is on.
    fn kept_menu_by_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gallery) = self.themes.gallery else {
            return;
        };
        let Some((ElementId::NamedChild(_, label), _)) = self.dialog_keys.held() else {
            return;
        };
        let kept = &self.themes.kept;
        let label: &str = label.as_ref();
        let at = match gallery {
            Gallery::Themes => kept.themes.iter().position(|(name, _)| name == label),
            Gallery::Colors => kept.colors.iter().position(|c| c.name == label),
            Gallery::Fonts => kept
                .fonts
                .iter()
                .position(|f| fonts_said(&f.name, &f.major, &f.minor) == label),
            Gallery::Effects => None,
        };
        if let Some(at) = at {
            let middle = window.viewport_size().width / 2.;
            let place = gpui::point(middle, px(self.bar_height() + 60.));
            self.open_kept_menu(gallery, at, place, cx);
            self.show_menu_cues();
        }
    }

    fn edit_kept_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.themes.target {
            Some((Gallery::Colors, at)) => {
                if let Some(colors) = self.themes.kept.colors.get(at).cloned() {
                    self.open_theme_colors(Some(colors), window, cx);
                }
            }
            Some((Gallery::Fonts, at)) => {
                if let Some(f) = self.themes.kept.fonts.get(at).cloned() {
                    self.open_theme_fonts(Some((f.name, f.major, f.minor)), window, cx);
                }
            }
            _ => {}
        }
    }

    /// Asks, and deletes the set whose menu was opened. Workbooks in it
    /// stay in it.
    fn delete_kept_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((gallery, at)) = self.themes.target else {
            return;
        };
        let kept = &self.themes.kept;
        let (name, what) = match gallery {
            Gallery::Themes => (kept.themes.get(at).map(|t| t.0.clone()), "this theme"),
            Gallery::Colors => (
                kept.colors.get(at).map(|c| c.name.clone()),
                "these theme colors",
            ),
            Gallery::Fonts => (
                kept.fonts.get(at).map(|f| f.name.clone()),
                "these theme fonts",
            ),
            Gallery::Effects => return,
        };
        let Some(name) = name else {
            return;
        };
        self.close_themes(window, cx);
        let question = format!("Delete {what}?");
        let answer = window.prompt(
            PromptLevel::Warning,
            &question,
            Some(&name),
            &["Yes", "No"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            let _ = this.update(cx, |wb, cx| {
                if let Err(e) = kept::delete(gallery, &name) {
                    wb.theme_error(format!("Couldn't delete {name}: {e}"), cx);
                }
            });
        })
        .detach();
    }

    fn theme_error(&mut self, message: String, cx: &mut Context<Self>) {
        self.notice = Some(Notice::error(message));
        cx.notify();
    }

    /// Browse for Themes: asks for a file and gives the workbook its theme.
    fn browse_for_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_themes(window, cx);
        if self.is_modal() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { themes::read_theme(&path) }
                })
                .await;
            let _ = this.update(cx, |wb, cx| wb.theme_read(path, read, cx));
        })
        .detach();
    }

    /// The theme of the file at `path` was read.
    fn theme_read(
        &mut self,
        path: PathBuf,
        read: Result<Theme, zcel_io::Error>,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(theme) => self.update(cx, |s| s.apply_theme(theme)),
            Err(e) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                self.theme_error(format!("Couldn't open the theme of {name}: {e}"), cx);
            }
        }
    }

    /// Save Current Theme: asks where, first in the folder whose themes
    /// the gallery lists.
    fn save_current_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_themes(window, cx);
        if self.is_modal() {
            return;
        }
        let folder = kept::folder(Gallery::Themes).unwrap_or_default();
        let _ = std::fs::create_dir_all(&folder);
        let chosen = cx.prompt_for_new_path(&folder, Some(NEW_THEME));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let _ = this.update(cx, |wb, cx| wb.save_theme_as(path, cx));
        })
        .detach();
    }

    /// Writes the workbook's theme to `path`, called what the file is.
    fn save_theme_as(&mut self, mut path: PathBuf, cx: &mut Context<Self>) {
        let is_theme = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("thmx"));
        if !is_theme {
            path.as_mut_os_string().push(".thmx");
        }
        let name = path.file_stem().unwrap_or_default().to_string_lossy();
        let theme = Theme {
            name: name.clone().into_owned(),
            ..self.state.book.theme().clone()
        };
        if let Err(e) = themes::write_theme(&theme, &path) {
            let message = format!("Couldn't save the theme {name}: {e}");
            self.theme_error(message, cx);
        }
    }

    fn customize_theme_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_theme_colors(None, window, cx);
    }

    /// Create New Theme Colors on the workbook's colours, or Edit Theme
    /// Colors on `old`, a set the person made.
    fn open_theme_colors(
        &mut self,
        old: Option<ThemeColors>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.themes_ready(cx) {
            return;
        }
        let colors = match &old {
            Some(old) => old.colors,
            None => self.state.book.theme().colors.colors,
        };
        let old = old.map(|c| c.name);
        let name = old
            .clone()
            .unwrap_or_else(|| kept::new_name(Gallery::Colors));
        let mut name = TextBuffer::new(&name);
        name.select_all();
        self.themes.colors = Some(ColorsDialog {
            old,
            name,
            colors,
            start: colors,
            error: None,
        });
        self.dialog_keys.enter_field();
        window.focus(&self.themes.focus, cx);
    }

    fn customize_theme_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_theme_fonts(None, window, cx);
    }

    /// Create New Theme Fonts on the workbook's fonts, or Edit Theme Fonts
    /// on `old`, the name and the two fonts of a set the person made.
    fn open_theme_fonts(
        &mut self,
        old: Option<(String, String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.themes_ready(cx) {
            return;
        }
        let (old, major, minor) = match old {
            Some((name, major, minor)) => (Some(name), major, minor),
            None => {
                let theme = &self.state.book.theme().fonts;
                (None, theme.major.clone(), theme.minor.clone())
            }
        };
        let mut fonts: Vec<SharedString> = self
            .list_fonts(&zcel_core::CellStyle::default(), cx)
            .iter()
            .cloned()
            .collect();
        // The theme's own fonts are in the lists though not installed.
        for name in [&minor, &major] {
            if !fonts.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                fonts.insert(0, SharedString::from(name.clone()));
            }
        }
        let place = |name: &str| fonts.iter().position(|f| f.eq_ignore_ascii_case(name));
        let (major, minor) = (place(&major).unwrap_or(0), place(&minor).unwrap_or(0));
        let name = old
            .clone()
            .unwrap_or_else(|| kept::new_name(Gallery::Fonts));
        let mut name = TextBuffer::new(&name);
        name.select_all();
        self.themes.fonts = Some(FontsDialog {
            old,
            name,
            fonts: fonts.into(),
            major,
            minor,
            error: None,
        });
        self.dialog_keys.enter_field();
        window.focus(&self.themes.focus, cx);
    }

    /// Save: the set is kept for every workbook, and this one is in it.
    fn save_theme_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.themes.colors else {
            return;
        };
        let colors = ThemeColors {
            name: d.name.text().trim().to_owned(),
            colors: d.colors,
        };
        let old = d.old.as_deref();
        d.error = kept::refusal(Gallery::Colors, &colors.name, old);
        if d.error.is_some() {
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let kept = kept::keep_colors(&colors, old);
        self.close_themes(window, cx);
        self.apply(cx, |s| s.apply_custom_colors(colors));
        self.say_unless_kept(kept, cx);
    }

    fn save_theme_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.themes.fonts else {
            return;
        };
        let name = d.name.text().trim().to_owned();
        let old = d.old.as_deref();
        d.error = kept::refusal(Gallery::Fonts, &name, old);
        if d.error.is_some() {
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let font = |at: usize| d.fonts.get(at).map(ToString::to_string);
        let (Some(major), Some(minor)) = (font(d.major), font(d.minor)) else {
            return;
        };
        let fonts = themes::own_fonts(&name, &major, &minor);
        let kept = kept::keep_fonts(&fonts, old);
        self.close_themes(window, cx);
        self.apply(cx, |s| s.apply_custom_fonts(fonts));
        self.say_unless_kept(kept, cx);
    }

    fn say_unless_kept(&mut self, kept: Result<(), zcel_io::Error>, cx: &mut Context<Self>) {
        if let Err(e) = kept {
            let message = format!("This workbook has them, but they could not be kept: {e}");
            self.theme_error(message, cx);
        }
    }

    fn reset_theme_colors(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.themes.colors {
            d.colors = d.start;
            cx.notify();
        }
    }

    fn set_theme_color(&mut self, at: usize, color: u32, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.themes.colors {
            d.colors[at] = color;
            cx.notify();
        }
    }

    /// The open gallery or dialog of the theme, over a backdrop.
    pub(super) fn render_themes(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (panel, backdrop) = if let Some(gallery) = self.themes.gallery {
            let panel = self.render_theme_gallery(gallery, window, cx);
            // A click outside the gallery closes it, as a list.
            (panel, dialog::backdrop(cx, Self::close_themes))
        } else if self.themes.colors.is_some() {
            let panel = self.render_theme_colors(window, cx)?;
            (panel, dialog::modal_backdrop(cx))
        } else {
            let panel = self.render_theme_fonts(window, cx)?;
            (panel, dialog::modal_backdrop(cx))
        };
        let layer = div().absolute().top_0().left_0().size_full();
        Some(layer.child(backdrop).child(panel))
    }

    /// One cell of `gallery`: `picture` named `name`, which gives the
    /// workbook `pick`.
    fn theme_cell(
        gallery: Gallery,
        name: String,
        current: bool,
        picture: Div,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> (ElementId, AnyElement) {
        let fallback = ElementId::from(SharedString::from(name.clone()));
        let columns = match gallery {
            Gallery::Themes | Gallery::Effects => THEME_COLUMNS,
            Gallery::Colors | Gallery::Fonts => 1,
        };
        let mut cell = widgets::gallery_cell(
            name,
            current,
            columns,
            picture,
            cx,
            move |this, window, cx| this.pick(gallery, pick, window, cx),
        )
        .p(px(FRAME))
        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
            this.try_theme(gallery, pick, *on, cx);
        }));
        if let Pick::Kept(at) = pick {
            cell = cell.on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_kept_menu(gallery, at, event.position, cx);
                }),
            );
        }
        let id = cell.interactivity().element_id.clone();
        (id.unwrap_or(fallback), cell.into_any_element())
    }

    /// Draws the pictures of the Effects gallery, unless they are drawn.
    fn draw_effects(&mut self, scale: f32) {
        // Those of the workbook's own colours while others are tried.
        let of = (self.state.book.theme().colors.colors, scale);
        let pictures = &mut self.themes.pictures;
        if pictures.of == Some(of) {
            return;
        }
        let size = (f64::from(THEME_CELL.0), f64::from(THEME_CELL.1));
        let draw = |effects| {
            let raster = themes::effects_picture(effects, &of.0, size, f64::from(scale))?;
            let rect = raster.rect;
            Some((Arc::new(RenderImage::new(vec![raster.into_frame()])), rect))
        };
        pictures.images = themes::effect_sets().iter().map(draw).collect();
        pictures.of = Some(of);
    }

    fn render_theme_gallery(
        &mut self,
        gallery: Gallery,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if gallery == Gallery::Effects {
            self.draw_effects(window.scale_factor());
        }
        // What is marked is what the workbook has, not what is tried.
        let theme = self.state.kept_theme().clone();
        let is = |choice| self.state.theme_is(choice);
        let kept = &self.themes.kept;
        let mut lit = None;
        let mut groups: Vec<(&'static str, Vec<AnyElement>)> = Vec::new();
        let scroll = self.themes.scroll.clone();
        let width =
            dialog::scrolled(&scroll, || {
                let mut cell = |name: String, current: bool, picture: Div, pick: Pick| {
                    let (id, cell) = Self::theme_cell(gallery, name, current, picture, pick, cx);
                    if current {
                        lit = Some(id);
                    }
                    cell
                };
                let mut custom = Vec::new();
                match gallery {
                    Gallery::Themes => {
                        for (i, (name, t)) in kept.themes.iter().enumerate() {
                            let picture = theme_picture(&t.colors.colors, &t.fonts.major);
                            let picture = named_picture(picture, name);
                            let current = t.is_same(&theme);
                            custom.push(cell(name.clone(), current, picture, Pick::Kept(i)));
                        }
                        groups.push(("Custom", custom));
                        let cells = THEMES.iter().enumerate().map(|(i, t)| {
                            let choice = ThemeChoice::Theme(i);
                            let picture = theme_picture(&t.colors.colors, t.fonts.major);
                            let picture = named_picture(picture, t.label);
                            let name = t.label.to_owned();
                            cell(name, is(choice), picture, Pick::Built(choice))
                        });
                        groups.push(("Office", cells.collect()));
                        THEMES_W
                    }
                    Gallery::Colors => {
                        let known = theme.colors.preset().is_some();
                        if !known && !kept.colors.contains(&theme.colors) {
                            let name = theme.colors.name.clone();
                            let picture = colors_picture(&theme.colors.colors, &name);
                            custom.push(cell(name, true, picture, Pick::Own));
                        }
                        for (i, set) in kept.colors.iter().enumerate() {
                            let picture = colors_picture(&set.colors, &set.name);
                            let current = *set == theme.colors;
                            custom.push(cell(set.name.clone(), current, picture, Pick::Kept(i)));
                        }
                        groups.push(("Custom", custom));
                        let cells = COLOR_SETS.iter().enumerate().map(|(i, s)| {
                            let choice = ThemeChoice::Colors(i);
                            let picture = colors_picture(&s.colors, s.label);
                            cell(s.label.to_owned(), is(choice), picture, Pick::Built(choice))
                        });
                        groups.push(("Office", cells.collect()));
                        COLOR_ROW.0 + 2. * FRAME + 2.
                    }
                    Gallery::Fonts => {
                        let fonts = &theme.fonts;
                        let known = fonts.preset().is_some();
                        let sets = kept.fonts.iter().enumerate();
                        let sets = sets.map(|(i, f)| (f, f.is_same(fonts), Pick::Kept(i)));
                        let own = (!known && !kept.fonts.iter().any(|f| f.is_same(fonts)))
                            .then_some((fonts, true, Pick::Own));
                        for (f, current, pick) in own.into_iter().chain(sets) {
                            let picture = fonts_picture(&f.name, &f.major, &f.minor);
                            let name = fonts_said(&f.name, &f.major, &f.minor);
                            custom.push(cell(name, current, picture, pick));
                        }
                        groups.push(("Custom", custom));
                        let cells = FONT_SETS.iter().enumerate().map(|(i, s)| {
                            let choice = ThemeChoice::Fonts(i);
                            let picture = fonts_picture(s.label, s.major, s.minor);
                            let name = fonts_said(s.label, s.major, s.minor);
                            cell(name, is(choice), picture, Pick::Built(choice))
                        });
                        groups.push(("Office", cells.collect()));
                        FONT_ROW.0 + 2. * FRAME + 2.
                    }
                    Gallery::Effects => {
                        let images = &self.themes.pictures.images;
                        let cells = EFFECT_LABELS.iter().enumerate().map(|(i, label)| {
                            let choice = ThemeChoice::Effects(i);
                            let picture = effects_picture(images.get(i).cloned().flatten());
                            let picture = named_picture(picture, label);
                            let name = (*label).to_owned();
                            cell(name, is(choice), picture, Pick::Built(choice))
                        });
                        groups.push(("Office", cells.collect()));
                        THEMES_W
                    }
                }
            });
        groups.retain(|(_, cells)| !cells.is_empty());
        let mut list = div()
            .id("theme-gallery")
            .max_h(px(LIST_H))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll);
        for (label, cells) in groups {
            let gallery = widgets::gallery(label, || cells);
            list = list
                .child(dialog::section(label).flex_none())
                .child(gallery.flex_none().w(px(width)));
        }
        if std::mem::take(&mut self.themes.opening)
            && let Some(id) = lit
        {
            self.dialog_keys.start_on(id);
            // Drawn again, with the focus where it now is.
            let this = cx.entity();
            cx.defer(move |cx| this.update(cx, |_, cx| cx.notify()));
        }
        let more: Vec<Stateful<Div>> = match gallery {
            Gallery::Themes => vec![
                dialog::button("&Browse for Themes\u{2026}", cx, Self::browse_for_themes),
                dialog::button("S&ave Current Theme\u{2026}", cx, Self::save_current_theme),
            ],
            Gallery::Colors => vec![dialog::button(
                "&Customize Colors\u{2026}",
                cx,
                Self::customize_theme_colors,
            )],
            Gallery::Fonts => vec![dialog::button(
                "&Customize Fonts\u{2026}",
                cx,
                Self::customize_theme_fonts,
            )],
            Gallery::Effects => Vec::new(),
        };
        let close = dialog::default_button("Close", cx, Self::close_themes);
        let foot = div()
            .mt_3()
            .flex()
            .flex_none()
            .justify_between()
            .gap_2()
            .child(div().flex().flex_wrap().gap_2().children(more))
            .child(close);
        let top = self.bar_height() + 24.;
        dialog::panel(gallery.title(), width + 40., top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.themes.focus)
            .child(list)
            .child(foot)
            .on_action(cx.listener(|this, _: &ContextMenu, window, cx| {
                this.kept_menu_by_keys(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_themes(window, cx);
            }))
    }

    /// The row of the name, which both dialogs end with.
    fn theme_name_row(&self, text: &str, window: &Window, cx: &mut Context<Self>) -> Div {
        let label = dialog::label("&Name:").flex_none();
        let target = TextTarget::ThemeSet;
        let field = self.dialog_field(target, "Name:", text, true, false, window, cx, |_, _, _| {});
        div()
            .mt_3()
            .flex()
            .items_center()
            .gap_2()
            .child(label)
            .child(div().flex_1().child(field))
    }

    /// The keys of a dialog of the theme, which wait while More Colors
    /// is open over it.
    fn theme_dialog_keys(
        &self,
        panel: Stateful<Div>,
        save: fn(&mut Self, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if self.more_colors.is_open() {
            return panel;
        }
        let panel = panel
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.themes.focus)
            .on_action(cx.listener(move |this, _: &Confirm, window, cx| {
                save(this, window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_themes(window, cx);
            }));
        self.text_keys(panel, TextTarget::ThemeSet, cx)
    }

    fn render_theme_colors(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.themes.colors.as_ref()?;
        let palette = format_cells::palette();
        let swatches: Vec<widgets::Swatch> = palette
            .iter()
            .map(|(name, rgb)| (name.clone(), gpui::rgb(*rgb)))
            .collect();
        let rows = COLOR_ROWS.iter().map(|(label, at)| {
            let (at, now, start) = (*at, d.colors[*at], d.start[*at]);
            let place = palette.iter().position(|(_, rgb)| *rgb == now);
            let other = Some((SharedString::from(format!("#{now:06X}")), rgb(now)));
            let palette = palette.clone();
            let name = label.replace('&', "");
            let label = dialog::label(label);
            let combo = widgets::color_combo(
                &name,
                "As It Was",
                &swatches,
                // The first item gives back the colour the dialog opened
                // with; it is not a colour of the palette.
                place.map(|i| i + 1),
                other,
                10,
                true,
                COLOR_W,
                cx,
                move |this, i, window, cx| {
                    if i > palette.len() {
                        let done =
                            move |this: &mut Self,
                                  c: Color,
                                  _: &mut Window,
                                  cx: &mut Context<Self>| {
                                this.set_theme_color(at, c.to_rgb(), cx);
                            };
                        this.open_more_colors(Some(Color::rgb(now)), done, window, cx);
                        return;
                    }
                    let picked = i.checked_sub(1).map_or(start, |i| palette[i].1);
                    this.set_theme_color(at, picked, cx);
                },
            );
            div()
                .h(px(27.))
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(label)
                .child(combo)
        });
        let rows: Vec<Div> = rows.collect();
        let left = div()
            .flex()
            .flex_col()
            .child(div().pb_1().child("Theme colors"))
            .children(rows);
        let right = div()
            .flex()
            .flex_col()
            .child(div().pb_1().child("Sample"))
            .child(
                div()
                    .flex()
                    .border_1()
                    .border_color(colors::stroke1())
                    .child(Self::colors_sample(&d.colors, true))
                    .child(Self::colors_sample(&d.colors, false)),
            );
        let reset = if d.colors == d.start {
            dialog::disabled_button("Reset")
        } else {
            dialog::button("&Reset", cx, Self::reset_theme_colors)
        };
        let buttons = div()
            .mt_3()
            .flex()
            .flex_none()
            .justify_between()
            .child(reset)
            .child(div().flex().gap_2().children([
                dialog::default_button("&Save", cx, Self::save_theme_colors),
                dialog::button("Cancel", cx, Self::close_themes),
            ]));
        let top = self.bar_height() + 24.;
        let title = match d.old {
            Some(_) => "Edit Theme Colors",
            None => "Create New Theme Colors",
        };
        let panel = dialog::panel(title, COLORS_W, top, window, cx)
            .child(div().flex().gap_4().child(left).child(right))
            .child(self.theme_name_row(d.name.text(), window, cx))
            .children(error_line(d.error))
            .child(buttons);
        Some(self.theme_dialog_keys(panel, Self::save_theme_colors, cx))
    }

    /// Half of the sample of Create New Theme Colors: text, the accents
    /// as bars and the two hyperlinks, on the dark ground or the light.
    fn colors_sample(colors: &[u32; 12], dark: bool) -> Div {
        let (ground, text) = if dark {
            (colors[3], colors[0])
        } else {
            (colors[0], colors[1])
        };
        let bars = colors[4..10].iter().enumerate().map(|(i, c)| {
            div()
                .w(px(9.))
                .h(px(14. + 5. * ((i * 3) % 5) as f32))
                .bg(rgb(*c))
        });
        let link = |text: &'static str, color: u32| {
            div()
                .type_caption()
                .text_color(rgb(color))
                .underline()
                .child(text)
        };
        div()
            .w(px(96.))
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgb(ground))
            .text_color(rgb(text))
            .child("Text")
            .child(div().h(px(40.)).flex().items_end().gap_0p5().children(bars))
            .child(link("Hyperlink", colors[10]))
            .child(link("Hyperlink", colors[11]))
    }

    fn render_theme_fonts(&self, window: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let d = self.themes.fonts.as_ref()?;
        let combo = |label: &str, name: &str, at: usize, heading: bool, cx: &mut Context<Self>| {
            let label = dialog::label(label);
            let combo = widgets::combo(
                name,
                &d.fonts,
                Some(at),
                &[],
                FONT_W,
                cx,
                move |this, i, _, cx| {
                    if let Some(d) = &mut this.themes.fonts {
                        if heading {
                            d.major = i;
                        } else {
                            d.minor = i;
                        }
                        cx.notify();
                    }
                },
            );
            div().flex().flex_col().gap_0p5().child(label).child(combo)
        };
        let major = combo("&Heading font:", "Heading font", d.major, true, cx);
        let minor = combo("&Body font:", "Body font", d.minor, false, cx);
        let family = |at: usize| {
            let name = d.fonts.get(at).cloned().unwrap_or_default();
            styling::shown_name(&name)
        };
        let sample = div()
            .w(px(FONT_SAMPLE_W))
            .flex_none()
            .flex()
            .flex_col()
            .child(div().pb_0p5().child("Sample"))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .p_2()
                    .overflow_hidden()
                    .border_1()
                    .border_color(colors::stroke1())
                    .bg(colors::cell_bg())
                    .text_color(colors::cell_text())
                    .child(
                        div()
                            .font_family(family(d.major))
                            .text_size(px(HEADING_PT * PX_PER_POINT))
                            .line_height(px(24.))
                            .child("Heading"),
                    )
                    .child(
                        div()
                            .font_family(family(d.minor))
                            .text_size(px(BODY_PT * PX_PER_POINT))
                            .line_height(px(18.))
                            .child("Body text body text body text. Body text body text."),
                    ),
            );
        let left = div().flex().flex_col().gap_2().child(major).child(minor);
        let top = self.bar_height() + 24.;
        let title = match d.old {
            Some(_) => "Edit Theme Fonts",
            None => "Create New Theme Fonts",
        };
        let panel = dialog::panel(title, FONTS_W, top, window, cx)
            .child(div().flex().gap_4().child(left).child(sample))
            .child(self.theme_name_row(d.name.text(), window, cx))
            .children(error_line(d.error))
            .child(dialog::buttons([
                dialog::default_button("&Save", cx, Self::save_theme_fonts),
                dialog::button("Cancel", cx, Self::close_themes),
            ]));
        Some(self.theme_dialog_keys(panel, Self::save_theme_fonts, cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};
    use zcel_core::{Book, Theme};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| window.focus(&wb.focus, cx));
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The names a screen reader is told of what the last frame drew.
    fn said() -> Vec<String> {
        let seen = seen::last_frame().into_iter();
        seen.map(|a| a.label.to_string()).collect()
    }

    #[gpui::test]
    fn a_gallery_lists_what_excel_does_and_gives_what_is_chosen(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ThemeColorsGallery);
        vcx.run_until_parked();
        let names = said();
        for name in ["Colors", "Office", "Blue Warm", "Customize Colors\u{2026}"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        assert!(!names.iter().any(|n| n == "Custom"));
        wb.update_in(vcx, |wb, window, cx| {
            assert_eq!(wb.themes.gallery, Some(Gallery::Colors));
            assert!(wb.is_modal());
            let blue = COLOR_SETS.iter().position(|s| s.label == "Blue").unwrap();
            wb.pick_theme(ThemeChoice::Colors(blue), window, cx);
            assert_eq!(wb.themes.gallery, None);
            assert_eq!(wb.state.book.theme().colors.name, "Blue");
        });
        // The fonts are said as Excel says them, and Escape closes the
        // gallery with nothing changed.
        vcx.dispatch_action(ThemeFontsGallery);
        vcx.run_until_parked();
        let names = said();
        let office = "Office, Heading Font: Aptos Display, Body Font: Aptos Narrow";
        assert!(names.iter().any(|n| n == office), "{names:?}");
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            assert!(!wb.themes.is_modal());
            assert_eq!(wb.state.book.theme().fonts, Theme::office_2013().fonts);
        });
        // The themes, four to a row.
        vcx.dispatch_action(ThemesGallery);
        vcx.run_until_parked();
        let names = said();
        assert!(names.iter().any(|n| n == "Facet"), "{names:?}");
        wb.update_in(vcx, |wb, window, cx| {
            let facet = THEMES.iter().position(|t| t.label == "Facet").unwrap();
            wb.pick_theme(ThemeChoice::Theme(facet), window, cx);
            assert_eq!(wb.state.book.theme().name, "Facet");
        });
    }

    #[gpui::test]
    fn colours_of_the_books_own_are_saved_under_a_name_in_one_step(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(CustomizeThemeColors);
        vcx.run_until_parked();
        let names = said();
        for name in [
            "Create New Theme Colors",
            "Text/Background - Dark 1",
            "Accent 6",
            "Followed Hyperlink",
            "Name",
            "Save",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.themes.colors.as_ref().unwrap();
            assert_eq!(d.name.text(), "Custom 1");
            // Reset gives back the colours the dialog opened with.
            wb.set_theme_color(4, 0x112233, cx);
            wb.reset_theme_colors(window, cx);
            assert_eq!(wb.themes.colors.as_ref().unwrap().colors[4], 0x4472C4);
            wb.set_theme_color(4, 0x112233, cx);
            // A set needs a name.
            wb.themes.colors.as_mut().unwrap().name = TextBuffer::new("  ");
            wb.save_theme_colors(window, cx);
            assert!(wb.themes.colors.as_ref().unwrap().error.is_some());
            wb.themes.colors.as_mut().unwrap().name = TextBuffer::new("Mine");
            wb.save_theme_colors(window, cx);
            assert!(!wb.themes.is_modal());
            let colors = &wb.state.book.theme().colors;
            assert_eq!((colors.name.as_str(), colors.colors[4]), ("Mine", 0x112233));
        });
        // The gallery lists it under Custom, and the dialog opens on its
        // colours, for another set.
        vcx.dispatch_action(ThemeColorsGallery);
        vcx.run_until_parked();
        let names = said();
        for name in ["Custom", "Mine"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        vcx.dispatch_action(CustomizeThemeColors);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, window, cx| {
            assert_eq!(wb.themes.gallery, None);
            let d = wb.themes.colors.as_ref().unwrap();
            assert_eq!((d.name.text(), d.colors[4]), ("Custom 1", 0x112233));
            wb.close_themes(window, cx);
            // One step back and the workbook has the theme it had.
            wb.update(cx, |s| s.undo());
            assert_eq!(*wb.state.book.theme(), Theme::office_2013());
        });
    }

    #[gpui::test]
    fn fonts_of_the_books_own_are_saved_under_a_name(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(CustomizeThemeFonts);
        vcx.run_until_parked();
        let names = said();
        for name in [
            "Create New Theme Fonts",
            "Heading font",
            "Body font",
            "Name",
        ] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        wb.update_in(vcx, |wb, window, cx| {
            let d = wb.themes.fonts.as_mut().unwrap();
            // It opens on the theme's fonts, listed though not installed.
            assert_eq!(d.fonts[d.major].as_ref(), "Calibri Light");
            assert_eq!(d.fonts[d.minor].as_ref(), "Calibri");
            let at = |d: &FontsDialog, name: &str| d.fonts.iter().position(|f| f == name).unwrap();
            (d.major, d.minor) = (at(d, "Georgia"), at(d, "Verdana"));
            wb.save_theme_fonts(window, cx);
            assert!(!wb.themes.is_modal());
            let fonts = &wb.state.book.theme().fonts;
            assert_eq!(
                (
                    fonts.name.as_str(),
                    fonts.major.as_str(),
                    fonts.minor.as_str()
                ),
                ("Custom 1", "Georgia", "Verdana")
            );
            assert_eq!(wb.state.book.default_font().family.name(), "Verdana");
        });
        vcx.dispatch_action(ThemeFontsGallery);
        vcx.run_until_parked();
        let names = said();
        let custom = "Custom 1, Heading Font: Georgia, Body Font: Verdana";
        assert!(names.iter().any(|n| n == custom), "{names:?}");
    }

    #[gpui::test]
    fn sets_that_were_kept_are_in_every_workbook(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.customize_theme_colors(window, cx);
            wb.set_theme_color(4, 0x112233, cx);
            wb.themes.colors.as_mut().unwrap().name = TextBuffer::new("Mine");
            wb.save_theme_colors(window, cx);
        });
        // Another workbook lists them, not marked: it is not in them.
        wb.update_in(vcx, |wb, window, cx| {
            wb.state = crate::state::GridState::new(Book::new());
            wb.open_theme_gallery(Gallery::Colors, window, cx);
            assert_eq!(wb.themes.kept.colors.len(), 1);
            assert_ne!(wb.themes.kept.colors[0], wb.state.book.theme().colors);
            // Edited, the workbook takes them as they now are.
            wb.open_kept_menu(Gallery::Colors, 0, gpui::point(px(9.), px(9.)), cx);
        });
        vcx.run_until_parked();
        let names = said();
        for name in ["Mine", "Apply", "Edit\u{2026}", "Delete\u{2026}"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        wb.update_in(vcx, |wb, window, cx| {
            wb.close_menu(cx);
            wb.edit_kept_theme(window, cx);
            let d = wb.themes.colors.as_mut().unwrap();
            assert_eq!((d.name.text(), d.colors[4]), ("Mine", 0x112233));
            d.name = TextBuffer::new("Ours");
            wb.set_theme_color(4, 0x445566, cx);
            wb.save_theme_colors(window, cx);
            let colors = wb.state.book.theme().colors.clone();
            assert_eq!((colors.name.as_str(), colors.colors[4]), ("Ours", 0x445566));
            assert_eq!(kept::read().colors, [colors]);
            // Deleted once that is confirmed.
            wb.open_theme_gallery(Gallery::Colors, window, cx);
            wb.themes.target = Some((Gallery::Colors, 0));
            wb.delete_kept_theme(window, cx);
        });
        assert!(vcx.has_pending_prompt());
        vcx.simulate_prompt_answer("Yes");
        vcx.run_until_parked();
        assert!(kept::read().colors.is_empty());
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.book.theme().colors.name, "Ours");
        });
    }

    #[gpui::test]
    fn a_theme_is_saved_and_opened_by_its_file(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let dir = kept::folder(Gallery::Themes).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        wb.update_in(vcx, |wb, _, cx| {
            let ion = THEMES.iter().position(|t| t.label == "Ion").unwrap();
            wb.update(cx, |s| s.apply_theme_choice(ThemeChoice::Theme(ion)));
            // The name may be typed without the ending.
            wb.save_theme_as(dir.join("Mine"), cx);
            assert!(wb.notice.is_none());
            wb.update(cx, |s| s.undo());
            let path = dir.join("Mine.thmx");
            let read = themes::read_theme(&path);
            wb.theme_read(path, read, cx);
            let theme = wb.state.book.theme();
            assert_eq!(
                (theme.name.as_str(), theme.colors.name.as_str()),
                ("Mine", "Ion")
            );
            wb.update(cx, |s| s.undo());
            assert_eq!(*wb.state.book.theme(), Theme::office_2013());
            // What is no theme is said, and changes nothing.
            let path = dir.join("none.thmx");
            std::fs::write(&path, "none").unwrap();
            let read = themes::read_theme(&path);
            wb.theme_read(path, read, cx);
            assert!(wb.notice.is_some());
            assert_eq!(*wb.state.book.theme(), Theme::office_2013());
        });
    }

    #[gpui::test]
    fn effects_are_a_gallery_and_pointing_tries_them(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(ThemeEffectsGallery);
        vcx.run_until_parked();
        let names = said();
        for name in ["Effects", "Subtle Solids", "Glossy"] {
            assert!(names.iter().any(|n| n == name), "{name}: {names:?}");
        }
        wb.update_in(vcx, |wb, window, cx| {
            let images = &wb.themes.pictures.images;
            assert_eq!(images.len(), EFFECT_LABELS.len());
            assert!(images.iter().all(Option::is_some));
            let label = |l: &str| EFFECT_LABELS.iter().position(|e| *e == l).unwrap();
            let glossy = Pick::Built(ThemeChoice::Effects(label("Glossy")));
            let was = wb.state.book.shape_theme().clone();
            assert!(!wb.is_dirty());
            // Pointing shows it, and the workbook is as it was.
            wb.try_theme(Gallery::Effects, glossy, true, cx);
            assert_ne!(*wb.state.book.shape_theme(), was);
            assert!(!wb.is_dirty());
            assert_eq!(*wb.book_to_save(cx).shape_theme(), was);
            wb.try_theme(Gallery::Effects, glossy, true, cx);
            wb.try_theme(Gallery::Effects, glossy, false, cx);
            assert_eq!(*wb.state.book.shape_theme(), was);
            wb.try_theme(Gallery::Effects, glossy, true, cx);
            wb.pick(Gallery::Effects, glossy, window, cx);
            assert!(wb.is_dirty() && !wb.themes.is_modal());
            assert_eq!(wb.state.book.theme().effects.name, "Glossy");
            wb.update(cx, |s| s.undo());
            assert_eq!(*wb.state.book.shape_theme(), was);
        });
    }

    #[gpui::test]
    fn the_font_list_starts_with_the_themes_fonts(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, _, _| {
            let facts = wb.ribbon_facts_for_tests();
            let menu = crate::workbook::ribbon_actions::font_menu(&facts);
            let names: Vec<String> = menu
                .iter()
                .take(3)
                .map(|item| match item {
                    MenuItem::Action { name, .. } => name.to_string(),
                    _ => "-".to_owned(),
                })
                .collect();
            assert_eq!(names, ["Calibri Light (Headings)", "Calibri (Body)", "-"]);
        });
        vcx.dispatch_action(styling::FontThemeHeadings);
        vcx.run_until_parked();
        wb.update_in(vcx, |wb, _, _| {
            let state = &wb.state;
            let style = state.book.style_at(state.sheet(), state.active());
            let family = style.font_family.unwrap();
            assert_eq!(family.name(), "Calibri Light");
            assert_eq!(family.theme(), Some(zcel_core::ThemeFont::Major));
        });
    }
}
