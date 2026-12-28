//! SmartArt: the dialog that inserts a diagram, with zcel's layouts at the
//! left, the text pane beside them and what the two make at the right; and
//! the text pane alone, for a diagram that is there. A line of the text is
//! a shape or a line in one, set in as deep as its level. What is typed is
//! put on the sheet on OK, in one step (`state/diagrams.rs`).

use std::cell::RefCell;
use std::sync::Arc;

use gpui::{
    Action, AnyElement, Bounds, Context, Div, KeyBinding, Menu, MenuItem, Pixels, RenderImage,
    SharedString, Stateful, Window, actions, canvas, div, point, prelude::*, px, size,
};
use zcel_core::{Diagram, DrawingId, TextBuffer};
use zcel_io::diagrams::{Design, OwnColors, OwnLayout, OwnStyle, design_of};
use zcel_io::{FontBook, raster};

use super::dialog_field::{column, error_line, row};
use super::document::Notice;
use super::forms::Form;
use super::shapes::image_of;
use super::{Cancel, Confirm, Workbook, colors, dialog, widgets};
use crate::state::{LEVEL, typed_lines};

actions!(
    zcel,
    [InsertSmartArt, EditSmartArt, DemoteLine, PromoteLine]
);

/// Gives the selected diagram a design.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct DesignSmartArt {
    pub design: Design,
}

/// What the menu of the diagram `on` has besides its text.
pub(super) fn design_menu(on: &Diagram) -> [MenuItem; 4] {
    let now = design_of(on);
    let item = |name: String, design, checked| {
        MenuItem::action(SharedString::from(name), DesignSmartArt { design }).checked(checked)
    };
    let menu = |name: &'static str, items| {
        MenuItem::submenu(Menu {
            disabled: false,
            name: name.into(),
            items,
        })
    };
    let colors = OwnColors::ALL.map(|c| item(c.name(), Design::Colors(c), now.colors == Some(c)));
    let styles = OwnStyle::ALL.map(|s| {
        let checked = now.style == Some(s);
        item(s.name().to_owned(), Design::Style(s), checked)
    });
    let layouts = OwnLayout::ALL.map(|l| {
        let checked = now.layout == Some(l);
        item(l.name().to_owned(), Design::Layout(l), checked)
    });
    let is_back = now.right_to_left;
    let way = if is_back {
        "Left to Right"
    } else {
        "Right to Left"
    };
    [
        menu("Change Layout", layouts.into()),
        menu("Change Colors", colors.into()),
        menu("SmartArt Styles", styles.into()),
        item(way.to_owned(), Design::RightToLeft(!is_back), false),
    ]
}

const LIST_W: f32 = 150.;
const TEXT_W: f32 = 240.;
const BODY_H: f32 = 260.;
/// What a diagram is shown in, in its proportions.
const PREVIEW: (f32, f32) = (330., 198.);
const ROW_IDS: usize = 1200;
/// What a new diagram says until something is typed over it.
const SAMPLE: &str = "First\nSecond\nThird";
const HELP: &str = "Press Enter for a new line, and Alt+Shift+Right or Left to change its level.";

/// What is said of a diagram whose shapes stay where they are.
const LOOSE: &str = "zcel does not follow this layout closely. Where only words change, the shapes and \
     the size of the text stay as they are until Excel opens the workbook.";

/// Where its own keys go before those of text.
const KEYS: &str = "SmartArtText";

pub(super) fn key_bindings() -> [KeyBinding; 2] {
    [
        KeyBinding::new("alt-shift-right", DemoteLine, Some(KEYS)),
        KeyBinding::new("alt-shift-left", PromoteLine, Some(KEYS)),
    ]
}

/// What the picture is of: the layout of a new diagram, or the diagram
/// there is, and the lines.
type Subject = (Option<OwnLayout>, String);
type Image = (Arc<RenderImage>, [f64; 4]);

#[derive(Default)]
struct Preview {
    /// What is being drawn, or is.
    of: Option<Subject>,
    /// The picture, or why there is none.
    drawn: Option<Result<Image, &'static str>>,
}

pub(super) struct DiagramDialog {
    /// The diagram whose lines these are; none for a new one.
    on: Option<DrawingId>,
    layout: OwnLayout,
    lines: TextBuffer,
    /// Whether typing goes to the lines, and not the list.
    in_lines: bool,
    /// Whether zcel cannot lay it out.
    is_loose: bool,
    error: Option<&'static str>,
    preview: RefCell<Preview>,
}

impl DiagramDialog {
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.in_lines.then_some(&mut self.lines)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.in_lines.then_some(&self.lines)
    }

    pub(super) fn in_lines(&self) -> bool {
        self.in_lines
    }

    /// What Enter puts in the lines: a new one as deep as this.
    pub(super) fn line_break(&self) -> String {
        let text = self.lines.text();
        let line = &text[self.lines.line_start(self.lines.cursor())..self.lines.cursor()];
        let set_in = line.len() - line.trim_start_matches([' ', '\t']).len();
        format!("\n{}", &line[..set_in])
    }

    fn subject(&self) -> Subject {
        let layout = self.on.is_none().then_some(self.layout);
        (layout, self.lines.text().to_owned())
    }

    /// Sets the lines the selection is on one level lower or higher.
    fn set_level(&mut self, lower: bool) {
        let cursor = self.lines.cursor();
        let on = self.lines.selection().unwrap_or(cursor..cursor);
        let mut start = self.lines.line_start(on.start);
        let (mut from, mut to) = (on.start, on.end);
        loop {
            let line = &self.lines.text()[start..self.lines.line_end(start)];
            let len = line.len();
            if lower {
                self.lines.replace(start..start, LEVEL);
                from += if start <= on.start { LEVEL.len() } else { 0 };
                to += LEVEL.len();
            } else {
                let spaces = line.chars().take_while(|c| *c == ' ').count();
                let less = match line.starts_with('\t') {
                    true => 1,
                    false => spaces.min(LEVEL.len()),
                };
                self.lines.replace(start..start + less, "");
                if start <= on.start {
                    from = from.saturating_sub(less).max(start);
                }
                to = to.saturating_sub(less).max(start);
            }
            let end = self.lines.line_end(start);
            debug_assert!(end + LEVEL.len() >= start + len);
            if end >= to || end >= self.lines.text().len() {
                break;
            }
            start = end + 1;
        }
        self.lines.select(from..to.max(from));
        self.in_lines = true;
    }
}

impl Workbook {
    pub(super) fn on_diagram_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertSmartArt, window, cx| {
            if this.state.is_grouped() {
                this.notice = Some(Notice::error(super::sheet_group::NOT_IN_GROUP));
                cx.notify();
                return;
            }
            this.open_form(diagram_form(None, SAMPLE.to_owned()), window, cx);
            this.edit_diagram_dialog(cx, |d| d.lines.select_all());
        }))
        .on_action(cx.listener(|this, action: &DesignSmartArt, _, cx| {
            let mut done = Ok(());
            this.apply(cx, |s| done = s.design_diagram(action.design));
            if let Err(why) = done {
                this.notice = Some(Notice::error(why));
                cx.notify();
            }
        }))
        .on_action(cx.listener(|this, _: &EditSmartArt, window, cx| {
            if let Some((id, _)) = this.state.selected_diagram() {
                this.edit_smartart(id, window, cx);
            } else {
                cx.propagate();
            }
        }))
    }

    /// Opens the lines of the diagram `id`. Says whether it is one.
    pub(super) fn edit_smartart(
        &mut self,
        id: DrawingId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((_, diagram)) = self.state.selected_diagram().filter(|(on, _)| *on == id) else {
            return false;
        };
        // One that is locked says so before anything is typed.
        let mut may = true;
        self.apply(cx, |s| may = s.may_change_drawings());
        if may {
            let form = diagram_form(Some(id), typed_lines(&diagram.outline));
            self.open_form(form, window, cx);
            let is_loose = !self.state.follows_diagram(id);
            self.edit_diagram_dialog(cx, |d| d.is_loose = is_loose);
        }
        true
    }

    fn edit_diagram_dialog(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut DiagramDialog)) {
        if let Some(Form::Diagram(d)) = &mut self.forms.dialog {
            d.error = None;
            f(d);
            cx.notify();
        }
    }

    /// OK: the diagram as it is shown, on the sheet. One that cannot be
    /// made leaves the dialog open and says why.
    fn apply_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::Diagram(d)) = &self.forms.dialog else {
            return;
        };
        let (on, layout, typed) = (d.on, d.layout, d.lines.text().to_owned());
        let mut done = Ok(());
        self.apply(cx, |s| {
            done = match on {
                Some(id) => s.retype_diagram(id, &typed),
                None => s.insert_diagram(layout, &typed),
            };
        });
        match done {
            Ok(()) => self.close_form(window, cx),
            Err(why) => {
                if let Some(Form::Diagram(d)) = &mut self.forms.dialog {
                    d.error = Some(why);
                }
                cx.notify();
            }
        }
    }

    /// Starts to draw what `d` makes now, unless that is drawn.
    fn draw_diagram(&self, d: &DiagramDialog, window: &Window, cx: &mut Context<Self>) {
        let subject = d.subject();
        let mut preview = d.preview.borrow_mut();
        if preview.of.as_ref() == Some(&subject) {
            return;
        }
        preview.of = Some(subject.clone());
        let on = d.on;
        let scale = window.scale_factor();
        cx.spawn_in(window, async move |this, cx| {
            let fonts = cx.background_executor().spawn(async {
                FontBook::system();
            });
            fonts.await;
            // More may have been typed meanwhile, which has a task of its
            // own.
            let is_current = |wb: &Self| match &wb.forms.dialog {
                Some(Form::Diagram(d)) => d.preview.borrow().of.as_ref() == Some(&subject),
                _ => false,
            };
            let (layout, typed) = (subject.0, subject.1.as_str());
            let marks = this.update(cx, |wb, _| {
                if !is_current(wb) {
                    return None;
                }
                let (s, large) = (&wb.state, |v: f32| f64::from(v));
                let made = match (layout, on) {
                    (Some(layout), _) => s.new_diagram(layout, typed),
                    (None, Some(id)) => s.retyped_diagram(id, typed),
                    (None, None) => return None,
                };
                Some(made.map(|drawing| {
                    let rect = s.anchor_rect(&drawing.anchor);
                    let own = (rect.w / s.zoom(), rect.h / s.zoom());
                    let by = (PREVIEW.0 / own.0).min(PREVIEW.1 / own.1);
                    let size = (large(own.0), large(own.1));
                    let fonts = FontBook::system();
                    let marks = s.book.drawing_marks(s.sheet(), &drawing, size, fonts);
                    (marks.unwrap_or_default(), by)
                }))
            });
            let Ok(Some(made)) = marks else {
                return;
            };
            let drawn = match made {
                Ok((marks, by)) => {
                    let pixels = f64::from(by * scale);
                    let draw = cx.background_executor().spawn(async move {
                        raster::draw(&marks, pixels, None, FontBook::system())
                    });
                    let Some(raster) = draw.await else {
                        return;
                    };
                    let (image, rect) = image_of(raster);
                    Ok((image, rect.map(|v| v * f64::from(by))))
                }
                Err(why) => Err(why),
            };
            let _ = this.update_in(cx, |wb, window, cx| {
                let current = is_current(wb);
                let Some(Form::Diagram(d)) = &wb.forms.dialog else {
                    return;
                };
                if current {
                    let old = d.preview.borrow_mut().drawn.replace(drawn);
                    if let Some(Ok((image, _))) = old {
                        cx.drop_image(image, Some(window));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn diagram_panel(
        &self,
        d: &DiagramDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.draw_diagram(d, window, cx);
        let is_new = d.on.is_none();
        let list = is_new.then(|| {
            // Before its rows, which its key then goes to.
            let label = dialog::label("&Layout:");
            let rows: Vec<_> = OwnLayout::ALL
                .into_iter()
                .enumerate()
                .map(|(n, layout)| {
                    let picked = d.layout == layout;
                    let current = picked && !d.in_lines;
                    let name = SharedString::from(layout.name());
                    widgets::row(
                        ROW_IDS + n,
                        name,
                        picked,
                        current,
                        cx,
                        move |this, _, cx| {
                            this.edit_diagram_dialog(cx, |d| {
                                d.layout = layout;
                                d.in_lines = false;
                            });
                        },
                    )
                })
                .collect();
            column().gap_1().child(label).child(
                widgets::list_box("Layout", BODY_H)
                    .w(px(LIST_W))
                    .children(rows),
            )
        });
        let lines_label = dialog::label("&Text:");
        let lines = self
            .form_lines(
                "Text",
                &d.lines,
                d.in_lines,
                BODY_H,
                window,
                cx,
                |this, _, cx| this.edit_diagram_dialog(cx, |d| d.in_lines = true),
            )
            .w(px(TEXT_W));
        let level = |name: &'static str, lower: bool, cx: &mut Context<Self>| {
            dialog::button(name, cx, move |this, _, cx| {
                this.dialog_keys.enter_field();
                this.edit_diagram_dialog(cx, |d| d.set_level(lower));
            })
        };
        let levels = row()
            .gap_2()
            .child(level("&Promote", false, cx))
            .child(level("&Demote", true, cx));
        let preview = d.preview.borrow();
        let failed = match &preview.drawn {
            Some(Err(why)) => Some(*why),
            _ => None,
        };
        let title = if is_new {
            "Choose a SmartArt Graphic"
        } else {
            "SmartArt Text"
        };
        let about = is_new.then(|| div().w(px(PREVIEW.0)).child(d.layout.about()));
        let width = TEXT_W + PREVIEW.0 + 56. + if is_new { LIST_W + 12. } else { 0. };
        self.form_panel(title, width, window, cx)
            .key_context("FormDialog SmartArtText")
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .children(list)
                    .child(
                        column()
                            .gap_1()
                            .child(lines_label)
                            .child(lines)
                            .child(levels),
                    )
                    .child(
                        column()
                            .gap_2()
                            .mt_6()
                            .child(picture(preview.drawn.as_ref()))
                            .children(about),
                    ),
            )
            .child(div().mt_1().child(HELP))
            .children(d.is_loose.then(|| div().mt_1().child(LOOSE)))
            .children(error_line(d.error.or(failed)))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_diagram),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &DemoteLine, _, cx| {
                this.edit_diagram_dialog(cx, |d| d.set_level(true));
            }))
            .on_action(cx.listener(|this, _: &PromoteLine, _, cx| {
                this.edit_diagram_dialog(cx, |d| d.set_level(false));
            }))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| this.apply_diagram(window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

fn diagram_form(on: Option<DrawingId>, lines: String) -> Form {
    Form::Diagram(Box::new(DiagramDialog {
        on,
        layout: OwnLayout::Blocks,
        lines: TextBuffer::new(lines),
        in_lines: true,
        is_loose: false,
        error: None,
        preview: RefCell::default(),
    }))
}

/// The box with the picture of the diagram. The lines say what it shows.
fn picture(drawn: Option<&Result<Image, &'static str>>) -> AnyElement {
    let frame = div()
        .w(px(PREVIEW.0))
        .h(px(PREVIEW.1))
        .overflow_hidden()
        .bg(colors::cell_bg())
        .border_1()
        .border_color(colors::stroke1());
    let Some(Ok((image, rect))) = drawn else {
        return frame.into_any_element();
    };
    let (image, rect) = (image.clone(), rect.map(|v| v as f32));
    let paint = canvas(
        |_, _, _| {},
        move |frame: Bounds<Pixels>, (), window, _| {
            let place = Bounds::new(
                frame.origin + point(px(rect[0]), px(rect[1])),
                size(px(rect[2]), px(rect[3])),
            );
            let _ = window.paint_image(place, place, gpui::Corners::default(), image, 0, false);
        },
    );
    frame.child(paint.size_full()).into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::Book;

    use super::*;
    use crate::workbook::a11y_shell::{Access, seen};

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (wb, vcx)
    }

    #[track_caller]
    fn find(role: Role, name: &str) -> Access {
        let frame = seen::last_frame();
        let found = frame.iter().find(|a| a.role == role && a.label == name);
        found.unwrap_or_else(|| panic!("no {name}")).clone()
    }

    fn lines(wb: &Entity<Workbook>, cx: &mut VisualTestContext) -> String {
        wb.read_with(cx, |wb, _| {
            let (_, diagram) = wb.state.selected_diagram().expect("a diagram");
            typed_lines(&diagram.outline)
        })
    }

    #[gpui::test]
    fn a_diagram_is_chosen_typed_and_typed_again(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(InsertSmartArt);
        vcx.run_until_parked();
        find(Role::Dialog, "Choose a SmartArt Graphic");
        assert_eq!(find(Role::ListBoxOption, "Block List").selected, Some(true));
        // The sample is selected, and typed over; Enter goes on as deep.
        vcx.simulate_input("Plan");
        vcx.simulate_keystrokes("enter alt-shift-right");
        vcx.simulate_input("Ask");
        vcx.simulate_keystrokes("enter");
        vcx.simulate_input("Listen");
        vcx.simulate_keystrokes("enter alt-shift-left");
        vcx.simulate_input("Build");
        vcx.simulate_keystrokes("alt-l down down");
        vcx.run_until_parked();
        assert_eq!(find(Role::ListBoxOption, "Process").selected, Some(true));
        wb.update_in(vcx, |wb, window, cx| wb.apply_diagram(window, cx));
        vcx.run_until_parked();
        assert_eq!(lines(&wb, vcx), "Plan\n    Ask\n    Listen\nBuild");
        wb.read_with(vcx, |wb, _| {
            let (_, diagram) = wb.state.selected_diagram().unwrap();
            let zcel_core::shape::ObjectKind::Group { members, .. } = &diagram.object.kind else {
                panic!("no shapes");
            };
            // Two steps and the arrow between them.
            assert_eq!(members.len(), 3);
        });

        // F2 goes back in its text, and Cancel leaves that as it was.
        vcx.simulate_keystrokes("f2");
        vcx.run_until_parked();
        find(Role::Dialog, "SmartArt Text");
        wb.update(vcx, |wb, cx| {
            wb.edit_diagram_dialog(cx, |d| d.lines = TextBuffer::new("Else"));
        });
        vcx.simulate_keystrokes("escape");
        assert_eq!(lines(&wb, vcx), "Plan\n    Ask\n    Listen\nBuild");
        vcx.simulate_keystrokes("f2");
        wb.update(vcx, |wb, cx| {
            wb.edit_diagram_dialog(cx, |d| d.lines = TextBuffer::new("Plan\nShip"));
        });
        wb.update_in(vcx, |wb, window, cx| wb.apply_diagram(window, cx));
        assert_eq!(lines(&wb, vcx), "Plan\nShip");
        // It was one step.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.undo();
            });
        });
        let (id, count) = wb.read_with(vcx, |wb, _| {
            let mut all = wb.state.drawings();
            (all.next().unwrap().id, wb.state.drawings().count())
        });
        assert_eq!(count, 1);
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select_drawing(Some(id))));
        assert_eq!(lines(&wb, vcx), "Plan\n    Ask\n    Listen\nBuild");
    }

    #[gpui::test]
    fn the_menu_of_a_diagram_changes_its_design(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.insert_diagram(OwnLayout::Steps, "A\nB").unwrap());
        });
        let diagram = |vcx: &mut VisualTestContext| {
            wb.read_with(vcx, |wb, _| wb.state.selected_diagram().unwrap().1)
        };
        let names = |on: &Diagram| {
            let name = |item: MenuItem| match item {
                MenuItem::Action { name, .. } => name.to_string(),
                MenuItem::Submenu(menu) => format!("{} {}", menu.name, menu.items.len()),
                _ => String::new(),
            };
            design_menu(on).map(name)
        };
        let usual = [
            "Change Layout 5",
            "Change Colors 14",
            "SmartArt Styles 4",
            "Right to Left",
        ];
        assert_eq!(names(&diagram(vcx)), usual);
        let was = diagram(vcx);
        vcx.dispatch_action(DesignSmartArt {
            design: Design::RightToLeft(true),
        });
        vcx.run_until_parked();
        let now = diagram(vcx);
        assert_ne!(was, now);
        assert_eq!(names(&now)[3], "Left to Right");
    }

    #[test]
    fn the_lines_selected_go_a_level_lower_and_back() {
        let Form::Diagram(mut d) = diagram_form(None, "One\nTwo\n\tThree".to_owned()) else {
            unreachable!()
        };
        d.lines.select_all();
        d.set_level(true);
        assert_eq!(d.lines.text(), "    One\n    Two\n    \tThree");
        d.set_level(false);
        d.set_level(false);
        assert_eq!(d.lines.text(), "One\nTwo\nThree");
        d.set_level(false);
        assert_eq!(d.lines.text(), "One\nTwo\nThree");
        d.lines.move_to(4, false);
        d.set_level(true);
        assert_eq!(d.lines.text(), "One\n    Two\nThree");
        assert_eq!(d.lines.cursor(), 8);
        assert_eq!(d.line_break(), "\n    ");
    }
}
