//! How wide a column AutoFit Column Width makes for a cell: Excel's rule,
//! read from some 600 columns it fitted at 175 % on 2026-12-28
//! (`tools/themes/fitted-col-widths.tsv`). It adds up the letters'
//! advances in whole pixels of the screen, each run in its own font, and
//! counts cells in hidden rows; cells merged across columns, empty text
//! and dates before the calendar's start count for nothing.

use gpui::Window;
use zcel_core::{CellRef, CellStyle, CellValue, HAlign, Rotation};

use super::{rich, styling, turned};
use crate::state::{CELL_CHROME, GridState, metrics};

/// The room a filter button takes from a header's text, and an icon of a
/// conditional format, in logical pixels.
const FILTER_BUTTON: f32 = 16.;
const ICON: f32 = 15.5;

/// What a step of indent takes, in logical pixels.
const INDENT: f32 = 9.;

/// The width of the column the cell `at` needs, padding included, in the
/// pixels of the screen at 100 %, whatever the zoom.
pub(super) fn needed(state: &GridState, at: CellRef, window: &Window) -> Option<f32> {
    if state.merge_at(at).is_some_and(|m| m.start.col < m.end.col) {
        return None;
    }
    let value = state.value(at)?;
    let look = state.conditional_look(at);
    let text = if state.show_formulas() {
        state.formula_in_cell(at)?
    } else if look.as_ref().is_some_and(|l| l.hide_value) {
        return None;
    } else {
        state.display(at)?
    };
    // A date its format cannot show is as wide as its column.
    let unshown = matches!(value, CellValue::Number(_)) && text.starts_with("###");
    if text.is_empty() || unshown {
        return None;
    }
    let style = state.style_at(at);
    let runs = state.book.rich_text(state.sheet(), at);
    let whole = turned::whole_text(&text, runs.filter(|_| !state.show_formulas()), &style);
    let scale = state.col_scale();
    let digit = styling::device_digit(&style, scale);

    let mut letters: Vec<(char, f32)> = Vec::new();
    let (mut line, mut overhang, mut drawn) = (0.0_f32, 0.0_f32, 0.);
    for piece in rich::pieces(&whole, &style) {
        let high = rich::raised(styling::device_line(&piece.style, scale), piece.script);
        line = line.max(metrics::round(high));
        overhang = overhang.max(styling::device_overhang(&piece.style, scale));
        styling::device_advances(&piece.text, &piece.drawn(), scale, &mut letters);
        drawn += styling::styled_text_width(window, &piece.text, &piece.drawn());
    }
    let width: f32 = letters.iter().map(|l| l.1).sum();
    let wraps = style.wraps() && matches!(value, CellValue::Text(_));
    // Only a height somebody set holds upright lines to it: any other
    // grows with them.
    let row = state.row_height_setting(at.row).filter(|h| h.custom);
    let row = row.map(|h| metrics::round(h.points * metrics::PX_PER_POINT * scale));
    match style.turn() {
        Rotation::Stacked => {
            let columns = match row.filter(|_| wraps) {
                Some(row) => {
                    let tall = (row / line).floor() as usize;
                    zcel_core::turned::stack_columns(&text, tall).len()
                }
                None => 1,
            };
            Some(metrics::upright_col_px(
                columns,
                line + overhang,
                digit,
                true,
            ))
        }
        Rotation::Degrees(90 | -90) => {
            let lines = match row.filter(|_| wraps) {
                Some(row) => {
                    let room = row - 2. * metrics::turned_pad(digit) - 2.;
                    metrics::broken(&letters, room).0
                }
                None => 1,
            };
            Some(metrics::upright_col_px(
                lines,
                line + overhang,
                digit,
                false,
            ))
        }
        Rotation::Degrees(degrees) => {
            let across = metrics::turned_across(degrees, width, line, overhang);
            Some(metrics::fitted_col_px(across, digit))
        }
        Rotation::None => {
            let beside = (f32::from(style.indent) * (INDENT * scale).floor())
                + f32::from(style.lead) * scale
                + button_room(state, at, &style, value, scale)
                + look
                    .filter(|l| l.icon.is_some())
                    .map_or(0., |_| (ICON * scale).floor());
            let excels = |width: f32| metrics::fitted_col_px(width + 2. * overhang + beside, digit);
            if wraps {
                // As wide as the widest of the lines it has now, and never
                // too narrow for a word.
                let now = state.col_width(at.col) / state.zoom() * scale;
                let words = letters.split(|(c, _)| c.is_whitespace());
                let word = words
                    .map(|w| w.iter().map(|l| l.1).sum())
                    .fold(0., f32::max);
                let room = (now - excels(0.) + 2.).max(word);
                return Some(excels(metrics::broken(&letters, room).1));
            }
            // zcel's letters are not whole pixels wide: where they come
            // out wider than Excel's a number must not turn into `###`.
            let own = drawn / styling::zoom() * scale + CELL_CHROME * scale + beside;
            Some(excels(width).max(own.ceil()))
        }
    }
}

/// What the filter button in `at`, if it has one, keeps free beside text
/// on its side: nothing at the left, and as much on both sides of text in
/// the middle.
fn button_room(
    state: &GridState,
    at: CellRef,
    style: &CellStyle,
    value: &CellValue,
    scale: f32,
) -> f32 {
    let has_button = state.filters_on_sheet().into_iter().any(|(_, filter)| {
        filter.header_row() == at.row
            && (filter.range.start.col..=filter.range.end.col).contains(&at.col)
            && !filter.buttonless.contains_key(&at.col)
    });
    let sides = match (style.h_align, value) {
        _ if !has_button => 0.,
        (HAlign::Right, _) | (HAlign::General, CellValue::Number(_)) => 0.,
        (HAlign::Center | HAlign::CenterAcross | HAlign::Distributed, _)
        | (HAlign::General, CellValue::Bool(_) | CellValue::Error(_)) => 2.,
        _ => 1.,
    };
    sides * (FILTER_BUTTON * scale).round()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbook::Workbook;
    use gpui::TestAppContext;
    use zcel_core::{Book, CellRange, FontSize, StylePatch};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The width of a column fitted to `text` in A1 with `patch` on it,
    /// after `change`.
    fn fitted(
        cx: &mut TestAppContext,
        text: &str,
        patch: StylePatch,
        change: impl FnOnce(&mut Book),
    ) -> Option<f32> {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        book.set_input(sheet, at("A1"), text).unwrap();
        book.set_style(sheet, CellRange::single(at("A1")), patch);
        change(&mut book);
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        wb.update_in(vcx, |wb, window, _| wb.fitted_width(0, window))
    }

    #[gpui::test]
    fn a_column_is_fitted_to_its_cells_own_fonts(cx: &mut TestAppContext) {
        let plain = StylePatch::default;
        let text = "Quarterly turnover";
        let mut width = |patch| fitted(cx, text, patch, |_| ()).unwrap();
        let level = width(plain());
        let large = width(StylePatch {
            font_size: Some(Some(FontSize::from_points(22.))),
            ..plain()
        });
        assert!((1.8..2.2).contains(&(large / level)), "{large} {level}");
        let indented = width(StylePatch {
            indent: Some(3),
            h_align: Some(HAlign::Left),
            ..plain()
        });
        // Three steps of nine, on a screen of two pixels to one.
        assert_eq!(indented - level, 54.);
        // Upright text needs the height of its line, slanted text its
        // slant.
        let turned = |degrees| StylePatch {
            rotation: Some(Rotation::Degrees(degrees)),
            ..plain()
        };
        let (up, slant) = (width(turned(90)), width(turned(60)));
        assert!(up < level / 3., "{up} {level}");
        assert!(up < slant && slant < level, "{up} {slant} {level}");
    }

    #[gpui::test]
    fn what_takes_no_room_leaves_the_column_as_it_is(cx: &mut TestAppContext) {
        let plain = StylePatch::default;
        let long = "A text as long as a line";
        let alone = fitted(cx, long, plain(), |_| ()).unwrap();
        // Merged across columns it belongs to none of them.
        let merged = |to: &'static str| {
            move |book: &mut Book| {
                let sheet = book.first_sheet();
                book.merge(sheet, CellRange::new(at("A1"), at(to))).unwrap();
            }
        };
        assert_eq!(fitted(cx, long, plain(), merged("B1")), None);
        assert_eq!(fitted(cx, long, plain(), merged("A2")), Some(alone));
        assert_eq!(fitted(cx, "=\"\"", plain(), |_| ()), None);
        assert_eq!(fitted(cx, "", plain(), |_| ()), None);
        // A hidden row counts.
        let hidden = fitted(cx, long, plain(), |book| {
            let sheet = book.first_sheet();
            book.set_row_hidden(sheet, 0, true);
        });
        assert_eq!(hidden, Some(alone));
    }
}
