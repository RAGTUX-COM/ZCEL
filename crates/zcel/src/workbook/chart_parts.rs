//! The parts of the selected chart in the window: a click on the chart
//! that is selected picks the part under it (a series, and at the next
//! click the point), the part is marked as Excel marks it, with a box and
//! round handles on a title, an axis, the legend or a label and with
//! handles on the bars, points or lines of the others, and every part is
//! a node a screen reader finds by the name Excel's Chart Elements box
//! gives it. Which part is selected is the state's
//! (`state/chart_parts.rs`).

use std::rc::Rc;
use zcel_core::chart::Face;

use gpui::accesskit::Role;
use gpui::{
    Action, AnyElement, Context, Div, MenuItem, MouseDownEvent, Window, actions, canvas, div,
    prelude::*, px,
};
use zcel_core::DrawingId;
use zcel_core::chart::{Chart, Part, Parts};

use super::Workbook;
use super::a11y_shell::{Access, Press, on_press};
use super::drawings::chart_line;
use super::theme::colors;
use crate::ribbon::facts::ChartFacts;

/// Selects the `n`th part the Chart Elements box lists.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SelectChartPart {
    pub n: usize,
}

actions!(zcel, [ResetChartPart]);

/// The list of the Chart Elements box for a chart of `facts`: its parts
/// by name, the one selected ticked.
pub fn part_menu(facts: Option<&ChartFacts>) -> Vec<MenuItem> {
    // With no chart to list them of, the part every chart has.
    let Some(facts) = facts.filter(|f| !f.parts.is_empty()) else {
        return vec![MenuItem::action("Chart Area", SelectChartPart { n: 0 })];
    };
    let names = facts.parts.iter().enumerate();
    names
        .map(|(n, name)| {
            MenuItem::action(name.clone(), SelectChartPart { n }).checked(facts.part == Some(n))
        })
        .collect()
}

/// How wide the round handles on a selected part are, in pixels.
const DOT: f32 = 7.;

/// The parts of a chart as last laid out: for which revision of the book
/// and which size, in pixels at 100%.
pub(super) type PartsLaidOut = ((u64, u32, u32), Rc<Parts>);

impl Workbook {
    pub(super) fn chart_part_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &SelectChartPart, _, cx| {
            let n = action.n;
            this.update(cx, |s| s.pick_chart_part(n));
        }))
        .on_action(cx.listener(|this, _: &ResetChartPart, _, cx| {
            this.update(cx, |s| {
                s.reset_chart_part();
            });
        }))
    }

    /// The parts of the chart of drawing `id` laid out `size` pixels
    /// large at 100%, measured as the chart is drawn. Kept until the book
    /// changes.
    pub(super) fn chart_parts_of(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        size: (f32, f32),
        window: &Window,
    ) -> Rc<Parts> {
        let key = (
            self.state.revision(),
            size.0.round() as u32,
            size.1.round() as u32,
        );
        if let Some((cached, parts)) = self.drawings.chart_parts.get(&id)
            && *cached == key
        {
            return parts.clone();
        }
        let data = self.state.book.chart_data(self.state.sheet(), chart);
        let measure = |text: &str, size: f32, face: Face| {
            f32::from(chart_line(window, text, size, face, 0).width)
        };
        let size = (key.1 as f32, key.2 as f32);
        let parts = Rc::new(zcel_core::chart::parts::parts(chart, &data, size, &measure));
        // Only the selected chart's are asked for.
        self.drawings.chart_parts.clear();
        self.drawings.chart_parts.insert(id, (key, parts.clone()));
        parts
    }

    /// What lies over the selected chart `id`, drawn `zoom` times its
    /// `size`: where it is in the window for the clicks to come, a node
    /// for each part and the marks of the one selected.
    pub(super) fn chart_part_layer(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        size: (f32, f32),
        zoom: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let parts = self.chart_parts_of(id, chart, size, window);
        let selected = self.state.chart_part();
        let kept = self.drawings.chart_at.clone();
        let place = canvas(move |b, _, _| kept.set(b.origin), |_, (), _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full();
        let mut out = vec![place.into_any_element()];

        // The parts the box lists, and the members of the group selected.
        let group = selected.map(|p| p.group().unwrap_or(p));
        let mut nodes: Vec<(Part, String)> = parts.listed().to_vec();
        if let Some(group) = group {
            let data = self.state.book.chart_data(self.state.sheet(), chart);
            let members = parts.members(group);
            nodes.extend(members.into_iter().map(|p| (p, p.name(chart, &data))));
        }
        for (n, (part, name)) in nodes.into_iter().enumerate() {
            let Some((x, y, w, h)) = parts.bounds(part) else {
                continue;
            };
            let is = selected == Some(part);
            let press: Press = Rc::new(move |this, _, cx| {
                this.update(cx, |s| s.select_chart_part(Some(part)));
            });
            let node = Access::new(Role::GraphicsObject, name)
                .selected(is)
                .current(is)
                .apply(div().id(("chart-part", n)));
            out.push(
                on_press(node, cx, press)
                    .absolute()
                    .left(px(x * zoom))
                    .top(px(y * zoom))
                    .w(px(w * zoom))
                    .h(px(h * zoom))
                    .into_any_element(),
            );
        }

        out.extend(self.part_drag_frame(id));
        let Some(part) = selected else {
            return out;
        };
        let handles = parts.handles(part);
        for (x, y, w, h) in handles.outlines {
            out.push(
                div()
                    .absolute()
                    .left(px(x * zoom))
                    .top(px(y * zoom))
                    .w(px(w * zoom))
                    .h(px(h * zoom))
                    .border_1()
                    .border_color(colors::grid_selection())
                    .into_any_element(),
            );
        }
        for (x, y) in handles.dots {
            out.push(
                div()
                    .absolute()
                    .left(px(x * zoom - DOT / 2.))
                    .top(px(y * zoom - DOT / 2.))
                    .w(px(DOT))
                    .h(px(DOT))
                    .rounded_full()
                    .bg(colors::cell_bg())
                    .border_1()
                    .border_color(colors::grid_selection())
                    .into_any_element(),
            );
        }
        out
    }

    /// A press on the chart `id` at `event`: the first selects the chart,
    /// one on the chart selected the part under it. Says whether the
    /// press may go on to drag the chart: not from a part inside it, as
    /// Excel moves a chart by its area alone.
    pub(super) fn press_chart_part(
        &mut self,
        id: DrawingId,
        was_selected: bool,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((chart_id, chart)) = self.state.selected_chart() else {
            return true;
        };
        if chart_id != id || self.state.selected_drawings() != [id] {
            return true;
        }
        if !was_selected || event.modifiers.shift || event.modifiers.control {
            self.update(cx, |s| s.select_chart_part(None));
            return true;
        }
        if self.press_part_handle(id, &chart, event, window, cx) {
            return false;
        }
        let Some(hit) = self.chart_part_at(id, &chart, event.position, window) else {
            return true;
        };
        self.update(cx, |s| s.click_chart_part(Some(hit)));
        // What the press selected goes with the pointer, if Excel's does.
        if event.click_count == 1
            && let Some(part) = self.state.chart_part()
        {
            self.take_part(id, &chart, part, None, event, window, cx);
        }
        hit == Part::ChartArea
    }

    /// The part of the selected chart `id` at `position` in the window,
    /// going by where the chart was last drawn.
    pub(super) fn chart_part_at(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        position: gpui::Point<gpui::Pixels>,
        window: &Window,
    ) -> Option<Part> {
        let (at, _) = self.point_in_chart(id, position)?;
        let (size, _) = self.chart_drawn_size(id)?;
        self.chart_parts_of(id, chart, size, window).hit(at)
    }

    /// Where `position` in the window is in chart `id`, in the chart's own
    /// pixels, and how many pixels of the window one of those is.
    pub(super) fn point_in_chart(
        &self,
        id: DrawingId,
        position: gpui::Point<gpui::Pixels>,
    ) -> Option<((f32, f32), f32)> {
        let (_, zoom) = self.chart_drawn_size(id)?;
        let corner = self.drawings.chart_at.get();
        let at = (
            f32::from(position.x - corner.x) / zoom,
            f32::from(position.y - corner.y) / zoom,
        );
        Some((at, zoom))
    }

    /// How large the chart of drawing `id` is laid out, in pixels at
    /// 100%, and how many times that it is drawn: a chart sheet's fills
    /// the window whatever the zoom.
    pub(super) fn chart_drawn_size(&self, id: DrawingId) -> Option<((f32, f32), f32)> {
        if self.state.on_chart_sheet() {
            return self.drawings.chart_sheet_at;
        }
        let drawing = self.state.book.drawing(self.state.sheet(), id)?;
        let rect = self.state.drawing_rect(&drawing.anchor);
        let zoom = self.state.zoom();
        Some(((rect.w / zoom, rect.h / zoom), zoom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbook::a11y_shell::seen;
    use gpui::{Modifiers, MouseButton, TestAppContext, point};
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef};

    /// A window on three months of two regions, charted.
    fn charted(cx: &mut TestAppContext) -> (gpui::Entity<Workbook>, &mut gpui::VisualTestContext) {
        cx.update(|cx| cx.bind_keys(crate::workbook::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(gpui::size(px(1400.), px(1400.)));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"]
                    .iter()
                    .enumerate()
                {
                    for (c, text) in row.split(' ').enumerate() {
                        s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
                    }
                }
                s.select(CellRef::new(0, 0), false);
                s.insert_chart(ChartType::Column).unwrap();
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// Where the middle of `part` of the selected chart is in the window.
    fn middle(
        wb: &gpui::Entity<Workbook>,
        vcx: &mut gpui::VisualTestContext,
        part: Part,
    ) -> gpui::Point<gpui::Pixels> {
        wb.update_in(vcx, |wb, window, _| {
            let (id, chart) = wb.state.selected_chart().unwrap();
            let (size, zoom) = wb.chart_drawn_size(id).unwrap();
            let parts = wb.chart_parts_of(id, &chart, size, window);
            let (x, y, w, h) = parts.bounds(part).unwrap();
            let corner = wb.drawings.chart_at.get();
            point(
                corner.x + px((x + w / 2.) * zoom),
                corner.y + px((y + h / 2.) * zoom),
            )
        })
    }

    fn click(vcx: &mut gpui::VisualTestContext, at: gpui::Point<gpui::Pixels>) {
        vcx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        vcx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn clicks_select_the_series_and_then_the_bar(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let bar = Part::Point {
            series: 0,
            point: 2,
        };
        let at = middle(&wb, vcx, bar);
        click(vcx, at);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.chart_part(), Some(Part::Series(0)));
        });
        click(vcx, at);
        wb.read_with(vcx, |wb, _| assert_eq!(wb.state.chart_part(), Some(bar)));
        // The chart did not move for it.
        let before = wb.read_with(vcx, |wb, _| wb.state.selected_drawing().unwrap().anchor);
        let title = middle(&wb, vcx, Part::Title);
        click(vcx, title);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.chart_part(), Some(Part::Title));
            assert_eq!(wb.state.selected_drawing().unwrap().anchor, before);
        });
        // A click on the cells leaves the chart, and one on it again
        // selects it as a whole.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.select_drawing(None)));
        vcx.run_until_parked();
        click(vcx, title);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.selected_chart().is_some());
            assert_eq!(wb.state.chart_part(), None);
        });
    }

    #[gpui::test]
    fn every_part_is_a_node_with_its_name(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select_chart_part(Some(Part::Series(1))));
        });
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let node = |name: &str| {
            frame
                .iter()
                .find(|a| a.role == Role::GraphicsObject && a.label.as_ref() == name)
                .unwrap_or_else(|| panic!("no node {name}"))
        };
        for name in [
            "Chart Area",
            "Chart Title",
            "Plot Area",
            "Legend",
            "Vertical (Value) Axis",
            "Horizontal (Category) Axis",
            "Vertical (Value) Axis Major Gridlines",
            "Series \"N\"",
        ] {
            assert_eq!(node(name).selected, Some(false), "{name}");
        }
        assert_eq!(node("Series \"S\"").selected, Some(true));
        // The points of the series selected are there too.
        assert_eq!(node("Series \"S\" Point \"Feb\"").selected, Some(false));
        assert!(
            !frame
                .iter()
                .any(|a| a.label.as_ref() == "Series \"N\" Point \"Feb\"")
        );
    }

    #[gpui::test]
    fn the_ribbon_fills_the_part_selected_and_resets_it(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let plot = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let (_, chart) = wb.state.selected_chart().unwrap();
                chart.look().plot.fill.color(0)
            })
        };
        assert_eq!(plot(&wb, vcx), None);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select_chart_part(Some(Part::PlotArea)));
        });
        let facts = wb.read_with(vcx, |wb, _| crate::ribbon::facts::Facts::read(&wb.state));
        let chart = facts.chart.unwrap();
        assert_eq!(chart.part_name.as_ref(), "Plot Area");
        assert!(chart.fills && chart.outlines && chart.resets);
        // Shape Fill gives it the colour the button shows.
        vcx.dispatch_action(super::super::shape_tools::ApplyShapeFill);
        vcx.run_until_parked();
        assert!(plot(&wb, vcx).is_some());
        vcx.dispatch_action(ResetChartPart);
        vcx.run_until_parked();
        assert_eq!(plot(&wb, vcx), None);
        // Gridlines have no fill to give.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select_chart_part(Some(Part::Gridlines {
                    axis: 1,
                    minor: false,
                }));
            });
        });
        let facts = wb.read_with(vcx, |wb, _| crate::ribbon::facts::Facts::read(&wb.state));
        let chart = facts.chart.unwrap();
        assert!(!chart.fills && chart.outlines);
    }

    fn drag(vcx: &mut gpui::VisualTestContext, from: gpui::Point<gpui::Pixels>, by: (f32, f32)) {
        let to = point(from.x + px(by.0), from.y + px(by.1));
        vcx.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
        for at in [point(from.x + px(by.0 / 2.), from.y), to] {
            vcx.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        }
        vcx.run_until_parked();
        vcx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
        vcx.run_until_parked();
    }

    /// The box of `part` in the window.
    fn frame(
        wb: &gpui::Entity<Workbook>,
        vcx: &mut gpui::VisualTestContext,
        part: Part,
    ) -> (f32, f32, f32, f32) {
        wb.update_in(vcx, |wb, window, _| {
            let (id, chart) = wb.state.selected_chart().unwrap();
            let (size, zoom) = wb.chart_drawn_size(id).unwrap();
            let parts = wb.chart_parts_of(id, &chart, size, window);
            let (x, y, w, h) = parts.bounds(part).unwrap();
            (x * zoom, y * zoom, w * zoom, h * zoom)
        })
    }

    fn near(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) {
        let apart = [a.0 - b.0, a.1 - b.1, a.2 - b.2, a.3 - b.3];
        assert!(apart.iter().all(|d| d.abs() < 0.6), "{a:?} is not {b:?}");
    }

    #[gpui::test]
    fn a_title_and_the_legend_are_dragged_to_another_place(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        let places = |wb: &gpui::Entity<Workbook>, vcx: &mut gpui::VisualTestContext| {
            wb.read_with(vcx, |wb, _| {
                let (_, chart) = wb.state.selected_chart().unwrap();
                chart.places.len()
            })
        };
        let anchor = wb.read_with(vcx, |wb, _| wb.state.selected_drawing().unwrap().anchor);
        for part in [Part::Title, Part::Legend] {
            let was = frame(&wb, vcx, part);
            // Off the middle of the legend, where one of its entries is.
            let at = middle(&wb, vcx, part);
            let at = point(at.x, at.y - px(was.3 / 2. - 1.));
            drag(vcx, at, (-60., 0.));
            near(frame(&wb, vcx, part), (was.0 - 60., was.1, was.2, was.3));
            wb.read_with(vcx, |wb, _| {
                assert_eq!(wb.state.chart_part(), Some(part));
                // The chart itself stayed.
                assert_eq!(wb.state.selected_drawing().unwrap().anchor, anchor);
            });
        }
        assert_eq!(places(&wb, vcx), 2);
        // Each was one step, and the part is still selected after it.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.undo()));
        assert_eq!(places(&wb, vcx), 1);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.chart_part(), Some(Part::Legend));
        });
        // A press that hardly moves is a click.
        let title = middle(&wb, vcx, Part::Title);
        drag(vcx, title, (2., 1.));
        assert_eq!(places(&wb, vcx), 1);
        // Nothing is dragged out of the chart, and an axis not at all.
        let was = frame(&wb, vcx, Part::Title);
        drag(vcx, title, (-was.0 - 15., -was.1 - 15.));
        near(frame(&wb, vcx, Part::Title), (0., 0., was.2, was.3));
        let axis = middle(&wb, vcx, Part::Axis(0));
        drag(vcx, axis, (0., -40.));
        assert_eq!(places(&wb, vcx), 1);
    }

    #[gpui::test]
    fn the_plot_area_is_sized_by_its_handles(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| s.select_chart_part(Some(Part::PlotArea)));
        });
        vcx.run_until_parked();
        let was = frame(&wb, vcx, Part::PlotArea);
        let middle = middle(&wb, vcx, Part::PlotArea);
        let corner = point(middle.x + px(was.2 / 2.), middle.y + px(was.3 / 2.));
        drag(vcx, corner, (-50., -30.));
        let now = (was.0, was.1, was.2 - 50., was.3 - 30.);
        near(frame(&wb, vcx, Part::PlotArea), now);
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.chart_part(), Some(Part::PlotArea));
        });
    }

    #[gpui::test]
    fn a_protected_sheet_keeps_the_parts_where_they_are(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        wb.update(vcx, |wb, _| {
            let sheet = wb.state.sheet();
            let protection = zcel_core::SheetProtection::default();
            wb.state.book.set_sheet_protection(sheet, Some(protection));
        });
        let title = middle(&wb, vcx, Part::Title);
        drag(vcx, title, (-60., 0.));
        wb.read_with(vcx, |wb, _| {
            let (_, chart) = wb.state.selected_chart().unwrap();
            assert!(chart.places.is_empty());
        });
    }

    /// Delete and Backspace with a part selected take that, not the chart.
    #[gpui::test]
    fn delete_and_backspace_take_the_part_selected(cx: &mut TestAppContext) {
        let (wb, vcx) = charted(cx);
        for key in ["delete", "backspace"] {
            for part in [Part::Legend, Part::LegendEntry(0), Part::PlotArea] {
                wb.update(vcx, |wb, cx| {
                    wb.update(cx, |s| s.select_chart_part(Some(part)));
                });
                vcx.simulate_keystrokes(key);
                vcx.run_until_parked();
                wb.update(vcx, |wb, cx| {
                    let (_, chart) = wb.state.selected_chart().expect("the chart stays");
                    assert_eq!(chart.legend.is_none(), part == Part::Legend);
                    assert_eq!(
                        chart.legend_hidden.len(),
                        usize::from(part == Part::LegendEntry(0))
                    );
                    if part != Part::PlotArea {
                        wb.update(cx, crate::state::GridState::undo);
                    }
                });
            }
            wb.update(vcx, |wb, cx| {
                wb.update(cx, |s| s.select_chart_part(None));
            });
            vcx.simulate_keystrokes(key);
            wb.update(vcx, |wb, cx| {
                assert_eq!(wb.state.drawings().count(), 0);
                wb.update(cx, |s| {
                    s.undo();
                    let id = s.drawings().next().unwrap().id;
                    s.select_drawing(Some(id));
                });
            });
        }
    }
}
