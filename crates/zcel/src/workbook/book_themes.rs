//! The workbook's theme on the Page Layout tab: the Themes, Colors and
//! Fonts galleries, each of Excel's built-in ones drawn in itself with
//! the current one marked, and Customize Colors and Customize Fonts,
//! which give the book's theme colours or fonts of its own. The same
//! lists by name are menus, for the menu bar and the command search.

use gpui::{
    Action, AnyElement, Context, Div, ElementId, FocusHandle, InteractiveElement, MenuItem, Rgba,
    ScrollHandle, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::theme::{COLOR_SETS, FONT_SETS, THEMES};
use zcel_core::{Color, TextBuffer};

use super::dialog_field::error_line;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, dialog, format_cells, styling, widgets};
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
/// The name Excel offers for a new set.
const CUSTOM: &str = "Custom 1";

/// One of the three galleries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gallery {
    Themes,
    Colors,
    Fonts,
}

impl Gallery {
    /// The gallery the ribbon control `id` opens.
    pub(super) fn of(id: &str) -> Option<Self> {
        match id {
            "page_layout.themes.themes" => Some(Self::Themes),
            "page_layout.themes.colors" => Some(Self::Colors),
            "page_layout.themes.fonts" => Some(Self::Fonts),
            _ => None,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Themes => "Themes",
            Self::Colors => "Colors",
            Self::Fonts => "Fonts",
        }
    }
}

/// Create New Theme Colors.
struct ColorsDialog {
    name: TextBuffer,
    colors: [u32; 12],
    /// The colours it opened with, which Reset gives back.
    start: [u32; 12],
    error: Option<&'static str>,
}

/// Create New Theme Fonts.
struct FontsDialog {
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
    pub(super) focus: FocusHandle,
}

impl ThemesUi {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            gallery: None,
            opening: false,
            colors: None,
            fonts: None,
            scroll: ScrollHandle::new(),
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
    themes
        .map(|(i, t)| item(t.label, ThemeChoice::Theme(i), facts))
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
            self.themes.opening = true;
            self.themes.scroll = ScrollHandle::new();
            window.focus(&self.themes.focus, cx);
        }
    }

    fn close_themes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ui = &mut self.themes;
        (ui.gallery, ui.colors, ui.fonts) = (None, None, None);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Gives the workbook the built-in theme, colours or fonts chosen.
    fn pick_theme(&mut self, choice: ThemeChoice, window: &mut Window, cx: &mut Context<Self>) {
        if self.themes.gallery.is_some() {
            self.close_themes(window, cx);
        }
        self.update(cx, |s| s.apply_theme_choice(choice));
    }

    fn customize_theme_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.themes_ready(cx) {
            return;
        }
        let colors = &self.state.book.theme().colors;
        // A set of the book's own is changed under its name.
        let name = match colors.preset() {
            Some(_) => CUSTOM,
            None => colors.name.as_str(),
        };
        let mut name = TextBuffer::new(name);
        name.select_all();
        self.themes.colors = Some(ColorsDialog {
            name,
            colors: colors.colors,
            start: colors.colors,
            error: None,
        });
        self.dialog_keys.enter_field();
        window.focus(&self.themes.focus, cx);
    }

    fn customize_theme_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.themes_ready(cx) {
            return;
        }
        let theme = self.state.book.theme().fonts.clone();
        let mut fonts: Vec<SharedString> = self
            .list_fonts(&zcel_core::CellStyle::default(), cx)
            .iter()
            .cloned()
            .collect();
        // The theme's own fonts are in the lists though not installed.
        let mut place = |name: &str| {
            let at = fonts.iter().position(|f| f.eq_ignore_ascii_case(name));
            at.unwrap_or_else(|| {
                fonts.insert(0, SharedString::from(name.to_owned()));
                0
            })
        };
        let minor = place(&theme.minor);
        let major = place(&theme.major);
        let minor = fonts
            .iter()
            .position(|f| f.eq_ignore_ascii_case(&theme.minor))
            .unwrap_or(minor);
        let name = match theme.preset() {
            Some(_) => CUSTOM,
            None => theme.name.as_str(),
        };
        let mut name = TextBuffer::new(name);
        name.select_all();
        self.themes.fonts = Some(FontsDialog {
            name,
            fonts: fonts.into(),
            major,
            minor,
            error: None,
        });
        self.dialog_keys.enter_field();
        window.focus(&self.themes.focus, cx);
    }

    fn save_theme_colors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.themes.colors else {
            return;
        };
        let name = d.name.text().trim().to_owned();
        if name.is_empty() {
            d.error = Some("Type a name for the theme colors.");
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let colors = d.colors;
        self.close_themes(window, cx);
        self.apply(cx, |s| s.apply_custom_colors(&name, colors));
    }

    fn save_theme_fonts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &mut self.themes.fonts else {
            return;
        };
        let name = d.name.text().trim().to_owned();
        if name.is_empty() {
            d.error = Some("Type a name for the theme fonts.");
            self.dialog_keys.enter_field();
            cx.notify();
            return;
        }
        let font = |at: usize| d.fonts.get(at).map(ToString::to_string);
        let (Some(major), Some(minor)) = (font(d.major), font(d.minor)) else {
            return;
        };
        self.close_themes(window, cx);
        self.apply(cx, |s| s.apply_custom_fonts(&name, &major, &minor));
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

    /// One cell of a gallery: `picture` named `name`, which gives the
    /// workbook `choice`; `None` is the book's own set, which is there
    /// to be seen.
    fn theme_cell(
        name: String,
        current: bool,
        columns: usize,
        picture: Div,
        choice: Option<ThemeChoice>,
        cx: &mut Context<Self>,
    ) -> (ElementId, AnyElement) {
        let fallback = ElementId::from(SharedString::from(name.clone()));
        let mut cell = widgets::gallery_cell(
            name,
            current,
            columns,
            picture,
            cx,
            move |this, window, cx| match choice {
                Some(choice) => this.pick_theme(choice, window, cx),
                None => this.close_themes(window, cx),
            },
        )
        .p(px(FRAME));
        let id = cell.interactivity().element_id.clone();
        (id.unwrap_or(fallback), cell.into_any_element())
    }

    fn render_theme_gallery(
        &mut self,
        gallery: Gallery,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.state.book.theme().clone();
        let is = |choice| self.state.theme_is(choice);
        let mut lit = None;
        let mut groups: Vec<(&'static str, Vec<AnyElement>)> = Vec::new();
        let scroll = self.themes.scroll.clone();
        let (width, foot) = dialog::scrolled(&scroll, || {
            let mut cell = |name: String, current, columns, picture, choice| {
                let (id, cell) = Self::theme_cell(name, current, columns, picture, choice, cx);
                if current {
                    lit = Some(id);
                }
                cell
            };
            match gallery {
                Gallery::Themes => {
                    let cells = THEMES.iter().enumerate().map(|(i, t)| {
                        let choice = ThemeChoice::Theme(i);
                        let picture = div()
                            .w(px(THEME_CELL.0))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(theme_picture(&t.colors.colors, t.fonts.major))
                            .child(
                                div()
                                    .w_full()
                                    .type_caption()
                                    .text_center()
                                    .truncate()
                                    .child(t.label),
                            );
                        let name = t.label.to_owned();
                        cell(name, is(choice), THEME_COLUMNS, picture, Some(choice))
                    });
                    groups.push(("Office", cells.collect()));
                    (THEMES_W, None)
                }
                Gallery::Colors => {
                    if theme.colors.preset().is_none() {
                        let name = theme.colors.name.clone();
                        let picture = colors_picture(&theme.colors.colors, &name);
                        groups.push(("Custom", vec![cell(name, true, 1, picture, None)]));
                    }
                    let cells = COLOR_SETS.iter().enumerate().map(|(i, s)| {
                        let choice = ThemeChoice::Colors(i);
                        let picture = colors_picture(&s.colors, s.label);
                        cell(s.label.to_owned(), is(choice), 1, picture, Some(choice))
                    });
                    groups.push(("Office", cells.collect()));
                    (COLOR_ROW.0 + 2. * FRAME + 2., Some(Gallery::Colors))
                }
                Gallery::Fonts => {
                    if theme.fonts.preset().is_none() {
                        let fonts = &theme.fonts;
                        let picture = fonts_picture(&fonts.name, &fonts.major, &fonts.minor);
                        let name = fonts_said(&fonts.name, &fonts.major, &fonts.minor);
                        groups.push(("Custom", vec![cell(name, true, 1, picture, None)]));
                    }
                    let cells = FONT_SETS.iter().enumerate().map(|(i, s)| {
                        let choice = ThemeChoice::Fonts(i);
                        let picture = fonts_picture(s.label, s.major, s.minor);
                        let name = fonts_said(s.label, s.major, s.minor);
                        cell(name, is(choice), 1, picture, Some(choice))
                    });
                    groups.push(("Office", cells.collect()));
                    (FONT_ROW.0 + 2. * FRAME + 2., Some(Gallery::Fonts))
                }
            }
        });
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
        let customize = match foot {
            Some(Gallery::Colors) => Some(dialog::button(
                "&Customize Colors\u{2026}",
                cx,
                Self::customize_theme_colors,
            )),
            Some(Gallery::Fonts) => Some(dialog::button(
                "&Customize Fonts\u{2026}",
                cx,
                Self::customize_theme_fonts,
            )),
            _ => None,
        };
        let close = dialog::default_button("Close", cx, Self::close_themes);
        let foot = div()
            .mt_3()
            .flex()
            .flex_none()
            .justify_between()
            .gap_2()
            .child(div().flex().children(customize))
            .child(close);
        let top = self.bar_height() + 24.;
        dialog::panel(gallery.title(), width + 40., top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.themes.focus)
            .child(list)
            .child(foot)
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
        let panel = dialog::panel("Create New Theme Colors", COLORS_W, top, window, cx)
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
        let panel = dialog::panel("Create New Theme Fonts", FONTS_W, top, window, cx)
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
        // The gallery lists it under Custom, and the dialog opens on it
        // under its name.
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
            assert_eq!(wb.themes.colors.as_ref().unwrap().name.text(), "Mine");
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
