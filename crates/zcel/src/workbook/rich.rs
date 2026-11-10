//! Drawing text in formatting runs. A cell on one line draws each run in
//! its own font, size and colour, raised or lowered for super- and
//! subscripts, on a shared baseline; wrapped text is laid out as one
//! paragraph whose runs keep their fonts and colours (sizes and raised
//! runs follow the cell there).

use gpui::{AnyElement, Div, SharedString, StyledText, Window, div, prelude::*, px};
use zcel_core::{CellRef, CellStyle, RichText, RunFont, VertAlign};

use super::{Workbook, colors, styling};

/// How much smaller a raised or lowered run is drawn, as Excel does.
const SCRIPT_SCALE: f32 = 0.7;

impl Workbook {
    /// The runs `cell` is drawn in, when it holds rich text and the sheet
    /// is not showing formulas.
    pub(super) fn shown_rich(&self, cell: CellRef) -> Option<&RichText> {
        if self.state.show_formulas() {
            return None;
        }
        self.state.book.rich_text(self.state.sheet(), cell)
    }
}

/// The style a run is drawn in, over its cell's.
fn run_style(font: Option<&RunFont>, style: &CellStyle) -> CellStyle {
    font.map_or(*style, |f| f.over(style))
}

/// Text in runs on one line, each in its own font.
pub(super) fn rich_line(rich: &RichText, style: &CellStyle) -> Div {
    div()
        .flex()
        .items_baseline()
        .whitespace_nowrap()
        .children(rich.runs.iter().map(|run| {
            let s = run_style(run.font.as_ref(), style);
            let script = run
                .font
                .as_ref()
                .map_or(VertAlign::Baseline, |f| f.vert_align);
            let piece = styling::styled_text(div(), &s).child(SharedString::from(run.text.clone()));
            match script {
                VertAlign::Baseline => piece,
                raised => {
                    let size = styling::font_px(&s) * SCRIPT_SCALE;
                    let shift = styling::font_px(&s) * 0.3;
                    piece.text_size(px(size)).relative().top(px(
                        if raised == VertAlign::Superscript {
                            -shift
                        } else {
                            shift * 0.5
                        },
                    ))
                }
            }
        }))
}

/// Text in runs laid out as one wrapping paragraph.
pub(super) fn rich_block(rich: &RichText, style: &CellStyle, window: &Window) -> AnyElement {
    let text: String = rich.text();
    let runs = rich
        .runs
        .iter()
        .filter(|r| !r.text.is_empty())
        .map(|r| {
            let s = run_style(r.font.as_ref(), style);
            let mut text_style = styling::paint_text_style(window, &s);
            text_style.color = match (s.font_color, s.shown_fill()) {
                (Some(c), _) => styling::color(c).into(),
                (None, Some(fill)) => styling::contrast_text(fill).into(),
                (None, None) => colors::text().into(),
            };
            text_style.to_run(r.text.len())
        })
        .collect();
    StyledText::new(text).with_runs(runs).into_any_element()
}
