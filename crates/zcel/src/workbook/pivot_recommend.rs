//! The Recommended PivotTables dialog: the tables offered for a list, each
//! drawn small, and the one chosen drawn large beside them, as Excel's. OK
//! makes it on a new sheet; Blank PivotTable makes one with no fields yet.

use gpui::accesskit::Role;
use gpui::{Context, Div, SharedString, Window, actions, div, prelude::*, px};
use zcel_core::RecommendedPivot;

use super::a11y_shell::Access;
use super::dialog_field::{column, row};
use super::pivot_dialogs::{FieldDialogs, PivotPanel};
use super::pivot_settings::Makes;
use super::{Workbook, colors, dialog, styling, widgets};
use crate::state::PivotPreview;
use crate::workbook::tokens::TokenStyle;

actions!(zcel, [RecommendedPivotTables]);

/// Excel's width at 100%, and its list's and its preview's.
const WIDTH: f32 = 540.;
const LIST_W: f32 = 190.;
const BODY_H: f32 = 392.;
const LARGE_W: f32 = 306.;
/// Rows drawn of a small preview.
const SMALL_ROWS: usize = 7;
/// Rows of a list from which only the preview looked at is worked out.
const MANY: u32 = 20_000;
const NOTHING: &str = "We can't recommend any PivotTables for the selected data because there are \
     too many blank cells or duplicate values, or not enough numerical columns.\n\nClick OK to \
     get a blank PivotTable.";

/// Recommended PivotTables.
pub(super) struct RecommendDialog {
    /// The list, as Table/Range names it.
    source: String,
    /// The tables, each with its drawing once it was worked out.
    offers: Vec<(RecommendedPivot, Option<PivotPreview>)>,
    chosen: usize,
    error: Option<String>,
}

/// The top of a table, `width` wide, its text `size` high.
fn drawn(preview: &PivotPreview, rows: usize, width: f32, size: f32) -> Div {
    let cols = preview.first().map_or(1, Vec::len).max(1);
    let lines = preview.iter().take(rows).map(|cells| {
        let cells = cells.iter().map(|cell| {
            let look = &cell.look;
            let line = look.bottom.flatten().and_then(|b| b.color);
            let indent = f32::from(look.indent.unwrap_or(0)) * size;
            div()
                .w(px(width / cols as f32))
                .h(px(size * 1.7))
                .px(px(2.))
                .flex()
                .flex_none()
                .items_center()
                .overflow_hidden()
                .when(cell.right, |d| d.justify_end())
                .bg((look.fill.flatten()).map_or(colors::cell_bg(), styling::color))
                .text_color(
                    look.font_color
                        .flatten()
                        .map_or(colors::cell_text(), styling::color),
                )
                .when(look.bold == Some(true), |d| {
                    d.font_weight(gpui::FontWeight::BOLD)
                })
                .when_some(line, |d, c| d.border_b_1().border_color(styling::color(c)))
                .child(
                    div()
                        .pl(px(indent))
                        .truncate()
                        .child(SharedString::from(cell.text.clone())),
                )
        });
        div().flex().children(cells)
    });
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(width + 2.))
        .border_1()
        .border_color(colors::stroke1())
        .bg(colors::cell_bg())
        .text_size(px(size))
        .children(lines)
}

impl Workbook {
    pub(super) fn on_pivot_recommend_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &RecommendedPivotTables, window, cx| {
            // Excel greys the command on a protected sheet, as it does
            // PivotTable beside it.
            let mut refused = false;
            if !this.is_modal() {
                this.apply(cx, |s| refused = s.refuse_new_pivot());
            }
            if refused || this.is_modal() || !this.state.commit() {
                cx.notify();
                return;
            }
            let source = this.state.recommend_source_text();
            if source.is_empty() {
                // Away from any data it is asked for first, as in Excel.
                this.open_create_pivot(Makes::Offers, window, cx);
            } else if let Err(e) = this.open_recommended(source, window, cx) {
                this.pivot_notice(Err(e), cx);
            }
        }))
    }

    /// Opens the dialog on the list `source` names, or says why no table
    /// can be made of it.
    pub(super) fn open_recommended(
        &mut self,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (offers, rows) = self.state.recommended_pivots(&source)?;
        let offers = offers.into_iter().enumerate().map(|(n, offer)| {
            let now = n == 0 || rows < MANY;
            let preview = now.then(|| self.state.preview_recommended(&source, &offer));
            (offer, preview)
        });
        let offers = offers.collect();
        self.pivots.fields = FieldDialogs {
            recommend: Some(RecommendDialog {
                source,
                offers,
                chosen: 0,
                error: None,
            }),
            ..FieldDialogs::default()
        };
        window.focus(&self.pivots.focus, cx);
        cx.notify();
        Ok(())
    }

    fn choose_offer(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(d) = &mut self.pivots.fields.recommend else {
            return;
        };
        d.chosen = n;
        if let Some((offer, preview @ None)) = d.offers.get_mut(n) {
            *preview = Some(self.state.preview_recommended(&d.source, offer));
        }
        cx.notify();
    }

    fn apply_recommended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make_recommended(false, window, cx);
    }

    fn make_recommended(&mut self, blank: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.pivots.fields.recommend else {
            return;
        };
        let source = d.source.clone();
        let offer = d.offers.get(d.chosen).filter(|_| !blank);
        let offer = offer.map(|(offer, _)| offer.clone());
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match &offer {
                Some(offer) => s.create_recommended_pivot(&source, offer),
                None => s.create_pivot_table(&source, None),
            };
        });
        match result {
            Ok(()) => {
                self.close_field_dialogs(window, cx);
                self.show_field_list(cx);
            }
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.recommend {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    pub(super) fn recommend_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.recommend.as_ref()?;
        let body = match d.offers.get(d.chosen) {
            None => div().h(px(BODY_H)).child(NOTHING),
            Some((offer, preview)) => {
                let list = widgets::gallery("Recommended PivotTables", || {
                    let cells = d.offers.iter().enumerate().map(|(n, (offer, preview))| {
                        let caption = SharedString::from(offer.caption.clone());
                        let name = div().w(px(LIST_W - 26.)).truncate().child(caption.clone());
                        let small = column().p_1().gap_1().child(name).children(
                            (preview.as_ref()).map(|p| drawn(p, SMALL_ROWS, LIST_W - 28., 8.)),
                        );
                        let cell = widgets::gallery_cell(caption, n == d.chosen, 1, small, cx, {
                            move |this, _, cx| this.choose_offer(n, cx)
                        });
                        div().id(("offer", n)).child(cell).into_any_element()
                    });
                    cells.collect()
                });
                let list = div()
                    .id("offers")
                    .flex_none()
                    .w(px(LIST_W))
                    .h(px(BODY_H))
                    .overflow_y_scroll()
                    .child(list);
                let preview = preview.as_ref();
                let shown = Access::new(Role::Image, format!("Preview of {}", offer.caption))
                    .apply(div().id("offer-preview"))
                    .children(preview.map(|p| drawn(p, p.len(), LARGE_W, 12.)));
                let caption = div().type_body_strong().child(offer.caption.clone());
                let right = column().gap_2().w(px(LARGE_W + 2.)).child(caption);
                row()
                    .gap_3()
                    .items_start()
                    .child(list)
                    .child(right.child(shown))
            }
        };
        let blank = (!d.offers.is_empty()).then(|| {
            dialog::button("&Blank PivotTable", cx, |this, window, cx| {
                this.make_recommended(true, window, cx);
            })
        });
        let change = dialog::button("Change &Source Data...", cx, |this, window, cx| {
            this.pivots.fields = FieldDialogs::default();
            this.open_create_pivot(Makes::Offers, window, cx);
        });
        let ends = [
            dialog::default_button("OK", cx, Self::apply_recommended),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ];
        let buttons = dialog::buttons(blank.into_iter().chain([change]).chain(ends));
        let frame = PivotPanel {
            title: "Recommended PivotTables".into(),
            width: WIDTH,
            error: d.error.clone(),
            ok: Self::apply_recommended,
        };
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Entity, TestAppContext, VisualTestContext, size};
    use zcel_core::{Book, CellRef};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::key_bindings;

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.simulate_resize(size(px(1280.), px(800.)));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                for (r, row) in [
                    "Region Kind Total",
                    "North A 1",
                    "South B 2",
                    "East C 4",
                    "North B 3",
                ]
                .iter()
                .enumerate()
                {
                    for (c, text) in row.split(' ').enumerate() {
                        let at = CellRef::new(r as u32, c as u32);
                        wb.state.set_cell(at, text).unwrap();
                    }
                }
                wb.state.select(CellRef::new(1, 0), false);
                let focus = wb.focus.clone();
                window.focus(&focus, cx);
                cx.notify();
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn has(role: Role, name: &str) -> bool {
        let mut frame = seen::last_frame().into_iter();
        frame.any(|a| a.role == role && a.label == name)
    }

    #[gpui::test]
    fn the_first_offer_is_chosen_and_ok_makes_it(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(RecommendedPivotTables);
        vcx.run_until_parked();
        assert!(has(Role::Dialog, "Recommended PivotTables"));
        assert!(has(Role::ListBox, "Recommended PivotTables"));
        assert!(has(Role::ListBoxOption, "Sum of Total by Region"));
        assert!(has(Role::Image, "Preview of Sum of Total by Region"));
        assert!(has(Role::Button, "Blank PivotTable"));
        // Another is chosen by pressing it, and drawn large.
        let (_, press) = seen::presses()
            .into_iter()
            .find(|(name, _)| name == "Sum of Total by Kind")
            .unwrap();
        wb.update_in(vcx, |wb, window, cx| press(wb, window, cx));
        vcx.run_until_parked();
        assert!(has(Role::Image, "Preview of Sum of Total by Kind"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(!has(Role::Dialog, "Recommended PivotTables"));
        wb.read_with(vcx, |wb, _| {
            let pivot = &wb.state.book.pivot_tables()[0];
            assert_eq!((&pivot.rows[..], pivot.data[0].field), (&[1][..], 2));
        });
        assert!(has(Role::Pane, "PivotTable Fields"));
    }

    #[gpui::test]
    fn away_from_data_it_is_asked_for_first(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, _, cx| {
            wb.apply(cx, |s| s.select(CellRef::new(20, 9), false));
        });
        vcx.dispatch_action(RecommendedPivotTables);
        vcx.run_until_parked();
        assert!(has(Role::Dialog, "Choose Data Source"));
        vcx.simulate_input("A1:C5");
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert!(has(Role::Dialog, "Recommended PivotTables"));
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert!(!has(Role::Dialog, "Recommended PivotTables"));
    }

    #[gpui::test]
    fn with_nothing_to_offer_ok_makes_a_blank_one(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.open_recommended("Sheet1!$C$1:$C$3".to_owned(), window, cx)
                .unwrap();
        });
        vcx.run_until_parked();
        assert!(!has(Role::Button, "Blank PivotTable"));
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(wb.state.book.pivot_tables()[0].has_no_fields());
        });
    }
}
