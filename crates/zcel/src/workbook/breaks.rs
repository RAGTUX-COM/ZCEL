//! View > Page Breaks: lines in the cell area where the pages will break
//! when the sheet prints, dashed for the breaks printing makes and solid
//! for the ones someone put in, as Excel draws them in its normal view.
//!
//! The breaks come from paginating the sheet with its setup, which takes
//! time in the sheet's rows; they are worked out once per revision of the
//! document and sheet shown, never per frame. Each frame only picks the
//! breaks among the lines on screen.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{Context, Div, actions, div, prelude::*, px};
use zcel_core::SheetId;
use zcel_core::print::{AreaBands, page_bands};

use super::{Workbook, colors};

actions!(zcel, [TogglePageBreaks]);

/// Thickness of a page break line.
const LINE: f32 = 1.;
/// Dashes and gaps of an automatic break, in pixels.
const DASH: f32 = 4.;

/// Where a sheet's pages break: the first row and column of each page
/// after the first, and which of them someone put in.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Breaks {
    rows: BTreeSet<u32>,
    cols: BTreeSet<u32>,
    manual_rows: BTreeSet<u32>,
    manual_cols: BTreeSet<u32>,
}

/// Whether the window shows page breaks, and the breaks last worked out
/// with the revision and sheet they are for.
#[derive(Default)]
pub(super) struct PageBreaks {
    pub(super) shown: bool,
    cache: Option<((u64, SheetId), Rc<Breaks>)>,
}

pub(super) fn menu_item() -> gpui::MenuItem {
    gpui::MenuItem::action("Page Breaks", TogglePageBreaks)
}

impl Workbook {
    pub(super) fn on_break_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &TogglePageBreaks, _, cx| {
            this.page_breaks.shown ^= true;
            cx.notify();
        }))
    }

    /// The sheet's breaks, worked out again only when the document or the
    /// sheet shown changed.
    fn breaks(&mut self) -> Rc<Breaks> {
        let key = (self.state.revision(), self.state.sheet());
        if let Some((k, breaks)) = &self.page_breaks.cache
            && *k == key
        {
            return breaks.clone();
        }
        let sheet = self.state.sheet();
        let setup = self.state.print_setup().into_owned();
        let areas = page_bands(&self.state.book, sheet, &setup).areas;
        // Where each band but the first of all starts.
        let starts = |bands: fn(&AreaBands) -> &[(u32, u32)]| {
            let mut starts: BTreeSet<u32> = areas
                .iter()
                .flat_map(|a| bands(a).iter().map(|b| b.0))
                .collect();
            starts.pop_first();
            starts
        };
        // Fitting to a number of pages sets aside the breaks across it.
        let kept = |pages: u32, breaks: &BTreeSet<u32>| {
            if setup.fit_to_page && pages > 0 {
                BTreeSet::new()
            } else {
                breaks.clone()
            }
        };
        let breaks = Rc::new(Breaks {
            rows: starts(|a| &a.rows),
            cols: starts(|a| &a.cols),
            manual_rows: kept(setup.fit_height, &setup.row_breaks),
            manual_cols: kept(setup.fit_width, &setup.col_breaks),
        });
        self.page_breaks.cache = Some((key, breaks.clone()));
        breaks
    }

    /// The break lines among `rows` and `cols` on screen, for a cell area
    /// `w` by `h`.
    pub(super) fn page_break_lines(
        &mut self,
        rows: &[u32],
        cols: &[u32],
        (w, h): (f32, f32),
    ) -> Vec<Div> {
        // Page Break Preview draws the breaks its own way.
        if !self.page_breaks.shown || self.state.in_break_preview() {
            return Vec::new();
        }
        let breaks = self.breaks();
        let mut lines = Vec::new();
        let line = |manual: bool, across: bool, at: f32, len: f32| -> Div {
            let base = div().absolute().border_color(colors::cell_text());
            let base = if across {
                base.left_0().top(px(at - LINE / 2.)).w(px(len)).h(px(LINE))
            } else {
                base.top_0().left(px(at - LINE / 2.)).h(px(len)).w(px(LINE))
            };
            if manual {
                base.bg(colors::cell_text())
            } else {
                // A dashed line: dashes of the text colour along it.
                let count = (len / (2. * DASH)).ceil() as usize;
                base.children((0..count).map(|i| {
                    let offset = i as f32 * 2. * DASH;
                    let dash = div().absolute().bg(colors::cell_text());
                    if across {
                        dash.left(px(offset)).top_0().w(px(DASH)).h(px(LINE))
                    } else {
                        dash.top(px(offset)).left_0().h(px(DASH)).w(px(LINE))
                    }
                }))
            }
        };
        for &row in rows {
            if breaks.rows.contains(&row) || breaks.manual_rows.contains(&row) {
                let y = self.state.row_offset(row);
                if (0. ..=h).contains(&y) {
                    lines.push(line(breaks.manual_rows.contains(&row), true, y, w));
                }
            }
        }
        for &col in cols {
            if breaks.cols.contains(&col) || breaks.manual_cols.contains(&col) {
                // The line before a column is at its right on a
                // right-to-left sheet.
                let x = self.state.col_near_edge(col);
                if (0. ..=w).contains(&x) {
                    lines.push(line(breaks.manual_cols.contains(&col), false, x, h));
                }
            }
        }
        lines
    }
}
