//! What the SmartArt Design tab runs (`ribbon/content/smartart.rs`) and the
//! right-click menu does not: its galleries of layouts and of styles, with
//! a small diagram drawn in each, and the commands for one shape of the
//! selected diagram, which a click on that diagram selects. What is done to
//! a shape is the state's (`state/diagram_nodes.rs`).

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::accesskit::Role;
use gpui::{
    Action, AnyElement, Bounds, Context, Div, MenuItem, MouseDownEvent, Pixels, RenderImage,
    SharedString, Window, actions, canvas, div, point, prelude::*, px, size,
};
use zcel_core::diagram::{Entry, NodeEdit, Outline};
use zcel_core::shape::ShapeTheme;
use zcel_core::{Anchor, Book, Diagram, DrawingId, Theme};
use zcel_io::diagrams::{Design, OwnColors, OwnLayout, OwnStyle, new_diagram, with_design};
use zcel_io::{FontBook, raster};

use super::a11y_shell::{Access, Press, on_press};
use super::data_tools::DataDialog;
use super::diagrams::DesignSmartArt;
use super::document::Notice;
use super::shapes::image_of;
use super::theme::colors;
use super::{Cancel, Workbook, dialog, widgets};
use crate::ribbon::facts::{DiagramFacts, Facts};

actions!(
    zcel,
    [
        SmartArtLayouts,
        SmartArtStyles,
        AddSmartArtShape,
        AddSmartArtBullet
    ]
);

/// Does something to the selected shape of the selected diagram.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct EditSmartArtShape {
    pub edit: NodeEdit,
}

/// Add Shape's menu, in Excel's words. Above and below are for layouts of
/// who is under whom.
pub fn add_shape_menu(facts: &Facts) -> Vec<MenuItem> {
    let can = facts.diagram.as_ref();
    let item = |name: &'static str, edit| {
        let is_off = !can.is_some_and(|d| d.edits.contains(&edit));
        MenuItem::action(name, EditSmartArtShape { edit }).disabled(is_off)
    };
    vec![
        item("Add Shape After", NodeEdit::AddAfter),
        item("Add Shape Before", NodeEdit::AddBefore),
        item("Add Shape Above", NodeEdit::AddAbove),
        item("Add Shape Below", NodeEdit::AddBelow),
        super::ribbon_actions::missing_item("Add Assistant"),
    ]
}

/// Change Colors' menu: the sets of colours, the one in use ticked.
pub fn smartart_colors_menu(facts: &Facts) -> Vec<MenuItem> {
    let now = facts.diagram.as_ref().and_then(|d| d.design.colors);
    let item = |colors: OwnColors| {
        let design = Design::Colors(colors);
        let name = SharedString::from(colors.name());
        MenuItem::action(name, DesignSmartArt { design }).checked(now == Some(colors))
    };
    OwnColors::ALL.map(item).into()
}

/// Which gallery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Which {
    Layouts,
    Styles,
}

impl Which {
    fn title(self) -> &'static str {
        match self {
            Self::Layouts => "Change Layout",
            Self::Styles => "SmartArt Styles",
        }
    }

    /// What it offers: the name of each, and what choosing it does.
    fn choices(self) -> Vec<(&'static str, Design)> {
        match self {
            Self::Layouts => OwnLayout::ALL.map(|l| (l.name(), Design::Layout(l))).into(),
            Self::Styles => OwnStyle::ALL.map(|s| (s.name(), Design::Style(s))).into(),
        }
    }

    /// Whether a diagram of `facts` has `design`.
    fn is_in(facts: &DiagramFacts, design: Design) -> bool {
        match design {
            Design::Layout(l) => facts.design.layout == Some(l),
            Design::Style(s) => facts.design.style == Some(s),
            _ => false,
        }
    }
}

/// The samples are laid out this large, in pixels, and drawn small, lines
/// and all.
const LAID_OUT: (f32, f32) = (240., 160.);
const EMU: i64 = 9525;
/// How wide one is in the ribbon and in the gallery.
const IN_RIBBON: f32 = 64.;
const IN_GALLERY: f32 = 104.;
const COLUMNS: usize = 3;

/// What the samples are of.
#[derive(Debug, Clone, PartialEq)]
struct Subject {
    layout: OwnLayout,
    colors: OwnColors,
    theme: Theme,
    /// The fills and effects of the theme, by which the styles differ.
    shapes: ShapeTheme,
    /// Pixels of the window to each of the samples'.
    scale: f32,
}

/// A picture and where it goes in a sample's box.
type Image = (Arc<RenderImage>, [f64; 4]);

/// The samples of both galleries, as last drawn.
#[derive(Default)]
pub(super) struct SmartArtSamples {
    of: Option<Subject>,
    layouts: Vec<Option<Image>>,
    styles: Vec<Option<Image>>,
}

/// A small diagram without words in each layout and in each style.
fn draw(subject: &Subject) -> [Vec<Option<raster::Raster>>; 2] {
    let fonts = FontBook::system();
    let mut book = Book::new();
    book.set_theme(subject.theme.clone());
    book.set_shape_theme(subject.shapes.clone());
    let sheet = book.first_sheet();
    let one = |layout: OwnLayout, looks: &[Design]| {
        let levels: &[usize] = match layout {
            OwnLayout::Hierarchy => &[0, 1, 1],
            OwnLayout::Blocks => &[0; 5],
            OwnLayout::Cycle => &[0; 4],
            OwnLayout::Bars | OwnLayout::Steps => &[0; 3],
        };
        let entry = |level: &usize| Entry {
            level: *level,
            ..Entry::default()
        };
        let lines: Outline = levels.iter().map(entry).collect();
        let (w, h) = (LAID_OUT.0 as i64 * EMU, LAID_OUT.1 as i64 * EMU);
        let anchor = Anchor::Absolute {
            pos: (0, 0),
            size: (w, h),
        };
        let named = (String::new(), anchor);
        let mut drawing = new_diagram(&book, sheet, layout, &lines, named, fonts).ok()?;
        for look in looks {
            drawing = with_design(&book, sheet, &drawing, *look, fonts).ok()?;
        }
        let size = (f64::from(LAID_OUT.0), f64::from(LAID_OUT.1));
        let marks = book.drawing_marks(sheet, &drawing, size, fonts)?;
        raster::draw(&marks, f64::from(subject.scale), None, fonts)
    };
    let colors = Design::Colors(subject.colors);
    [
        OwnLayout::ALL.map(|l| one(l, &[])).into(),
        OwnStyle::ALL
            .map(|s| one(subject.layout, &[colors, Design::Style(s)]))
            .into(),
    ]
}

impl Workbook {
    pub(super) fn on_smartart_design_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &SmartArtLayouts, window, cx| {
            this.open_smartart_gallery(Which::Layouts, window, cx);
        }))
        .on_action(cx.listener(|this, _: &SmartArtStyles, window, cx| {
            this.open_smartart_gallery(Which::Styles, window, cx);
        }))
        .on_action(cx.listener(|this, _: &AddSmartArtShape, _, cx| {
            this.on_smartart(cx, |s| s.add_diagram_shape());
        }))
        .on_action(cx.listener(|this, _: &AddSmartArtBullet, _, cx| {
            this.on_smartart(cx, |s| s.add_diagram_bullet());
        }))
        .on_action(cx.listener(|this, action: &EditSmartArtShape, _, cx| {
            let edit = action.edit;
            this.on_smartart(cx, |s| s.edit_diagram_node(edit));
        }))
    }

    /// Runs what may fail on the selected diagram, and says why it did.
    pub(super) fn on_smartart(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut crate::state::GridState) -> Result<(), &'static str>,
    ) {
        let mut done = Ok(());
        self.apply(cx, |s| done = run(s));
        if let Err(why) = done {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    fn open_smartart_gallery(&mut self, which: Which, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.selected_diagram().is_some() {
            self.open_data_dialog(DataDialog::SmartArt(which), window, cx);
        }
    }

    /// Draws the samples anew when the selected diagram is in another
    /// layout or other colours, or the theme or the screen is another: only
    /// while they show.
    pub(super) fn sync_smartart_samples(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shows = self.ribbon.tab() == "smartart_design"
            || matches!(self.data_ui.dialog, Some(DataDialog::SmartArt(_)));
        let now = self
            .state
            .read_diagram()
            .filter(|_| shows)
            .map(|(_, _, read)| Subject {
                layout: read.design.layout.unwrap_or(OwnLayout::Blocks),
                colors: read.design.colors.unwrap_or(OwnColors::Accent(1)),
                theme: self.state.book.theme().clone(),
                shapes: self.state.book.shape_theme().clone(),
                scale: window.scale_factor() * IN_GALLERY / LAID_OUT.0,
            });
        if self.smartart_samples.of == now {
            return;
        }
        self.smartart_samples.of = now.clone();
        let Some(subject) = now else {
            self.drop_smartart_samples(window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let of = subject.clone();
            let drawing = cx.background_executor().spawn(async move { draw(&of) });
            let drawn = drawing.await;
            let _ = this.update_in(cx, |wb, window, cx| {
                // Another may have been asked for meanwhile.
                if wb.smartart_samples.of.as_ref() != Some(&subject) {
                    return;
                }
                wb.drop_smartart_samples(window, cx);
                let [layouts, styles] =
                    drawn.map(|all| all.into_iter().map(|r| r.map(image_of)).collect::<Vec<_>>());
                wb.smartart_samples.layouts = layouts;
                wb.smartart_samples.styles = styles;
                cx.notify();
            });
        })
        .detach();
    }

    fn drop_smartart_samples(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let samples = &mut self.smartart_samples;
        let all = samples.layouts.drain(..).chain(samples.styles.drain(..));
        for (image, _) in all.flatten() {
            cx.drop_image(image, Some(window));
        }
    }

    /// The `n`th sample of `which`, `width` wide, or an empty place until it
    /// is drawn.
    fn smartart_sample(&self, which: Which, n: usize, width: f32) -> Div {
        let samples = match which {
            Which::Layouts => &self.smartart_samples.layouts,
            Which::Styles => &self.smartart_samples.styles,
        };
        let by = width / LAID_OUT.0;
        let image = samples.get(n).cloned().flatten();
        let paint = image.map(|(image, rect)| {
            canvas(
                |_, _, _| {},
                move |frame: Bounds<Pixels>, (), window, _| {
                    let [x, y, w, h] = rect.map(|v| px(v as f32 * by));
                    let place = Bounds::new(frame.origin + point(x, y), size(w, h));
                    let none = gpui::Corners::default();
                    let _ = window.paint_image(place, place, none, image, 0, false);
                },
            )
            .size_full()
        });
        div()
            .flex_none()
            .w(px(width))
            .h(px(LAID_OUT.1 * by))
            .children(paint)
    }

    /// What the gallery `which` shows in the ribbon: the name of each
    /// choice, whether the diagram has it, its sample and what it does.
    pub(super) fn smartart_choices(&self, which: Which) -> Vec<(&'static str, bool, Div, Design)> {
        let Some(facts) = DiagramFacts::read(&self.state) else {
            return Vec::new();
        };
        let choices = which.choices().into_iter().enumerate();
        choices
            .map(|(n, (name, design))| {
                let sample = self.smartart_sample(which, n, IN_RIBBON);
                (name, Which::is_in(&facts, design), sample, design)
            })
            .collect()
    }

    pub(super) fn pick_smartart(&mut self, design: Design, cx: &mut Context<Self>) {
        self.on_smartart(cx, |s| s.design_diagram(design));
    }

    pub(super) fn render_smartart_gallery(
        &self,
        which: Which,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let facts = DiagramFacts::read(&self.state).unwrap_or_default();
        let row = COLUMNS as f32 * (IN_GALLERY + 14.);
        let title = which.title();
        let gallery = div()
            .id("smartart-gallery")
            .mt_2()
            .w(px(row + 8.))
            .child(widgets::gallery(title, || {
                let choices = which.choices().into_iter().enumerate();
                choices
                    .map(|(n, (name, design))| {
                        widgets::gallery_cell(
                            name,
                            Which::is_in(&facts, design),
                            COLUMNS,
                            self.smartart_sample(which, n, IN_GALLERY),
                            cx,
                            move |this, window, cx| {
                                this.pick_smartart(design, cx);
                                this.close_data_dialog(window, cx);
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            }));
        let top = self.bar_height() + 24.;
        let panel = dialog::panel(title, row + 40., top, window, cx)
            .child(gallery)
            .child(dialog::buttons([dialog::button(
                "Cancel",
                cx,
                Self::close_data_dialog,
            )]))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_data_dialog(window, cx);
            }));
        self.data_dialog_layer(panel, cx)
    }

    /// What lies over the diagram `diagram` while it alone is selected,
    /// `size` pixels large: where it is in the window for the clicks to
    /// come, a node for each shape that stands for a line, and a frame on
    /// the one selected.
    pub(super) fn diagram_shape_layer(
        &self,
        diagram: &Diagram,
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some((_, _, read)) = self.state.read_diagram() else {
            return Vec::new();
        };
        let kept = self.drawings.diagram_at.clone();
        let place = canvas(move |b, _, _| kept.set(b.origin), |_, (), _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full();
        let mut out = vec![place.into_any_element()];
        let selected = self.state.diagram_node();
        let selected = selected.and_then(|at| diagram.outline[at].id.clone());
        // A line has its frame on the shape it is for, or else on the one
        // it is written in.
        let lines = &read.shown.lines;
        let framed = selected.as_ref().and_then(|id| {
            let own = lines.iter().rposition(|l| l.first() == Some(id));
            own.or_else(|| lines.iter().rposition(|l| l.contains(id)))
        });
        let texts: HashMap<&str, &str> = diagram
            .outline
            .iter()
            .filter_map(|e| Some((e.id.as_deref()?, e.text.trim())))
            .collect();
        let places = self.diagram_places(diagram, size);
        for (n, ([x, y, w, h], line)) in places.into_iter().zip(lines).enumerate() {
            let Some(id) = line.first().cloned() else {
                continue;
            };
            let name = match texts.get(&*id) {
                Some(text) if !text.is_empty() => (*text).to_owned(),
                _ => "Empty shape".to_owned(),
            };
            let is = framed == Some(n);
            let press: Press = Rc::new(move |this, _, cx| {
                this.update(cx, |s| s.select_diagram_node(Some(&id)));
            });
            // Outside the shape, as its own colour can be much like it.
            let frame = is.then(|| {
                div()
                    .absolute()
                    .top(px(-3.))
                    .left(px(-3.))
                    .right(px(-3.))
                    .bottom(px(-3.))
                    .border_2()
                    .border_color(colors::grid_selection())
            });
            let node = Access::new(Role::GraphicsObject, name)
                .selected(is)
                .current(is)
                .apply(div().id(("diagram-shape", n)));
            out.push(
                on_press(node, cx, press)
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .children(frame)
                    .into_any_element(),
            );
        }
        out
    }

    /// Where the shapes of `diagram` are in its box of `size` pixels.
    fn diagram_places(&self, diagram: &Diagram, size: (f32, f32)) -> Vec<[f32; 4]> {
        let zoom = self.state.zoom();
        let own = (f64::from(size.0 / zoom), f64::from(size.1 / zoom));
        let places = diagram.object.places_in_box(own).into_iter();
        places.map(|p| p.map(|v| v as f32 * zoom)).collect()
    }

    /// A press on the drawing `id` at `event`: the first selects a diagram,
    /// one on the diagram selected the shape under it, or the whole again
    /// between them.
    pub(super) fn press_diagram(
        &mut self,
        id: DrawingId,
        was_selected: bool,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some((_, diagram, read)) = self.state.read_diagram().filter(|(on, ..)| *on == id)
        else {
            return;
        };
        let picks = was_selected && !event.modifiers.shift && !event.modifiers.control;
        let hit = picks.then(|| {
            let drawing = self.state.book.drawing(self.state.sheet(), id)?;
            let rect = self.state.drawing_rect(&drawing.anchor);
            let corner = self.drawings.diagram_at.get();
            let (x, y) = (
                f32::from(event.position.x - corner.x),
                f32::from(event.position.y - corner.y),
            );
            let places = self.diagram_places(&diagram, (rect.w, rect.h));
            let on = |p: &[f32; 4]| {
                (p[0]..=p[0] + p[2]).contains(&x) && (p[1]..=p[1] + p[3]).contains(&y)
            };
            // The last drawn is in front.
            let mut all = places.iter().zip(&read.shown.lines).rev();
            all.find_map(|(p, l)| on(p).then(|| l.first().cloned()).flatten())
        });
        let hit = hit.flatten();
        self.update(cx, |s| s.select_diagram_node(hit.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

    use super::*;
    use crate::state::typed_lines;
    use crate::workbook::a11y_shell::seen;

    /// A window on a sheet with a diagram, which is selected.
    fn open<'a>(
        cx: &'a mut TestAppContext,
        layout: OwnLayout,
        lines: &str,
    ) -> (Entity<Workbook>, &'a mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(gpui::size(px(1900.), px(1000.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_diagram(layout, lines).unwrap());
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn lines(wb: &Entity<Workbook>, cx: &mut VisualTestContext) -> String {
        wb.read_with(cx, |wb, _| {
            let (_, diagram) = wb.state.selected_diagram().expect("a diagram");
            typed_lines(&diagram.outline).replace('\n', " ")
        })
    }

    #[track_caller]
    fn find(role: Role, name: &str) -> Access {
        let frame = seen::last_frame();
        let found = frame.iter().find(|a| a.role == role && a.label == name);
        found.unwrap_or_else(|| panic!("no {name}")).clone()
    }

    /// Where the middle of the shape for the line that says `text` is.
    fn middle(
        wb: &Entity<Workbook>,
        vcx: &mut VisualTestContext,
        text: &str,
    ) -> gpui::Point<Pixels> {
        wb.read_with(vcx, |wb, _| {
            let (id, diagram, read) = wb.state.read_diagram().unwrap();
            let line = diagram.outline.iter().find(|e| e.text == text).unwrap();
            let own = |l: &Vec<String>| l.first() == line.id.as_ref();
            let n = read.shown.lines.iter().position(own).unwrap();
            let drawing = wb.state.book.drawing(wb.state.sheet(), id).unwrap();
            let rect = wb.state.drawing_rect(&drawing.anchor);
            let [x, y, w, h] = wb.diagram_places(&diagram, (rect.w, rect.h))[n];
            let corner = wb.drawings.diagram_at.get();
            point(corner.x + px(x + w / 2.), corner.y + px(y + h / 2.))
        })
    }

    fn click(vcx: &mut VisualTestContext, at: gpui::Point<Pixels>) {
        vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn an_inserted_diagram_brings_its_tab_with_galleries_that_choose(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, OwnLayout::Steps, "One\nTwo");
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.ribbon.tab(), "smartart_design");
            let samples = &wb.smartart_samples;
            assert_eq!((samples.layouts.len(), samples.styles.len()), (5, 4));
            let all = samples.layouts.iter().chain(&samples.styles);
            assert!(all.into_iter().all(Option::is_some), "each is drawn");
        });
        assert_eq!(find(Role::ListBoxOption, "Process").selected, Some(true));
        assert_eq!(find(Role::ListBoxOption, "Plain").selected, Some(true));
        // The whole gallery, and a choice of it.
        vcx.dispatch_action(SmartArtLayouts);
        vcx.run_until_parked();
        find(Role::Dialog, "Change Layout");
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_smartart(Design::Layout(OwnLayout::Cycle), cx);
            wb.close_data_dialog(window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(find(Role::ListBoxOption, "Cycle").selected, Some(true));
        assert_eq!(lines(&wb, vcx), "One Two");
        // Without a diagram there is no gallery, and nothing is kept.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select_drawing(None)));
        vcx.dispatch_action(SmartArtStyles);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert_eq!(wb.ribbon.tab(), "home");
            assert!(wb.smartart_samples.styles.is_empty());
        });
    }

    /// The styles differ by the fills and effects of the book's theme.
    #[test]
    fn the_samples_of_the_styles_differ() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = dir.join("../zcel_io/tests/fixtures/excel-oracle/smartart.xlsx");
        let book = zcel_io::load(&file).unwrap().book;
        let subject = Subject {
            layout: OwnLayout::Blocks,
            colors: OwnColors::Accent(1),
            theme: book.theme().clone(),
            shapes: book.shape_theme().clone(),
            scale: 0.5,
        };
        let [_, styles] = draw(&subject);
        let pixels: Vec<_> = styles.into_iter().map(|s| s.unwrap().rgba).collect();
        for (n, one) in pixels.iter().enumerate() {
            assert!(!pixels[..n].contains(one), "{n}");
        }
    }

    #[gpui::test]
    fn a_click_in_the_diagram_selects_a_shape_for_the_commands(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, OwnLayout::Blocks, "One\nTwo\nThree");
        let at = middle(&wb, vcx, "Two");
        click(vcx, at);
        assert_eq!(find(Role::GraphicsObject, "Two").selected, Some(true));
        assert_eq!(find(Role::GraphicsObject, "One").selected, Some(false));
        vcx.dispatch_action(EditSmartArtShape {
            edit: NodeEdit::MoveUp,
        });
        vcx.run_until_parked();
        assert_eq!(lines(&wb, vcx), "Two One Three");
        vcx.dispatch_action(AddSmartArtBullet);
        vcx.run_until_parked();
        assert_eq!(lines(&wb, vcx), "Two      One Three");
        vcx.simulate_keystrokes("delete");
        assert_eq!(lines(&wb, vcx), "Two One Three");
        vcx.dispatch_action(AddSmartArtShape);
        vcx.run_until_parked();
        find(Role::GraphicsObject, "Empty shape");
        // The first press on a diagram selects it whole, shapes and all.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select_drawing(None)));
        vcx.run_until_parked();
        click(vcx, at);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.selected_diagram().is_some());
            assert_eq!(wb.state.diagram_node(), None);
        });
    }

    #[gpui::test]
    fn the_commands_are_on_where_excels_are(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx, OwnLayout::Blocks, "One\nTwo\nThree");
        let on = |vcx: &mut VisualTestContext| -> Vec<&'static str> {
            wb.read_with(vcx, |wb, _| {
                let facts = Facts::read(&wb.state);
                let tab = crate::ribbon::content::tab("smartart_design").unwrap();
                let all = tab.groups.iter().flat_map(|g| g.controls);
                let on = all.filter(|c| c.state_in(&facts).enabled);
                on.map(|c| c.name()).collect()
            })
        };
        let whole = [
            "add_shape",
            "text_pane",
            "right_to_left",
            "change_layout",
            "change_colors",
            "quick_styles",
            "reset_graphic",
        ];
        assert_eq!(on(vcx), whole);
        let menu = |vcx: &mut VisualTestContext| -> Vec<bool> {
            wb.read_with(vcx, |wb, _| {
                let items = add_shape_menu(&Facts::read(&wb.state));
                let on = |item| {
                    matches!(
                        item,
                        MenuItem::Action {
                            disabled: false,
                            ..
                        }
                    )
                };
                items.into_iter().map(on).collect()
            })
        };
        assert_eq!(menu(vcx), [false; 5]);
        vcx.simulate_keystrokes("enter");
        let first = on(vcx);
        let more: Vec<_> = first.iter().filter(|c| !whole.contains(c)).collect();
        assert_eq!(more, [&"add_bullet", &"move_after"]);
        assert_eq!(menu(vcx), [true, true, false, false, false]);
        vcx.simulate_keystrokes("right");
        let second = on(vcx);
        let more: Vec<_> = second.iter().filter(|c| !whole.contains(c)).collect();
        assert_eq!(
            more,
            [&"add_bullet", &"demote", &"move_before", &"move_after"]
        );
        // One that is now written in the shape before it can come out again,
        // and another shape goes beside the one it is in.
        vcx.dispatch_action(EditSmartArtShape {
            edit: NodeEdit::Demote,
        });
        let line = on(vcx);
        assert!(line.contains(&"promote") && line.contains(&"add_shape"));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.design_diagram(Design::Layout(OwnLayout::Hierarchy))
                    .unwrap();
            });
        });
        assert_eq!(menu(vcx), [true, true, true, true, false]);
        assert!(!on(vcx).contains(&"add_bullet"));
    }
}
