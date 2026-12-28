//! Drawing text in formatting runs. Each run is drawn in its own font,
//! size and colour, raised or lowered for super- and subscripts, on a
//! shared baseline. Wrapped text is broken into lines here, each run
//! measured in its own size, and each line is as tall as its tallest run,
//! as in Excel; the row's height comes from the same lines.

use std::borrow::Cow;

use gpui::{Div, SharedString, Window, div, prelude::*, px};
use zcel_core::{
    CellRef, CellStyle, CellValue, FontSize, HAlign, RichText, RunFont, Script, TextRun, VertAlign,
    format_general,
};

use super::{Workbook, styling};

/// How much smaller a raised or lowered run is drawn, as Excel does.
const SCRIPT_SCALE: f32 = 0.7;
/// How far a superscript's baseline rises and a subscript's falls, as a
/// share of the run's font size: Excel's pictures of Calibri 11 at 150%
/// (a 22-pixel font) raise a superscript 11 pixels and lower a subscript
/// 4.
const SUPER_RISE: f32 = 0.5;
const SUB_DROP: f32 = 0.18;
/// How much taller a raised or lowered run makes its line, as a share of
/// the run's line: Excel fits a row of Calibri 11 with a superscript to
/// 16.5 points where plain text takes 14.5, and one of 18 points to 26.5
/// where plain takes 23.5.
const SCRIPT_EXTRA: f32 = 0.15;

impl Workbook {
    /// The runs `cell` is drawn in, when it holds rich text and the sheet
    /// is not showing formulas.
    ///
    /// A cell whose whole font is a superscript or subscript draws as one
    /// run of it: Excel raises and shrinks its text exactly as it does a
    /// run's.
    pub(super) fn shown_rich(&self, cell: CellRef) -> Option<Cow<'_, RichText>> {
        if self.state.show_formulas() {
            return None;
        }
        if let Some(rich) = self.state.book.rich_text(self.state.sheet(), cell) {
            return Some(Cow::Borrowed(rich));
        }
        let style = self.state.style_at(cell);
        let vert_align = match style.script {
            // Justified and distributed text is laid out here too, which
            // spreads its lines.
            Script::None if spreads(&style) => {
                return match &*self.shown_value(cell)? {
                    CellValue::Text(text) => Some(Cow::Owned(plain_text(text))),
                    _ => None,
                };
            }
            Script::None => return None,
            Script::Superscript => VertAlign::Superscript,
            Script::Subscript => VertAlign::Subscript,
        };
        let text = match &*self.shown_value(cell)? {
            CellValue::Number(n) => match self.state.format_at(cell) {
                Some(format) => format.format_in(*n, self.state.book.date_system()),
                None => format_general(*n),
            },
            other => self.state.value_text(other),
        };
        Some(Cow::Owned(script_text(text, &style, vert_align)))
    }
}

/// Whether the lines of text in a cell are spread to both its edges.
pub(super) fn spreads(style: &CellStyle) -> bool {
    matches!(style.h_align, HAlign::Justify | HAlign::Distributed)
}

/// `text` as one run in the cell's font.
pub(super) fn plain_text(text: &str) -> RichText {
    RichText {
        runs: vec![TextRun {
            text: text.to_owned(),
            font: None,
        }],
        ..RichText::default()
    }
}

/// `text` as one run in the cell's font, raised or lowered.
fn script_text(text: String, style: &CellStyle, vert_align: VertAlign) -> RichText {
    RichText {
        runs: vec![TextRun {
            text,
            font: Some(RunFont {
                bold: style.bold,
                italic: style.italic,
                underline: style.underline,
                strikethrough: style.strikethrough,
                vert_align,
                ..RunFont::default()
            }),
        }],
        ..RichText::default()
    }
}

/// The style a run is drawn in, over its cell's.
pub(super) fn run_style(font: Option<&RunFont>, style: &CellStyle) -> CellStyle {
    font.map_or(*style, |f| f.over(style))
}

/// A run's style shrunk for a super- or subscript.
pub(super) fn script_style(style: &CellStyle) -> CellStyle {
    let points = style
        .font_size
        .map_or_else(super::styling::default_points, FontSize::points);
    CellStyle {
        font_size: Some(FontSize::from_points(points * SCRIPT_SCALE)),
        ..*style
    }
}

/// Text in one run's style on a line.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Piece {
    pub text: String,
    /// The run's style, at its own size (a script is drawn smaller).
    pub style: CellStyle,
    pub script: VertAlign,
}

impl Piece {
    /// The style the piece is drawn and measured in.
    pub(super) fn drawn(&self) -> CellStyle {
        match self.script {
            VertAlign::Baseline => self.style,
            _ => script_style(&self.style),
        }
    }
}

/// A line of runs, its height in pixels, and whether its paragraph ends
/// with it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Line {
    pub pieces: Vec<Piece>,
    pub height: f32,
    pub ends: bool,
}

/// What lays out rich text: the width of text drawn in a style, and the
/// height of a line of a style, in pixels.
pub(super) trait Measure {
    fn width(&mut self, text: &str, style: &CellStyle) -> f32;
    fn line(&self, style: &CellStyle) -> f32;
}

/// The window's text system, at the grid's zoom.
pub(super) struct WindowMeasure<'a>(pub &'a Window);

impl Measure for WindowMeasure<'_> {
    fn width(&mut self, text: &str, style: &CellStyle) -> f32 {
        styling::styled_text_width(self.0, text, style)
    }

    fn line(&self, style: &CellStyle) -> f32 {
        styling::line_px(style)
    }
}

/// The height of a line `line` high whose text is raised or lowered.
pub(super) fn raised(line: f32, script: VertAlign) -> f32 {
    match script {
        VertAlign::Baseline => line,
        _ => line * (1. + SCRIPT_EXTRA),
    }
}

/// How far below its line's baseline a run of `size` pixels has its own.
pub(super) fn script_shift(size: f32, script: VertAlign) -> f32 {
    match script {
        VertAlign::Baseline => 0.,
        VertAlign::Superscript => -size * SUPER_RISE,
        VertAlign::Subscript => size * SUB_DROP,
    }
}

/// A cell's plain `text` in runs: one, raised or lowered as the cell's
/// font is.
pub(super) fn cell_text(text: &str, style: &CellStyle) -> RichText {
    match style.script {
        Script::None => plain_text(text),
        Script::Superscript => script_text(text.to_owned(), style, VertAlign::Superscript),
        Script::Subscript => script_text(text.to_owned(), style, VertAlign::Subscript),
    }
}

/// How tall a line of these pieces is: its tallest run, a raised or
/// lowered one a little taller; an empty line is a line of the cell's
/// font.
pub(super) fn line_height(pieces: &[Piece], style: &CellStyle, m: &dyn Measure) -> f32 {
    pieces
        .iter()
        .map(|p| raised(m.line(&p.style), p.script))
        .fold(None, |max: Option<f32>, h| {
            Some(max.map_or(h, |m| m.max(h)))
        })
        .unwrap_or_else(|| m.line(style))
}

/// Lays `rich` out in lines no wider than `width` pixels, breaking after
/// spaces and at line breaks, and inside a word only when the word alone
/// is wider than the line. Without a width it is one line.
pub(super) fn lay_out(
    rich: &RichText,
    style: &CellStyle,
    width: Option<f32>,
    m: &mut dyn Measure,
) -> Vec<Line> {
    // Words, each with the spaces after it, as pieces; `None` is a break.
    let mut words: Vec<Option<Vec<Piece>>> = vec![Some(Vec::new())];
    let mut in_spaces = false;
    for run in &rich.runs {
        let style = run_style(run.font.as_ref(), style);
        let script = run
            .font
            .as_ref()
            .map_or(VertAlign::Baseline, |f| f.vert_align);
        for c in run.text.chars() {
            if c == '\n' && width.is_some() {
                words.push(None);
                words.push(Some(Vec::new()));
                in_spaces = false;
                continue;
            }
            let space = c.is_whitespace();
            if !space && in_spaces {
                words.push(Some(Vec::new()));
            }
            in_spaces = space;
            let word = words
                .last_mut()
                .and_then(Option::as_mut)
                .expect("a word is open");
            match word.last_mut() {
                Some(p) if p.style == style && p.script == script => p.text.push(c),
                _ => word.push(Piece {
                    text: c.to_string(),
                    style,
                    script,
                }),
            }
        }
    }
    let mut lines: Vec<Vec<Piece>> = vec![Vec::new()];
    // The lines that end a paragraph: the last, and those at a break.
    let mut ends = Vec::new();
    let mut x = 0.;
    let push = |line: &mut Vec<Piece>, piece: Piece| match line.last_mut() {
        Some(p) if p.style == piece.style && p.script == piece.script => {
            p.text.push_str(&piece.text);
        }
        _ => line.push(piece),
    };
    for word in words {
        let Some(word) = word else {
            ends.push(lines.len() - 1);
            lines.push(Vec::new());
            x = 0.;
            continue;
        };
        if word.is_empty() {
            continue;
        }
        let widths: Vec<f32> = word.iter().map(|p| m.width(&p.text, &p.drawn())).collect();
        let full: f32 = widths.iter().sum();
        // Spaces at a line's end may run past the edge.
        let trailing = {
            let last = word.last().expect("not empty");
            let kept = last.text.trim_end();
            widths.last().copied().unwrap_or(0.) - m.width(kept, &last.drawn())
        };
        let Some(width) = width else {
            for p in word {
                push(lines.last_mut().expect("a line"), p);
            }
            continue;
        };
        let line = lines.last().expect("a line");
        if !line.is_empty() && x + full - trailing > width {
            lines.push(Vec::new());
            x = 0.;
        }
        if full - trailing <= width || !lines.last().expect("a line").is_empty() {
            for p in word {
                push(lines.last_mut().expect("a line"), p);
            }
            x += full;
            continue;
        }
        // A word wider than the line breaks where it reaches the edge.
        for p in word {
            for c in p.text.chars() {
                let w = m.width(&c.to_string(), &p.drawn());
                let line = lines.last_mut().expect("a line");
                if !line.is_empty() && x + w > width && !c.is_whitespace() {
                    lines.push(Vec::new());
                    x = 0.;
                }
                push(
                    lines.last_mut().expect("a line"),
                    Piece {
                        text: c.to_string(),
                        ..p.clone()
                    },
                );
                x += w;
            }
        }
    }
    ends.push(lines.len() - 1);
    lines
        .into_iter()
        .enumerate()
        .map(|(i, pieces)| Line {
            height: line_height(&pieces, style, m),
            pieces,
            ends: ends.contains(&i),
        })
        .collect()
}

/// The height rich text needs in a cell: wrapped at `width` pixels, or on
/// one line without. As in Excel, that is its lines and nothing more.
pub(super) fn rich_height(
    rich: &RichText,
    style: &CellStyle,
    width: Option<f32>,
    m: &mut dyn Measure,
) -> f32 {
    lay_out(rich, style, width, m)
        .iter()
        .map(|l| l.height)
        .sum::<f32>()
}

/// The style text in a run's `style` is measured in: smaller for a
/// super- or subscript.
pub(super) fn drawn_style(style: &CellStyle, script: VertAlign) -> CellStyle {
    match script {
        VertAlign::Baseline => *style,
        _ => script_style(style),
    }
}

/// `el` with its text drawn in a run's `style`, smaller and raised or
/// lowered for a script. Every attribute is set, so the run does not take
/// what an element around it sets.
pub(super) fn run_text(el: Div, style: &CellStyle, script: VertAlign) -> Div {
    let el = styling::styled_text(el, style)
        .when(!style.bold, |d| d.font_weight(gpui::FontWeight::NORMAL))
        .when(!style.italic, |d| d.not_italic());
    let size = styling::font_px(style);
    match script {
        VertAlign::Baseline => el,
        script => el
            .text_size(px(size * SCRIPT_SCALE))
            .relative()
            .top(px(script_shift(size, script))),
    }
}

/// Pieces on one line, each in its own font, on a shared baseline.
fn pieces_row(pieces: &[Piece]) -> Div {
    div().flex().items_baseline().whitespace_nowrap().children(
        pieces
            .iter()
            .map(|p| run_text(div(), &p.style, p.script).child(SharedString::from(p.text.clone()))),
    )
}

/// The words of a line's pieces, without the spaces between them.
fn words(pieces: &[Piece]) -> Vec<Vec<Piece>> {
    let mut words = vec![Vec::new()];
    for piece in pieces {
        for (i, part) in piece.text.split(char::is_whitespace).enumerate() {
            if i > 0 {
                words.push(Vec::new());
            }
            if !part.is_empty() {
                let word: &mut Vec<Piece> = words.last_mut().expect("a word");
                word.push(Piece {
                    text: part.to_owned(),
                    ..piece.clone()
                });
            }
        }
    }
    words.retain(|w| !w.is_empty());
    words
}

/// Text in runs on one line, each in its own font.
pub(super) fn rich_line(rich: &RichText, style: &CellStyle) -> Div {
    pieces_row(&pieces(rich, style))
}

/// The runs of `rich` as pieces of one line.
pub(super) fn pieces(rich: &RichText, style: &CellStyle) -> Vec<Piece> {
    rich.runs
        .iter()
        .filter(|r| !r.text.is_empty())
        .map(|r| Piece {
            text: r.text.clone(),
            style: run_style(r.font.as_ref(), style),
            script: r
                .font
                .as_ref()
                .map_or(VertAlign::Baseline, |f| f.vert_align),
        })
        .collect()
}

/// Text in runs wrapped at `width` pixels, each line as tall as its
/// tallest run and placed across as the cell's alignment says.
pub(super) fn rich_block(rich: &RichText, style: &CellStyle, width: f32, window: &Window) -> Div {
    let lines = lay_out(rich, style, Some(width), &mut WindowMeasure(window));
    div()
        .w_full()
        .flex()
        .flex_col()
        .children(lines.iter().map(|line| {
            let row = div().h(px(line.height)).flex().items_end();
            // Justified lines reach both edges but for a paragraph's last;
            // distributed ones all do.
            if spreads(style) && (style.h_align == HAlign::Distributed || !line.ends) {
                let words = words(&line.pieces);
                if words.len() > 1 {
                    let words = words.iter().map(|w| pieces_row(w));
                    return row.w_full().justify_between().children(words);
                }
            }
            let row = match style.h_align {
                HAlign::Center | HAlign::Distributed | HAlign::CenterAcross => row.justify_center(),
                HAlign::Right => row.justify_end(),
                HAlign::General | HAlign::Left | HAlign::Justify | HAlign::Fill => {
                    row.justify_start()
                }
            };
            row.child(pieces_row(&line.pieces))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::DEFAULT_FONT_POINTS;

    /// Every character 7 pixels wide at 11 points, in proportion at other
    /// sizes; a line 20 pixels at 11 points.
    struct Fixed;

    fn points(style: &CellStyle) -> f32 {
        style
            .font_size
            .map_or(DEFAULT_FONT_POINTS, FontSize::points)
    }

    impl Measure for Fixed {
        fn width(&mut self, text: &str, style: &CellStyle) -> f32 {
            text.chars().count() as f32 * 7. * points(style) / 11.
        }

        fn line(&self, style: &CellStyle) -> f32 {
            20. * points(style) / 11.
        }
    }

    fn run(text: &str, size: Option<f32>, script: VertAlign) -> TextRun {
        TextRun {
            text: text.to_owned(),
            font: (size.is_some() || script != VertAlign::Baseline).then(|| RunFont {
                size: size.map(FontSize::from_points),
                vert_align: script,
                ..RunFont::default()
            }),
        }
    }

    fn rich(runs: Vec<TextRun>) -> RichText {
        RichText {
            runs,
            phonetic: String::new(),
        }
    }

    fn texts(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.pieces.iter().map(|p| p.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn justified_lines_are_spread_by_words_but_for_a_paragraphs_last() {
        let text = plain_text("one two three four\nfive");
        let lines = lay_out(&text, &CellStyle::default(), Some(110.), &mut Fixed);
        assert_eq!(texts(&lines), ["one two three ", "four", "five"]);
        let ends: Vec<bool> = lines.iter().map(|l| l.ends).collect();
        assert_eq!(ends, [false, true, true]);
        // A word in two runs stays together.
        let runs = rich(vec![
            run("on", None, VertAlign::Baseline),
            run("e  two ", Some(11.), VertAlign::Superscript),
        ]);
        let line = &lay_out(&runs, &CellStyle::default(), None, &mut Fixed)[0];
        let words = words(&line.pieces);
        let lengths: Vec<usize> = words.iter().map(Vec::len).collect();
        assert_eq!(lengths, [2, 1]);
    }

    #[test]
    fn a_larger_run_makes_its_line_taller_and_takes_more_room() {
        let style = CellStyle::default();
        let plain = rich(vec![run("one two three four", None, VertAlign::Baseline)]);
        // 7 pixels a character: "one two three " ends at 98, "four" would
        // end at 126.
        let lines = lay_out(&plain, &style, Some(110.), &mut Fixed);
        assert_eq!(texts(&lines), ["one two three ", "four"]);
        assert_eq!(
            lines.iter().map(|l| l.height).collect::<Vec<_>>(),
            [20., 20.]
        );
        // "three" in 22 points is twice as wide: it goes to a line of its
        // own, twice as tall, as Excel's rows grow by the line with the
        // larger run.
        let big = rich(vec![
            run("one two ", None, VertAlign::Baseline),
            run("three", Some(22.), VertAlign::Baseline),
            run(" four", None, VertAlign::Baseline),
        ]);
        let lines = lay_out(&big, &style, Some(110.), &mut Fixed);
        assert_eq!(texts(&lines), ["one two ", "three four"]);
        assert_eq!(
            lines.iter().map(|l| l.height).collect::<Vec<_>>(),
            [20., 40.]
        );
        assert_eq!(rich_height(&big, &style, Some(110.), &mut Fixed), 60.);
        // Unwrapped, one line as tall as the larger run.
        assert_eq!(rich_height(&big, &style, None, &mut Fixed), 40.);
    }

    #[test]
    fn scripts_are_smaller_and_their_line_a_little_taller() {
        let style = CellStyle::default();
        let mc2 = rich(vec![
            run("E = mc", None, VertAlign::Baseline),
            run("2", None, VertAlign::Superscript),
        ]);
        let lines = lay_out(&mc2, &style, None, &mut Fixed);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].height, 20. * (1. + SCRIPT_EXTRA));
        let two = &lines[0].pieces[1];
        assert!((Fixed.width(&two.text, &two.drawn()) - 7. * SCRIPT_SCALE).abs() < 0.01);
        // Beside a run large enough, a script adds nothing, as Excel's
        // row of 18 points with a superscript in 11 is as tall as 18 alone.
        let beside = rich(vec![
            run("x", None, VertAlign::Baseline),
            run("2", None, VertAlign::Superscript),
            run(" big", Some(18.), VertAlign::Baseline),
        ]);
        let lines = lay_out(&beside, &style, None, &mut Fixed);
        assert_eq!(lines[0].height, 20. * 18. / 11.);
        // A word across runs stays whole: "H2O" does not break at the 2.
        let water = rich(vec![
            run("H", None, VertAlign::Baseline),
            run("2", None, VertAlign::Subscript),
            run("O is water", None, VertAlign::Baseline),
        ]);
        let lines = lay_out(&water, &style, Some(40.), &mut Fixed);
        assert_eq!(texts(&lines), ["H2O is ", "water"]);
        assert!(lines[0].height > lines[1].height);
    }

    #[test]
    fn long_words_break_inside_and_line_breaks_start_lines() {
        let style = CellStyle::default();
        let long = rich(vec![run("abcdefghij\nxy", None, VertAlign::Baseline)]);
        let lines = lay_out(&long, &style, Some(30.), &mut Fixed);
        assert_eq!(texts(&lines), ["abcd", "efgh", "ij", "xy"]);
        let blank = rich(vec![run("a\n\nb", Some(22.), VertAlign::Baseline)]);
        let heights: Vec<f32> = lay_out(&blank, &style, Some(100.), &mut Fixed)
            .iter()
            .map(|l| l.height)
            .collect();
        assert_eq!(heights, [40., 20., 40.], "an empty line is the cell's");
    }

    /// Measures lines as the grid's rule for them gives them on a screen
    /// at 150%, in that screen's pixels, of which two are a point.
    struct GridLines;

    impl Measure for GridLines {
        fn width(&mut self, text: &str, style: &CellStyle) -> f32 {
            Fixed.width(text, style)
        }

        fn line(&self, style: &CellStyle) -> f32 {
            use crate::state::metrics::{FontMetrics, row_px};
            let points = style.font_size.map_or(11., zcel_core::FontSize::points);
            row_px(FontMetrics::CALIBRI, points, 2.)
        }
    }

    /// Excel fitted the rows of `rich-runs.xlsx` to runs of other sizes,
    /// raised and lowered, on a screen at 150%, where a plain row is 14.5
    /// points. Each one-line row of zcel's, by the same rule on such a
    /// screen, is as tall as Excel's to within 4%.
    #[test]
    fn one_line_rows_grow_with_their_runs_as_excels_do() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../zcel_io/tests/fixtures/excel-oracle/rich-runs.xlsx");
        let book = zcel_io::load(&path).unwrap().book;
        let sheet = book.first_sheet();
        for row in [1, 2, 3, 4, 5, 11, 12] {
            let at = CellRef::new(row, 0);
            // "only 16" is one run, which Excel keeps as the cell's font.
            let excel = book.row_height(sheet, row).unwrap().points;
            let style = book.style_at(sheet, at);
            let zcel = match book.rich_text(sheet, at) {
                Some(rich) => rich_height(rich, &style, None, &mut GridLines),
                None => GridLines.line(&style),
            } / 2.;
            assert!(
                (zcel / excel - 1.).abs() < 0.04,
                "row {}: zcel {zcel:.3}, Excel {excel:.3}",
                row + 1
            );
        }
    }

    #[test]
    fn a_cell_in_superscript_draws_as_one_raised_run_in_its_font() {
        let style = CellStyle {
            bold: true,
            script: Script::Superscript,
            ..CellStyle::default()
        };
        let rich = script_text("2".into(), &style, VertAlign::Superscript);
        assert!(rich.has_tall_runs(), "its row is fitted as a script's is");
        let lines = lay_out(&rich, &style, None, &mut Fixed);
        let [line] = &lines[..] else {
            panic!("one line");
        };
        assert_eq!(line.pieces.len(), 1);
        assert_eq!(line.pieces[0].script, VertAlign::Superscript);
        assert!(line.pieces[0].style.bold, "the run keeps the cell's font");
    }
}
