//! Insert > Equation: an empty equation where text is being typed in a
//! shape, in the selected shape, or in a text box made for it. An equation
//! is typed in linear form (`a/b`, `x^2`, `\sqrt x`) and built up at each
//! space, the caret in what was built (`zcel_core::math::edit`).

use std::ops::Range;
use std::sync::Arc;

use gpui::{
    Action, AnyElement, Bounds, Context, Div, FocusHandle, Pixels, ScrollHandle, SharedString,
    Stateful, Window, actions, canvas, div, point, prelude::*, px, size,
};
use zcel_core::math::edit::{self, ZONE_TREE};
use zcel_core::math::linear::{self, ZONE_END};
use zcel_core::math::{Equation, Row, gallery, layout};
use zcel_core::shape::color::Rgba;
use zcel_core::shape::gallery::TEXT_BOX;
use zcel_core::shape::mark::{Affine, Mark};
use zcel_io::FontBook;

use super::a11y_shell::Press;
use super::shape_text::in_equation;
use super::shapes::PageShapes;
use super::{Cancel, Workbook, dialog, theme, widgets};
use crate::ribbon::facts::EquationFacts;
use crate::state::Rect;

actions!(
    zcel,
    [
        /// Put an empty equation in the text of a shape.
        InsertEquation,
        /// Build the equation the caret is in up.
        EquationProfessional,
        /// Write the equation the caret is in on one line.
        EquationLinear,
        /// Set the selected letters of an equation as ordinary text, or
        /// as mathematics again.
        EquationNormalText,
    ]
);

/// A gallery of the Equation tab.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    /// The built-in equations.
    BuiltIn,
    /// A gallery of the Structures group, by its place there.
    Structures(usize),
    Symbols,
}

/// Open a gallery of the Equation tab.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct EquationGallery {
    pub which: Which,
}

/// Put an entry of a gallery of equations where the caret is: with
/// `gallery` an entry of that gallery of structures, else a built-in
/// equation.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertEquationEntry {
    pub gallery: Option<usize>,
    pub entry: usize,
}

/// Put a symbol of the Symbols gallery where the caret is.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct InsertEquationSymbol {
    pub set: usize,
    pub symbol: usize,
}

/// The Symbols gallery's control in the ribbon.
pub(super) const SYMBOLS: &str = "equation.symbols.symbols";

const DIALOG_CONTEXT: &str = "StyleDialog";

/// The size of the text box made for an equation, in pixels at 100%.
const BOX: (f32, f32) = (220., 48.);

/// A tile of a gallery of structures: its width, its height, and how
/// many stand side by side.
const TILE: (f32, f32) = (72., 64.);
const COLUMNS: usize = 4;
/// A sign's cell in the Symbols gallery opened, and how many in a row.
const SIGN: f32 = 28.;
const SIGNS: usize = 16;
/// The room a cell takes beside its picture.
const CELL_EXTRA: f32 = 4. + 2.;
/// The size of the letters of a tile, in pixels.
const TILE_LETTERS: f64 = 14.;
const LIST_H: f32 = 460.;

/// The gallery that stands in for the list of a control of the tab.
pub(super) fn gallery_of(control: &str) -> Option<Box<dyn Action>> {
    let which = match control {
        "equation.tools.equation" => Which::BuiltIn,
        other => {
            let name = other.strip_prefix("equation.structures.")?;
            let tab = crate::ribbon::content::TABS
                .iter()
                .find(|t| t.id == "equation")?;
            let group = tab.groups.iter().find(|g| g.id == "equation.structures")?;
            Which::Structures(group.controls.iter().position(|c| c.name() == name)?)
        }
    };
    Some(Box::new(EquationGallery { which }))
}

/// What of the Equation tab's galleries is going on in a window.
pub(super) struct EquationTools {
    popup: Option<Which>,
    scroll: ScrollHandle,
    focus: FocusHandle,
    /// The set of symbols shown, in the ribbon too.
    set: usize,
    /// The entries of the gallery open as they are drawn, and the colour
    /// of their lines.
    tiles: Vec<Arc<[Mark]>>,
    drawn: Option<(Which, u32)>,
    images: PageShapes,
}

impl EquationTools {
    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            popup: None,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            set: 0,
            tiles: Vec::new(),
            drawn: None,
            images: PageShapes::default(),
        }
    }

    pub(super) fn is_modal(&self) -> bool {
        self.popup.is_some()
    }
}

/// An entry of a gallery as it is drawn: the equation it puts in, set in
/// `color` and made to fit a box `(w, h)` with its middle in the box's.
fn tile(row: Row, color: u32, (w, h): (f32, f32)) -> Arc<[Mark]> {
    let fonts = FontBook::system();
    let equation = Equation {
        display: true,
        row,
        ..Equation::default()
    };
    let laid = layout::lay_out(
        &equation,
        &layout::Setting {
            measure: fonts,
            size: TILE_LETTERS,
            color: Rgba::solid(color),
            math_font: layout::math_font(fonts),
            text_font: "Segoe UI",
        },
    );
    let (wide, tall) = (laid.width.max(1.), (laid.ascent + laid.descent).max(1.));
    let k = (f64::from(w - 8.) / wide)
        .min(f64::from(h - 8.) / tall)
        .min(1.);
    let to = Affine::scale(k, k).then(Affine::translate(
        (f64::from(w) - wide * k) / 2.,
        (f64::from(h) - tall * k) / 2. + laid.ascent * k,
    ));
    laid.placed(to, None).into()
}

impl Workbook {
    pub(super) fn equation_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertEquation, window, cx| {
            this.insert_equation(window, cx);
        }))
        .on_action(cx.listener(|this, open: &EquationGallery, window, cx| {
            this.open_equation_gallery(open.which, window, cx);
        }))
        .on_action(
            cx.listener(|this, insert: &InsertEquationEntry, window, cx| {
                let entry = match insert.gallery {
                    Some(at) => gallery::structures().get(at).map(|g| &g.entries[..]),
                    None => Some(gallery::built_in()),
                }
                .and_then(|entries| entries.get(insert.entry));
                if let Some(entry) = entry {
                    this.put_in_equation(&edit::encode(&entry.row()), window, cx);
                }
            }),
        )
        .on_action(
            cx.listener(|this, insert: &InsertEquationSymbol, window, cx| {
                let set = gallery::symbols().get(insert.set);
                if let Some(symbol) = set.and_then(|s| s.symbols.get(insert.symbol)) {
                    this.put_in_equation(symbol.text, window, cx);
                }
            }),
        )
        .on_action(cx.listener(|this, _: &EquationProfessional, window, cx| {
            this.rewrite_equation(window, cx, |row| edit::encode(&edit::built_whole(row)));
        }))
        .on_action(cx.listener(|this, _: &EquationLinear, window, cx| {
            this.rewrite_equation(window, cx, |row| {
                let equation = Equation {
                    row,
                    ..Equation::default()
                };
                // The letters of its linear form, which a line holds as
                // they are.
                edit::encode(&vec![zcel_core::math::Element::Run(
                    zcel_core::math::Run::new(linear::write(&equation)),
                )])
            });
        }))
        .on_action(cx.listener(|this, _: &EquationNormalText, window, cx| {
            this.equation_normal_text(window, cx);
        }))
    }

    /// The equation the caret is in, for the Equation tab.
    pub(super) fn equation_facts(&self) -> Option<EquationFacts> {
        let typing = self.shape_tools.typing.as_ref()?;
        let (text, caret) = (typing.text.text(), typing.text.cursor());
        let zone = zone_about(text, caret)?;
        let from = typing.text.selection().map_or(caret, |s| s.start);
        let within = from.clamp(zone.start, zone.end) - zone.start;
        Some(EquationFacts {
            normal: edit::set_by_hand(&text[zone.clone()], within).is_some_and(|s| s.normal),
            selected: typing.text.selection().is_some(),
        })
    }

    /// The keyboard goes back to the text being typed, which a press on
    /// the ribbon or in a gallery took from it. Whether a shape is typed
    /// in.
    fn back_to_text(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.shape_tools.typing.is_none() {
            return false;
        }
        let focus = self.shape_tools.text_focus.clone();
        window.focus(&focus, cx);
        true
    }

    fn insert_equation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        if self.is_modal() || self.state.editor().is_some() {
            return;
        }
        if self.typing_shape().is_none() {
            let selected = self.state.selected_drawing().map(|d| d.id);
            let id = match selected.filter(|id| self.state.takes_text(*id)) {
                Some(id) => id,
                None => {
                    // A text box of its own, in the middle of what shows.
                    let zoom = self.state.zoom();
                    let (w, h) = (BOX.0 * zoom, BOX.1 * zoom);
                    let rect = Rect {
                        x: ((self.state.viewport_width() - w) / 2.).max(0.),
                        y: ((self.state.viewport_height() - h) / 3.).max(0.),
                        w,
                        h,
                    };
                    let mut made = false;
                    self.update(cx, |s| {
                        made = s.insert_shape(TEXT_BOX, rect, (false, false))
                    });
                    match self.state.selected_drawing().filter(|_| made) {
                        Some(new) => new.id,
                        None => return,
                    }
                }
            };
            if !self.type_in_shape(id, None, window, cx) {
                return;
            }
        }
        self.edit_shape_text(cx, |b| {
            // One equation is not put in another.
            if in_equation(b.text(), b.cursor()) || b.selection().is_some() {
                return;
            }
            b.insert(&format!("{ZONE_TREE}{ZONE_END}"));
            b.move_to(b.cursor() - ZONE_END.len_utf8(), false);
        });
        // As in Excel, its tab is the one shown.
        self.ribbon_opened_equation();
    }

    /// Puts `line`, a row as `edit::encode` writes it, where the caret is
    /// in the text being typed: in the equation there, with what is
    /// selected of it in the first empty place of `line`; outside one as
    /// an equation of its own.
    fn put_in_equation(&mut self, line: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.back_to_text(window, cx) {
            return;
        }
        self.edit_shape_text(cx, |b| {
            let caret = b.cursor();
            let Some(zone) = zone_about(b.text(), caret) else {
                if !in_equation(b.text(), caret) {
                    b.insert(&format!("{ZONE_TREE}{line}{ZONE_END}"));
                    b.move_to(b.cursor() - ZONE_END.len_utf8(), false);
                }
                return;
            };
            match b
                .selection()
                .filter(|s| zone.start <= s.start && s.end <= zone.end)
            {
                Some(chosen) => {
                    let held = edit::filled(line, &b.text()[chosen.clone()]);
                    b.replace(chosen.clone(), &held);
                    b.move_to(chosen.start + held.len(), false);
                }
                None if b.selection().is_none() => b.insert(line),
                None => {}
            }
        });
    }

    /// Writes the equation the caret is in anew: `write` is given its row
    /// and gives the line it is to be.
    fn rewrite_equation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        write: impl FnOnce(Row) -> String,
    ) {
        if self.is_modal() || !self.back_to_text(window, cx) {
            return;
        }
        self.edit_shape_text(cx, |b| {
            let Some(zone) = zone_about(b.text(), b.cursor()) else {
                return;
            };
            let line = write(edit::decode(&b.text()[zone.clone()]));
            b.replace(zone.clone(), &line);
            b.move_to(zone.start + line.len(), false);
        });
    }

    fn equation_normal_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.back_to_text(window, cx) {
            return;
        }
        let on = !self.equation_facts().is_some_and(|f| f.normal);
        self.edit_shape_text(cx, |b| {
            let Some(zone) = zone_about(b.text(), b.cursor()) else {
                return;
            };
            let chosen = b
                .selection()
                .filter(|s| zone.start <= s.start && s.end <= zone.end);
            let Some(chosen) = chosen else {
                return;
            };
            let within = chosen.start - zone.start..chosen.end - zone.start;
            let (line, at) = edit::with_normal(&b.text()[zone.clone()], within, on);
            b.replace(zone.clone(), &line);
            b.move_to(zone.start + at, false);
        });
    }

    fn open_equation_gallery(&mut self, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        self.equation.popup = None;
        if self.is_modal() || self.shape_tools.typing.is_none() {
            cx.notify();
            return;
        }
        self.equation.popup = Some(which);
        self.equation.scroll = ScrollHandle::new();
        self.dialog_keys.enter_field();
        let focus = self.equation.focus.clone();
        window.focus(&focus, cx);
        cx.notify();
    }

    fn close_equation_gallery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.equation.popup = None;
        if !self.back_to_text(window, cx) {
            let focus = self.focus.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// The entries of the gallery `which`, with what each is under.
    fn equation_entries(which: Which) -> Vec<(&'static str, Vec<&'static gallery::Entry>)> {
        match which {
            Which::BuiltIn => vec![("Built-In", gallery::built_in().iter().collect())],
            Which::Structures(at) => gallery::structures()
                .get(at)
                .map(gallery::Gallery::sections)
                .unwrap_or_default(),
            Which::Symbols => Vec::new(),
        }
    }

    /// The signs the ribbon shows of the set chosen: for each its name,
    /// its picture and what a press does.
    pub(super) fn equation_symbols(&self, shown: usize) -> Vec<(SharedString, Div, Press)> {
        let at = self.equation.set;
        let Some(set) = gallery::symbols().get(at) else {
            return Vec::new();
        };
        let signs = set.symbols.iter().enumerate().take(shown);
        signs
            .map(|(i, symbol)| {
                let press: Press = std::rc::Rc::new(move |this, window, cx| {
                    this.ribbon_ran(cx);
                    this.put_in_equation(gallery::symbols()[at].symbols[i].text, window, cx);
                });
                (symbol.name.into(), sign(symbol.text), press)
            })
            .collect()
    }

    pub(super) fn render_equation_gallery(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let which = self.equation.popup?;
        let scroll = self.equation.scroll.clone();
        let (title, width, body, sets): (SharedString, f32, Vec<AnyElement>, Option<Div>) =
            match which {
                Which::Symbols => {
                    let width = SIGNS as f32 * (SIGN + CELL_EXTRA) - 4.;
                    let body = dialog::scrolled(&scroll, || self.symbol_sections(width, cx));
                    let chosen = self.equation.set;
                    let sets = gallery::symbols().iter().enumerate().map(|(i, set)| {
                        let label = div().px_2().child(set.name);
                        widgets::toggle(set.name, i == chosen, label, cx, move |this, _, cx| {
                            this.equation.set = i;
                            this.equation.scroll = ScrollHandle::new();
                            cx.notify();
                        })
                    });
                    let sets = div().flex().flex_wrap().gap_1().mb_2().children(sets);
                    ("Equation Symbols".into(), width, body, Some(sets))
                }
                _ => {
                    let color = theme::current().fg1 >> 8;
                    if self.equation.drawn != Some((which, color)) {
                        let entries = Self::equation_entries(which);
                        let all = entries.iter().flat_map(|(_, of)| of.iter());
                        self.equation.tiles = all
                            .map(|e| tile(e.row(), color, tile_size(which, e.wide)))
                            .collect();
                        self.equation.drawn = Some((which, color));
                    }
                    let width = COLUMNS as f32 * (TILE.0 + CELL_EXTRA) - 4.;
                    let body = dialog::scrolled(&scroll, || self.entry_sections(which, width, cx));
                    let title = match which {
                        Which::Structures(at) => gallery::structures()[at].name,
                        _ => "Equation",
                    };
                    (title.into(), width, body, None)
                }
            };
        let list = div()
            .id("equation-gallery")
            .max_h(px(LIST_H))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .children(body);
        let close = dialog::default_button("Close", cx, Self::close_equation_gallery);
        let top = self.bar_height() + 24.;
        let panel = dialog::panel(title, width + 40., top, window, cx)
            .children(sets)
            .child(list)
            .child(dialog::buttons([close]));
        Some(
            panel
                .key_context(DIALOG_CONTEXT)
                .track_focus(&self.equation.focus)
                .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                    this.close_equation_gallery(window, cx);
                })),
        )
    }

    fn entry_sections(&self, which: Which, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let gallery = match which {
            Which::Structures(at) => Some(at),
            _ => None,
        };
        let mut n = 0;
        let sections = Self::equation_entries(which)
            .into_iter()
            .map(|(heading, entries)| {
                let cells: Vec<AnyElement> = entries
                    .into_iter()
                    .map(|entry| {
                        let at = n;
                        n += 1;
                        let (w, h) = tile_size(which, entry.wide);
                        let picture = self.tile_picture(at, (w, h));
                        widgets::gallery_cell(entry.name, false, COLUMNS, picture, cx, {
                            move |this, window, cx| {
                                this.close_equation_gallery(window, cx);
                                let entry = InsertEquationEntry { gallery, entry: at };
                                window.dispatch_action(Box::new(entry), cx);
                            }
                        })
                        .into_any_element()
                    })
                    .collect();
                div()
                    .id(heading)
                    .flex_none()
                    .children((!heading.is_empty()).then(|| dialog::section(heading)))
                    .child(widgets::gallery(heading, || cells).w(px(width)))
                    .into_any_element()
            });
        sections.collect()
    }

    /// The picture of the `at`-th entry of the gallery open.
    fn tile_picture(&self, at: usize, (w, h): (f32, f32)) -> Div {
        let marks = self.equation.tiles.get(at).cloned();
        let images = self.equation.images.clone();
        let paint = canvas(
            |_, _, _| {},
            move |frame: Bounds<Pixels>, (), window, cx| {
                let Some(marks) = &marks else {
                    return;
                };
                let scale = window.scale_factor();
                let Some((image, rect)) = images.image(marks, scale, window, cx) else {
                    return;
                };
                let [x, y, w, h] = rect.map(|v| v as f32);
                let place = Bounds::new(frame.origin + point(px(x), px(y)), size(px(w), px(h)));
                let _ = window.paint_image(place, place, gpui::Corners::default(), image, 0, false);
            },
        );
        div().w(px(w)).h(px(h)).child(paint.size_full())
    }

    fn symbol_sections(&self, width: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let set_at = self.equation.set;
        let Some(set) = gallery::symbols().get(set_at) else {
            return Vec::new();
        };
        let mut n = 0;
        let sections = set.sections().into_iter().map(|(heading, symbols)| {
            let cells: Vec<AnyElement> = symbols
                .into_iter()
                .map(|symbol| {
                    let at = n;
                    n += 1;
                    let picture = sign(symbol.text).size(px(SIGN));
                    widgets::gallery_cell(symbol.name, false, SIGNS, picture, cx, {
                        move |this, window, cx| {
                            this.close_equation_gallery(window, cx);
                            let symbol = InsertEquationSymbol {
                                set: set_at,
                                symbol: at,
                            };
                            window.dispatch_action(Box::new(symbol), cx);
                        }
                    })
                    .into_any_element()
                })
                .collect();
            div()
                .id(heading)
                .flex_none()
                .child(dialog::section(heading))
                .child(widgets::gallery(heading, || cells).w(px(width)))
                .into_any_element()
        });
        sections.collect()
    }
}

/// How large the tile of an entry is: a built-in equation takes the
/// whole width, an entry Excel shows wide two tiles.
fn tile_size(which: Which, wide: u8) -> (f32, f32) {
    let across = COLUMNS as f32 * (TILE.0 + CELL_EXTRA) - 4. - CELL_EXTRA;
    match (which, wide) {
        (Which::BuiltIn, _) => (across, TILE.1),
        (_, 2) => (2. * TILE.0 + CELL_EXTRA, TILE.1),
        _ => TILE,
    }
}

/// A sign of the Symbols gallery, in the font of mathematics.
fn sign(text: &'static str) -> Div {
    let font = layout::math_font(FontBook::system());
    div()
        .flex()
        .items_center()
        .justify_center()
        .when_some(font, |d, font| d.font_family(font))
        .child(text)
}

/// The bytes between the marks of the equation written as its tree that
/// byte `at` of `text` is in.
fn zone_about(text: &str, at: usize) -> Option<Range<usize>> {
    let zones = edit::zones(text).into_iter();
    zones.into_iter().find(|z| z.start <= at && at <= z.end)
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;
    use zcel_core::math::linear::ZONE_START;
    use zcel_core::math::{Element, Run};
    use zcel_core::shape::ObjectKind;
    use zcel_core::{DrawingKind, math::Equation};

    use super::*;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| window.focus(&wb.focus, cx));
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The text of the only shape, and its equations.
    fn shape(wb: &Workbook) -> (String, Vec<Equation>) {
        let drawing = wb.state.drawings().next().unwrap();
        let DrawingKind::Shape(object) = &drawing.kind else {
            panic!("{:?}", drawing.kind);
        };
        let ObjectKind::Shape(shape) = &object.kind else {
            panic!("{:?}", object.kind);
        };
        let text = shape.text.as_ref().unwrap();
        let runs = text.paragraphs.iter().flat_map(|p| &p.runs);
        let equations = runs.filter_map(|r| r.math.as_deref().cloned()).collect();
        (text.plain(), equations)
    }

    #[gpui::test]
    fn an_equation_is_typed_in_a_text_box_made_for_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        // A text box is there, typed in, the caret in its empty equation.
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}{ZONE_END}"));
        assert!(equations[0].is_empty() && equations[0].display);
        assert!(wb.read_with(vcx, |wb, _| wb.typing_shape().is_some()));

        // What is typed is its linear form; a space builds up what is
        // before it: a name to its sign, and nothing else yet.
        vcx.simulate_input("x=");
        vcx.simulate_input("\\alpha");
        vcx.simulate_input(" ");
        vcx.simulate_input("/2");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/2{ZONE_END}"));
        let fractions = |equation: &Equation| {
            let all = equation.row.iter();
            all.filter(|e| matches!(e, Element::Fraction { .. }))
                .count()
        };
        assert_eq!(fractions(&equations[0]), 0);
        // The next space builds the fraction, in place: the shape holds
        // it built, and so does the text being typed, the caret after it.
        vcx.simulate_input(" ");
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [.., Element::Fraction { num, den, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert_eq!((num.len(), den.len()), (1, 1));
        vcx.simulate_input("+1");
        vcx.run_until_parked();
        let (typed, model) = wb.read_with(vcx, |wb, _| {
            let typing = wb.shape_tools.typing.as_ref().unwrap();
            let model = wb.state.shape_typed_text(typing.id).unwrap();
            (typing.text.text().to_owned(), model)
        });
        assert_eq!(typed, model);
        assert!(typed.starts_with(ZONE_TREE) && typed.ends_with(ZONE_END));
        let (text, _) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/2+1{ZONE_END}"));

        // The arrow keys go into the fraction: before the 1, before the
        // plus, then the end of the denominator, where a 3 is typed.
        vcx.simulate_keystrokes("left left left");
        vcx.simulate_input("3");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=α/23+1{ZONE_END}"));
        assert_eq!(fractions(&equations[0]), 1);
        // Backspace after the fraction selects it, and then takes it out.
        vcx.simulate_keystrokes("right backspace");
        vcx.run_until_parked();
        let (text, selected) = wb.read_with(vcx, |wb, _| {
            let typing = wb.shape_tools.typing.as_ref().unwrap();
            (shape(wb).0, typing.text.selection().is_some())
        });
        assert_eq!(text, format!("{ZONE_START}x=α/23+1{ZONE_END}"));
        assert!(selected);
        vcx.simulate_keystrokes("backspace");
        vcx.simulate_input("y");
        vcx.run_until_parked();
        let (text, _) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=y+1{ZONE_END}"));

        // Past the mark at its end, text goes on after it.
        vcx.simulate_keystrokes("right right right");
        vcx.simulate_input(" so");
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}x=y+1{ZONE_END} so"));
        assert!(!equations[0].display);

        // All of it is one step.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        vcx.dispatch_action(crate::workbook::Undo);
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!((text.as_str(), equations.len()), ("", 0));
    }

    #[gpui::test]
    fn an_equation_goes_where_text_is_typed_in_a_shape(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("right");
        vcx.simulate_input(" and ");
        vcx.run_until_parked();
        // In the shape being typed in, at the caret; not within another.
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("a^2");
        vcx.simulate_input(" ");
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let empty = format!("{ZONE_START}{ZONE_END}");
        assert_eq!(text, format!("{empty} and {ZONE_START}a^2{ZONE_END}"));
        assert_eq!(equations.len(), 2);
        assert!(matches!(equations[1].row[..], [Element::Script { .. }]));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.drawings().count()), 1);
        // A screen reader is told the text, the equations in linear form
        // and without the marks about them.
        let words = wb.read_with(vcx, |wb, _| {
            crate::workbook::drawings::shape_words(wb.state.drawings().next().unwrap())
        });
        assert_eq!(words.as_deref(), Some("and a^2"));
    }

    /// The text being typed in the shape, with its marks, and what is
    /// selected of it.
    fn typed(wb: &Workbook) -> (String, Option<std::ops::Range<usize>>) {
        let typing = wb.shape_tools.typing.as_ref().unwrap();
        (typing.text.text().to_owned(), typing.text.selection())
    }

    /// Selected with the pointer or the arrows up and down, a structure is
    /// selected whole: what is typed then leaves an equation behind.
    #[gpui::test]
    fn a_selection_by_pointer_or_line_holds_whole_structures(cx: &mut TestAppContext) {
        use gpui::{point, px};

        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("ab");
        vcx.simulate_input("/cd");
        vcx.simulate_input(" ");
        vcx.run_until_parked();
        let whole = wb.read_with(vcx, |wb, _| typed(wb).0);
        let range = zcel_core::math::edit::zones(&whole)[0].clone();
        let is_whole = |selected: Option<std::ops::Range<usize>>| {
            let Some(selected) = selected else {
                return true;
            };
            if selected.end <= range.start || range.end <= selected.start {
                return true;
            }
            if selected.start < range.start || range.end < selected.end {
                // Out of the equation, or into it: with its marks.
                return selected.start < range.start && range.end < selected.end;
            }
            let inside = &whole[range.clone()];
            let (from, to) = (selected.start - range.start, selected.end - range.start);
            zcel_core::math::edit::balanced(inside, from..to) == (from..to)
        };
        // Into the denominator, then up into the numerator, selecting.
        vcx.simulate_keystrokes("left left shift-up");
        vcx.run_until_parked();
        let (_, selected) = wb.read_with(vcx, |wb, _| typed(wb));
        assert!(
            selected.is_some() && is_whole(selected.clone()),
            "{selected:?}"
        );
        // From every place to every place under the pointer.
        let spots: Vec<_> = wb.read_with(vcx, |wb, _| {
            let id = wb.typing_shape().unwrap();
            let drawing = wb.state.book.drawing(wb.state.sheet(), id).unwrap();
            let rect = wb.state.drawing_rect(&drawing.anchor);
            let at = |n: usize| {
                (
                    rect.x + rect.w * (n % 12) as f32 / 12.,
                    rect.y + rect.h * (n / 12) as f32 / 6.,
                )
            };
            (0..72).map(at).collect()
        });
        for (n, clicks) in (0..72).map(|n| (n, 1 + n % 2)) {
            wb.update(vcx, |wb, cx| {
                let origin = wb.in_cells(point(px(0.), px(0.)));
                let at = |n: usize| {
                    let (x, y) = spots[n];
                    point(px(x - origin.0), px(y - origin.1))
                };
                wb.point_shape_text(at(n), clicks, false, cx);
                assert!(is_whole(typed(wb).1), "{n}");
                for to in (0..72).step_by(5) {
                    wb.point_shape_text(at(to), 1, true, cx);
                    let (_, selected) = typed(wb);
                    assert!(is_whole(selected.clone()), "{n} to {to}: {selected:?}");
                }
            });
        }
    }

    /// A text with the marks an equation is typed in with is no equation,
    /// and what no file can hold is not taken.
    #[gpui::test]
    fn marks_on_the_clipboard_are_not_taken(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("x");
        for text in [
            format!("{ZONE_END}a{ZONE_TREE}b\u{fdd0}"),
            "\u{fdd3}\u{1}c\u{ffff}".to_owned(),
        ] {
            vcx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
            vcx.dispatch_action(crate::workbook::Paste);
            vcx.run_until_parked();
        }
        let (text, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert_eq!(text, format!("{ZONE_START}xabc{ZONE_END}"));
        assert_eq!(equations.len(), 1);
    }

    /// What an input method composes replaces what it had put there
    /// before, in a shape selected, in an equation, and where a space
    /// builds up what it is composed after.
    #[gpui::test]
    fn an_input_method_composes_in_a_shape(cx: &mut TestAppContext) {
        use gpui::EntityInputHandler;

        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("x");
        vcx.run_until_parked();
        let compose = |vcx: &mut gpui::VisualTestContext, texts: &[&str], done: &str| {
            wb.update_in(vcx, |wb, window, cx| {
                for text in texts {
                    let end = text.encode_utf16().count();
                    let at = Some(end..end);
                    wb.replace_and_mark_text_in_range(None, text, at, window, cx);
                }
                wb.replace_text_in_range(None, done, window, cx);
            });
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| shape(wb).0)
        };
        let text = compose(vcx, &["n", "\u{306b}", "\u{306b}h"], "\u{65e5}");
        assert_eq!(text, format!("{ZONE_START}x\u{65e5}{ZONE_END}"));
        // With the shape selected and not yet typed in.
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.typing_shape().is_none()));
        let text = compose(vcx, &["n", "\u{306b}"], "\u{65e5}");
        assert_eq!(text, format!("{ZONE_START}x\u{65e5}{ZONE_END}\u{65e5}"));
        // A space builds the fraction: nothing is marked that is not there.
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("a/b");
        vcx.run_until_parked();
        compose(vcx, &[" "], "+");
        let (typed, model) = wb.read_with(vcx, |wb, _| {
            let id = wb.typing_shape().unwrap();
            (typed(wb).0, wb.state.shape_typed_text(id).unwrap())
        });
        assert_eq!(typed, model);
    }

    /// Enter, Tab and Escape in an equation, and undo and redo while it is
    /// typed: the shape holds what is typed, and an equation still.
    #[gpui::test]
    fn undo_and_the_other_keys_leave_what_the_shape_holds(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertEquation);
        vcx.simulate_input("a/b");
        vcx.simulate_input(" ");
        let check = |vcx: &mut gpui::VisualTestContext, what: &str| {
            vcx.run_until_parked();
            wb.read_with(vcx, |wb, _| {
                let Some(id) = wb.typing_shape() else {
                    return;
                };
                let typing = wb.shape_tools.typing.as_ref().unwrap();
                let model = wb.state.shape_typed_text(id).unwrap();
                let (text, at) = (typing.text.text(), typing.text.cursor());
                assert_eq!(text, model, "{what}");
                let mut there = typing.text.clone();
                zcel_core::math::edit::settle(&typing.text, &mut there);
                assert_eq!(there.cursor(), at, "{what}");
            })
        };
        for keys in [
            "left",
            "enter",
            "tab",
            "shift-tab",
            "ctrl-z",
            "ctrl-z",
            "ctrl-y",
            "ctrl-y",
            "home",
            "x",
            "ctrl-z",
            "end",
            "shift-home",
            "ctrl-x",
            "ctrl-z",
            "ctrl-a",
            "delete",
            "ctrl-z",
            "ctrl-y",
            "ctrl-z",
            "ctrl-left",
            "ctrl-shift-right",
            "ctrl-backspace",
            "up",
            "down",
        ] {
            vcx.simulate_keystrokes(keys);
            check(vcx, keys);
        }
    }

    #[gpui::test]
    fn the_equation_tab_puts_in_structures_and_symbols(cx: &mut TestAppContext) {
        use zcel_core::math::gallery;

        let (wb, vcx) = open(cx);
        // The tab is there while the caret is in an equation, and only
        // then.
        assert!(wb.read_with(vcx, |wb, _| wb.equation_facts().is_none()));
        vcx.dispatch_action(InsertEquation);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.equation_facts().is_some()));

        // A stacked fraction from the Fraction gallery: both its places
        // empty, the caret after it.
        assert_eq!(gallery::structures()[0].entries[0].name, "Stacked Fraction");
        vcx.dispatch_action(InsertEquationEntry {
            gallery: Some(0),
            entry: 0,
        });
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [Element::Fraction { num, den, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert!(num.is_empty() && den.is_empty());
        // A sign of the Symbols gallery goes where the caret is: into the
        // denominator, one key to the left.
        let greek = &gallery::symbols()[1];
        assert_eq!(
            (greek.name, greek.symbols[0].name),
            ("Greek Letters", "Alpha")
        );
        vcx.simulate_keystrokes("left");
        vcx.dispatch_action(InsertEquationSymbol { set: 1, symbol: 0 });
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [Element::Fraction { num, den, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert!(num.is_empty());
        assert_eq!(den, &[Element::Run(Run::new(greek.symbols[0].text))]);

        // What is selected goes into the first empty place of a structure
        // chosen: the fraction under a root.
        vcx.simulate_keystrokes("right shift-left");
        vcx.run_until_parked();
        let chosen = wb.read_with(vcx, |wb, _| {
            let typing = wb.shape_tools.typing.as_ref().unwrap();
            typing.text.selection().is_some() && wb.equation_facts().unwrap().selected
        });
        assert!(chosen);
        let radical = &gallery::structures()[2];
        assert_eq!(radical.entries[0].name, "Square Root");
        vcx.dispatch_action(InsertEquationEntry {
            gallery: Some(2),
            entry: 0,
        });
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [Element::Radical { body, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert!(matches!(body[..], [Element::Fraction { .. }]));

        // Linear writes it on one line, Professional builds it up again.
        vcx.dispatch_action(EquationLinear);
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        assert!(matches!(equations[0].row[..], [Element::Run(_)]));
        vcx.dispatch_action(EquationProfessional);
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let [Element::Radical { body, .. }] = &equations[0].row[..] else {
            panic!("{:?}", equations[0].row);
        };
        assert!(matches!(body[..], [Element::Fraction { .. }]));

        // Normal Text is for letters selected, and is on while they are
        // ordinary text.
        vcx.simulate_input("ab");
        vcx.simulate_keystrokes("shift-left");
        vcx.dispatch_action(EquationNormalText);
        vcx.run_until_parked();
        let (_, equations) = wb.read_with(vcx, |wb, _| shape(wb));
        let Some(Element::Run(last)) = equations[0].row.last() else {
            panic!("{:?}", equations[0].row);
        };
        assert_eq!((last.text.as_str(), last.style.normal), ("b", true));

        // A gallery opens over the text, which is typed in still when it
        // is closed.
        vcx.dispatch_action(EquationGallery {
            which: Which::Structures(0),
        });
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.equation.is_modal()));
        assert_eq!(wb.read_with(vcx, |wb, _| wb.equation.tiles.len()), 9);
        vcx.dispatch_action(Cancel);
        vcx.run_until_parked();
        let typed = wb.read_with(vcx, |wb, _| {
            !wb.equation.is_modal() && wb.typing_shape().is_some()
        });
        assert!(typed);
        vcx.dispatch_action(EquationGallery {
            which: Which::Symbols,
        });
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| wb.equation.is_modal()));
    }

    /// The KeyTips of the groups folded and what is large while there is
    /// room, as Excel has them.
    #[test]
    fn the_groups_have_excels_keytips_and_sizes() {
        use crate::ribbon::model::Part;

        let tab = crate::ribbon::content::TABS
            .iter()
            .find(|t| t.id == "equation")
            .unwrap();
        let of = |id: &str| tab.groups.iter().find(|g| g.id == id).unwrap();
        let tips = ["tools", "conversions", "structures"]
            .map(|name| of(&format!("equation.{name}")).keytip);
        assert_eq!(tips, ["ZT", "Z1", "ZU"]);
        let large = |id: &str, at: usize| {
            let columns = of(id).templates[at].0.iter();
            columns.filter(|c| matches!(c, Part::Large(_))).count()
        };
        assert_eq!(large("equation.tools", 0), 0);
        assert_eq!([0, 1].map(|at| large("equation.conversions", at)), [2, 2]);
        let structures = [0, 1, 2].map(|at| large("equation.structures", at));
        assert_eq!(structures, [11, 5, 2]);
    }

    #[test]
    fn every_gallery_of_the_tab_has_its_entries() {
        // Each control of Structures opens the gallery of its name.
        let tab = crate::ribbon::content::TABS
            .iter()
            .find(|t| t.id == "equation");
        let group = tab
            .unwrap()
            .groups
            .iter()
            .find(|g| g.id == "equation.structures");
        for (at, control) in group.unwrap().controls.iter().enumerate() {
            let action = gallery_of(control.id).unwrap();
            let open = action.as_any().downcast_ref::<EquationGallery>().unwrap();
            assert_eq!(open.which, Which::Structures(at));
            assert_eq!(gallery::structures()[at].name, control.label);
        }
        // Every entry is drawn: something is in its tile, within it.
        for at in 0..gallery::structures().len() {
            for (_, entries) in Workbook::equation_entries(Which::Structures(at)) {
                for entry in entries {
                    let size = tile_size(Which::Structures(at), entry.wide);
                    let marks = tile(entry.row(), 0, size);
                    assert!(!marks.is_empty(), "{}", entry.name);
                }
            }
        }
        assert_eq!(Workbook::equation_entries(Which::BuiltIn)[0].1.len(), 9);
    }
}
