//! The gallery of Chart Design > Chart Styles: each style of the selected
//! chart's kind drawn as the chart itself in it, in the ribbon and in the
//! whole gallery the More button opens. What a style does to a chart is
//! `zcel_io::chart_in_style`; the grid makes it one step
//! (`state/chart_design.rs`).

use std::rc::Rc;
use zcel_core::chart::Face;

use gpui::{Context, Div, Window, actions, div, prelude::*, px};
use zcel_core::chart::Mark;
use zcel_core::{DrawingId, SheetId};

use super::data_tools::DataDialog;
use super::drawings::{chart_canvas, chart_line};
use super::theme::colors;
use super::{Cancel, Workbook, dialog, widgets};

actions!(zcel, [ChartStylesGallery]);

/// A preview is the chart laid out this large and drawn small, its text
/// with it, as Excel's are.
const LAID_OUT: (f32, f32) = (320., 208.);
/// How wide a preview is in the ribbon and in the gallery.
const IN_RIBBON: f32 = 84.;
const IN_GALLERY: f32 = 104.;
const COLUMNS: usize = 5;
/// The points of a series a preview draws: more cannot be told apart at
/// its size, and a chart of a hundred thousand is laid out a dozen times.
const MOST_POINTS: usize = 60;
/// The series it draws, for the same reasons: a chart may have hundreds.
const MOST_SERIES: usize = 24;

/// The previews of the selected chart's styles, as last drawn.
#[derive(Default)]
pub(super) struct ChartStylesUi {
    /// The revision of the book and the chart they are of.
    of: Option<(u64, SheetId, DrawingId)>,
    /// The style's number and the chart in it, in the gallery's order.
    previews: Vec<(u32, Rc<[Mark]>)>,
}

impl Workbook {
    pub(super) fn on_chart_styles_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ChartStylesGallery, window, cx| {
            let chart = this.state.selected_chart();
            if chart.is_some_and(|(_, c)| !c.styles().is_empty()) {
                this.open_data_dialog(DataDialog::ChartStyles, window, cx);
            }
        }))
    }

    /// Lays the previews out again when the chart is another or has
    /// changed: only while they show.
    pub(super) fn sync_chart_styles(&mut self, window: &Window) {
        let shows = self.ribbon.tab() == "chart_design"
            || matches!(self.data_ui.dialog, Some(DataDialog::ChartStyles));
        let Some((id, chart)) = self.state.selected_chart().filter(|_| shows) else {
            self.chart_styles = ChartStylesUi::default();
            return;
        };
        let sheet = self.state.sheet();
        let of = Some((self.state.revision(), sheet, id));
        if self.chart_styles.of == of {
            return;
        }
        let book = &self.state.book;
        // The styles are those of the whole chart.
        let styles = chart.styles();
        let chart = book.chart_sample(sheet, &chart, MOST_SERIES, MOST_POINTS);
        let measure = |text: &str, size: f32, face: Face| {
            f32::from(chart_line(window, text, size, face, 0).width)
        };
        let previews = styles
            .iter()
            .filter_map(|style| {
                let styled = zcel_io::chart_in_style(&chart, *style, book, sheet)?;
                let data = book.chart_data(sheet, &styled);
                let marks = zcel_core::chart::layout(&styled, &data, LAID_OUT, &measure);
                Some((*style, marks.into()))
            })
            .collect();
        self.chart_styles = ChartStylesUi { of, previews };
    }

    /// The styles offered, and the place of the one in use.
    pub(super) fn chart_style_list(&self) -> (Vec<u32>, Option<usize>) {
        let styles: Vec<u32> = self.chart_styles.previews.iter().map(|p| p.0).collect();
        let current = self
            .state
            .selected_chart()
            .and_then(|(_, chart)| chart.gallery_style());
        let at = styles.iter().position(|s| Some(*s) == current);
        (styles, at)
    }

    /// The chart in the style at `at`, for the ribbon.
    pub(super) fn chart_style_picture(&self, at: usize) -> Div {
        self.chart_style_drawn(at, IN_RIBBON)
    }

    fn chart_style_drawn(&self, at: usize, width: f32) -> Div {
        let scale = width / LAID_OUT.0;
        div()
            .flex_none()
            .w(px(width))
            .h(px(LAID_OUT.1 * scale))
            .overflow_hidden()
            .bg(colors::cell_bg())
            .child(chart_canvas(
                self.chart_styles.previews[at].1.clone(),
                scale,
            ))
    }

    pub(super) fn pick_chart_style(&mut self, style: u32, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.apply(cx, |s| result = s.set_chart_style(style));
        if let Err(why) = result {
            self.notice = Some(super::document::Notice::error(why));
            cx.notify();
        }
    }

    pub(super) fn render_chart_styles(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let (styles, chosen) = self.chart_style_list();
        let row = COLUMNS as f32 * (IN_GALLERY + 14.);
        let gallery = div()
            .id("chart-styles")
            .mt_2()
            .w(px(row + 8.))
            .child(widgets::gallery("Chart styles", || {
                styles
                    .iter()
                    .enumerate()
                    .map(|(at, style)| {
                        let style = *style;
                        widgets::gallery_cell(
                            style_name(at),
                            chosen == Some(at),
                            COLUMNS,
                            self.chart_style_drawn(at, IN_GALLERY),
                            cx,
                            move |this, window, cx| {
                                this.pick_chart_style(style, cx);
                                this.close_data_dialog(window, cx);
                            },
                        )
                        .into_any_element()
                    })
                    .collect()
            }));
        let top = self.bar_height() + 24.;
        let panel = dialog::panel("Chart Styles", row + 40., top, window, cx)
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
}

/// What Excel's gallery calls the style at `at`: "Style 1", by its place.
pub(super) fn style_name(at: usize) -> String {
    format!("Style {}", at + 1)
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef};

    use super::*;

    fn window(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                book.set_input(sheet, CellRef::new(r as u32, c as u32), text)
                    .unwrap();
            }
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| s.insert_chart(ChartType::Column).unwrap());
        });
        (wb, vcx)
    }

    fn style(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Option<u32> {
        wb.read_with(vcx, |wb, _| {
            wb.state
                .selected_chart()
                .and_then(|(_, c)| c.gallery_style())
        })
    }

    /// The previews are laid out on the window's thread, so what they cost
    /// must not grow with the chart.
    #[gpui::test]
    fn the_previews_of_a_large_chart_are_of_a_part_of_it(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        vcx.run_until_parked();
        let marks = |wb: &Workbook| -> usize {
            let previews = wb.chart_styles.previews.iter();
            previews.map(|(_, marks)| marks.len()).sum()
        };
        wb.update(vcx, |wb, cx| {
            wb.apply(cx, |s| {
                let sheet = s.sheet();
                for row in 0..200 {
                    for col in 0..200 {
                        let at = CellRef::new(10 + row, col);
                        s.book.set_input(sheet, at, "3").unwrap();
                    }
                }
                let (id, chart) = s.selected_chart().unwrap();
                let mut drawing = s.book.drawing(sheet, id).unwrap().clone();
                let mut chart = (*chart).clone();
                let one = chart.plots[0].series[0].clone();
                let many = (0..200).map(|col| {
                    let col = zcel_core::column_name(col);
                    let mut series = one.clone();
                    series.values.as_mut().unwrap().formula =
                        Some(format!("Sheet1!${col}$11:${col}$210"));
                    series
                });
                chart.plots[0].series = many.collect();
                drawing.kind = zcel_core::DrawingKind::Chart(std::sync::Arc::new(chart));
                s.book.set_drawing(sheet, drawing);
            });
        });
        vcx.dispatch_action(ChartStylesGallery);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let styles = wb.chart_styles.previews.len();
            assert_eq!(styles, wb.state.selected_chart().unwrap().1.styles().len());
            // Forty thousand columns in each otherwise.
            let each = marks(wb) / styles;
            let most = MOST_SERIES * MOST_POINTS;
            assert!((MOST_POINTS..most * 3).contains(&each), "{each} marks each");
        });
    }

    #[gpui::test]
    fn the_gallery_draws_every_style_and_gives_the_chart_one(cx: &mut TestAppContext) {
        let (wb, vcx) = window(cx);
        vcx.run_until_parked();
        let first = style(&wb, vcx);
        vcx.dispatch_action(ChartStylesGallery);
        vcx.run_until_parked();
        let list = wb.read_with(vcx, |wb, _| {
            assert!(matches!(wb.data_ui.dialog, Some(DataDialog::ChartStyles)));
            let drawn = &wb.chart_styles.previews;
            assert!(drawn.iter().all(|(_, marks)| !marks.is_empty()));
            wb.chart_style_list()
        });
        let offered = wb.read_with(vcx, |wb, _| wb.state.selected_chart().unwrap().1.styles());
        assert_eq!(list, (offered.to_vec(), Some(0)));
        wb.update_in(vcx, |wb, window, cx| {
            wb.pick_chart_style(offered[3], cx);
            wb.close_data_dialog(window, cx);
        });
        assert_eq!(style(&wb, vcx), Some(offered[3]));
        wb.update(vcx, |wb, _| {
            wb.state.undo();
            assert_eq!(wb.state.drawings().count(), 1, "one step, the style alone");
            let id = wb.state.drawings().next().unwrap().id;
            wb.state.select_drawing(Some(id));
        });
        assert_eq!(style(&wb, vcx), first);
        // Without a chart there is no gallery to open, and nothing is kept.
        wb.update(vcx, |wb, cx| {
            wb.state.select_drawing(None);
            cx.notify();
        });
        vcx.dispatch_action(ChartStylesGallery);
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.data_ui.dialog.is_none());
            assert!(wb.chart_styles.previews.is_empty());
        });
    }
}
