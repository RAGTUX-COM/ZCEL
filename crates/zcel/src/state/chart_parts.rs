//! The part of the selected chart that is selected: the chart area, a
//! title, an axis, the legend, a series, one of its points. A click picks
//! it, the arrow keys walk from one to the next, Esc steps out of it and
//! Delete takes it out of the chart, one undoable step.
//!
//! Which parts a chart has, and in what order the Chart Elements box
//! lists them, is asked of the layout with a rough measure of its text;
//! the window, which measures text as it is drawn, says where they are.

use std::sync::Arc;

use zcel_core::DrawingId;
use zcel_core::chart::look::{Family, Lettering};
use zcel_core::chart::{self, Boxed, Chart, Dash, Face, FormatEdit, Ink, Part, Parts, Step, Takes};
use zcel_core::shape::color::{ColorBase, Rgba, ShapeColor};
use zcel_io::shapes::{LetterEdit, ShapeEdit};

use super::{Direction, GridState};

/// A chart's parts with what they were laid out for: the book's
/// revision, the chart and its size.
pub(super) type PartsFor = ((u64, DrawingId, u32, u32), Arc<Parts>);

impl GridState {
    /// The chart whose parts can be selected: the one drawing selected,
    /// alone.
    fn chart_alone(&self) -> Option<(DrawingId, Arc<Chart>)> {
        let chart = self.selected_chart()?;
        (self.selected_drawings().len() == 1).then_some(chart)
    }

    /// The part of the selected chart that is selected; `None` when the
    /// chart is selected as a whole, or no chart is.
    pub fn chart_part(&self) -> Option<Part> {
        let (id, _) = self.chart_alone()?;
        self.chart_part.filter(|(of, _)| *of == id).map(|(_, p)| p)
    }

    /// Selects `part` of the selected chart, or with `None` the chart as
    /// a whole.
    pub fn select_chart_part(&mut self, part: Option<Part>) {
        self.chart_part = match (self.chart_alone(), part) {
            (Some((id, _)), Some(part)) => Some((id, part)),
            _ => None,
        };
    }

    /// A click on the selected chart where its layout has `hit`: a group
    /// first (a series, the legend, a series' labels), its member there
    /// once the group is selected.
    pub fn click_chart_part(&mut self, hit: Option<Part>) {
        let part = hit.map(|hit| Parts::clicked(self.chart_part(), hit));
        self.select_chart_part(part);
    }

    /// Selects again `held`, the part that was selected before a step was
    /// undone or redone, when the selected chart still has it.
    pub(super) fn hold_chart_part(&mut self, held: Option<Part>) {
        let has = |part: &Part| self.chart_alone().is_some_and(|(_, c)| c.has_part(*part));
        let part = held.filter(has);
        self.select_chart_part(part);
    }

    /// The parts of the selected chart as the Chart Elements box lists
    /// them. Its text is measured roughly, which tells which parts there
    /// are, not where to the pixel.
    pub fn chart_parts(&self) -> Option<Arc<Parts>> {
        let (id, chart) = self.chart_alone()?;
        let drawing = self.book.drawing(self.sheet, id)?;
        let rect = self.anchor_rect(&drawing.anchor);
        let key = (self.revision, id, rect.w as u32, rect.h as u32);
        if let Some((cached, parts)) = &*self.chart_parts.borrow()
            && *cached == key
        {
            return Some(parts.clone());
        }
        let data = self.book.chart_data(self.sheet, &chart);
        let measure = |text: &str, size: f32, _: Face| text.chars().count() as f32 * size * 0.5;
        let size = (rect.w, rect.h);
        let parts = Arc::new(chart::parts::parts(&chart, &data, size, &measure));
        *self.chart_parts.borrow_mut() = Some((key, parts.clone()));
        Some(parts)
    }

    /// The names the Chart Elements box lists for the selected chart, and
    /// which of them is selected: the chart area for the chart as a
    /// whole, a group for one of its members.
    pub fn chart_part_names(&self) -> (Vec<String>, Option<usize>) {
        let Some(parts) = self.chart_parts() else {
            return (Vec::new(), None);
        };
        let selected = self.chart_part().unwrap_or(Part::ChartArea);
        let listed = selected.group().unwrap_or(selected);
        let at = parts.listed().iter().position(|(p, _)| *p == listed);
        let names = parts.listed().iter().map(|(_, n)| n.clone()).collect();
        (names, at)
    }

    /// The name of the selected part, as the Chart Elements box shows it:
    /// that of a point or a legend entry too, which it does not list.
    pub fn chart_part_name(&self) -> Option<String> {
        let (_, chart) = self.chart_alone()?;
        let data = self.book.chart_data(self.sheet, &chart);
        let part = self.chart_part().unwrap_or(Part::ChartArea);
        Some(part.name(&chart, &data))
    }

    /// Selects the `n`th part the Chart Elements box lists.
    pub fn pick_chart_part(&mut self, n: usize) {
        if let Some(parts) = self.chart_parts()
            && let Some((part, _)) = parts.listed().get(n)
        {
            self.select_chart_part(Some(*part));
        }
    }

    /// An arrow key while a chart is selected: Up and Down go from part
    /// to part, Left and Right through the points of a series, the
    /// entries of the legend and the labels. Says whether a chart took
    /// the key.
    pub(super) fn walk_chart_part(&mut self, dir: Direction) -> bool {
        let Some(parts) = self.chart_parts() else {
            return false;
        };
        let step = match dir {
            Direction::Up => Step::Up,
            Direction::Down => Step::Down,
            Direction::Left => Step::Left,
            Direction::Right => Step::Right,
        };
        let from = self.chart_part().unwrap_or(Part::ChartArea);
        self.select_chart_part(Some(parts.walked(from, step)));
        true
    }

    /// Esc: out of the part selected, to the series from a point, to the
    /// plot area from a series, to the chart area from there, and then
    /// (`false`) out of the chart.
    pub fn leave_chart_part(&mut self) -> bool {
        if self.editor.is_some() {
            return false;
        }
        match self.chart_part().and_then(Part::outer) {
            Some(outer) => {
                self.select_chart_part(Some(outer));
                true
            }
            None => false,
        }
    }

    /// Esc: steps out of the part of a chart or the shape of a diagram that
    /// is selected, or ends what is going on ([`Self::cancel`]).
    pub fn escape(&mut self) {
        if !self.leave_chart_part() && !self.leave_diagram_node() {
            self.drop_offer();
            self.cancel();
        }
    }

    /// The part of the selected chart that commands format: the one
    /// selected, or the chart's area.
    pub(super) fn part_to_format(&self) -> Option<(DrawingId, Arc<Chart>, Part)> {
        let (id, chart) = self.chart_alone()?;
        Some((id, chart, self.chart_part().unwrap_or(Part::ChartArea)))
    }

    /// What Shape Fill, Shape Outline and the font commands can set on
    /// the part of the selected chart they format.
    pub fn chart_part_takes(&self) -> Takes {
        self.part_to_format()
            .map(|(_, chart, part)| chart.part_takes(part))
            .unwrap_or_default()
    }

    /// The text of the selected part of the chart, if it has text.
    pub fn chart_part_text(&self) -> Option<Lettering> {
        let (_, chart, part) = self.part_to_format()?;
        chart
            .part_takes(part)
            .text
            .then(|| chart.part_text(part))
            .flatten()
    }

    /// Formats the selected part of the chart as `edits` say, as one
    /// undoable step. Says whether any was made.
    pub fn format_chart_part(&mut self, edits: &[FormatEdit]) -> bool {
        let Some((_, _, part)) = self.part_to_format() else {
            return false;
        };
        self.set_on_chart(|chart| {
            let mut any = false;
            for edit in edits {
                any |= chart.format_part(part, edit);
            }
            any
        })
    }

    /// Makes `change` to the selected chart, as one undoable step, if it
    /// says it changed anything. Says so too.
    pub(super) fn set_on_chart(&mut self, change: impl FnOnce(&mut Chart) -> bool) -> bool {
        let Some((id, chart)) = self.chart_alone() else {
            return false;
        };
        if self.editor.is_some() || !self.may_change_drawings() || self.refuse_final() {
            return false;
        }
        let mut chart = (*chart).clone();
        change(&mut chart) && self.edit_chart(id, chart)
    }

    /// Puts a part of the selected chart, drawn in the box `from` of the
    /// chart laid out `size` pixels large, in the box `to`, as one
    /// undoable step.
    pub fn drop_chart_part(
        &mut self,
        part: Part,
        from: Boxed,
        to: Boxed,
        size: (f32, f32),
    ) -> bool {
        let Some((id, chart)) = self.chart_alone() else {
            return false;
        };
        if self.editor.is_some() || !self.may_change_drawings() || self.refuse_final() {
            return false;
        }
        let mut chart = (*chart).clone();
        chart.drop_part(part, from, to, size) && self.edit_chart(id, chart)
    }

    /// A colour picked for a part of a chart, as this book's theme shows
    /// it.
    pub(super) fn ink(&self, color: &ShapeColor) -> Ink {
        let seen = color.resolve(&self.book.theme().colors.colors, Rgba::BLACK);
        Ink {
            rgb: seen.rgb,
            alpha: seen.alpha,
            theme: matches!(color.base, ColorBase::Theme(_)).then(|| color.clone()),
        }
    }

    /// What a command on a shape's look is on a part of a chart, colours
    /// as this book's theme shows them. `None` for what a part has not
    /// got (arrow heads, effects).
    pub(super) fn part_edit(&self, edit: &ShapeEdit) -> Option<FormatEdit> {
        let ink = |color: &ShapeColor| self.ink(color);
        Some(match edit {
            ShapeEdit::Fill(color) => FormatEdit::Fill(color.as_ref().map(ink)),
            ShapeEdit::Line(color) => FormatEdit::Line(color.as_ref().map(ink)),
            ShapeEdit::LineWidth(points) => FormatEdit::Weight(*points as f32),
            ShapeEdit::LineDash(name) => FormatEdit::Dash(Dash::named(name)?),
            ShapeEdit::Letters(LetterEdit::Bold(on)) => FormatEdit::Bold(*on),
            ShapeEdit::Letters(LetterEdit::Italic(on)) => FormatEdit::Italic(*on),
            ShapeEdit::Letters(LetterEdit::Underline(on)) => FormatEdit::Underline(*on),
            ShapeEdit::Letters(LetterEdit::Family(name)) => FormatEdit::Family(Family::named(name)),
            ShapeEdit::Letters(LetterEdit::Size(points)) => FormatEdit::Size(*points as f32),
            ShapeEdit::Letters(LetterEdit::Color(Some(color))) => FormatEdit::Color(ink(color)),
            _ => return None,
        })
    }

    /// Makes commands on a shape's look (Shape Fill, Shape Outline, the
    /// font commands) to the part of the selected chart. `None` when no
    /// chart is selected alone, and they are for something else; else
    /// whether anything changed.
    pub(super) fn restyle_chart_part(&mut self, edits: &[ShapeEdit]) -> Option<bool> {
        let (_, chart, part) = self.part_to_format()?;
        let edits: Vec<FormatEdit> = edits.iter().filter_map(|e| self.part_edit(e)).collect();
        let takes = edits.iter().any(|e| {
            let mut tried = (*chart).clone();
            tried.format_part(part, e)
        });
        // With no part selected, what the chart's area does not take is
        // for the cells, as before.
        if !takes && self.chart_part().is_none() {
            return None;
        }
        Some(takes && self.format_chart_part(&edits))
    }

    /// Puts the selected part of the chart back as the chart's style has
    /// it, as one undoable step.
    pub fn reset_chart_part(&mut self) -> bool {
        let Some((id, chart, part)) = self.part_to_format() else {
            return false;
        };
        if self.editor.is_some() || !self.may_change_drawings() || self.refuse_final() {
            return false;
        }
        match zcel_io::chart_part_reset(&chart, part, &self.book, self.sheet) {
            Some(reset) if reset != *chart => self.edit_chart(id, reset),
            _ => false,
        }
    }

    /// Delete on a part of the selected chart: takes it out of the chart,
    /// one undoable step, and leaves the chart selected as a whole. Says
    /// whether a part took the key; the plot area takes it and stays.
    pub fn delete_chart_part(&mut self) -> bool {
        let (Some(part), Some((id, chart))) = (self.chart_part(), self.chart_alone()) else {
            return false;
        };
        // The chart area is the chart, which Delete deletes.
        if part == Part::ChartArea {
            return false;
        }
        // The key is taken, and nothing else goes by it.
        if !self.may_change_drawings() || self.refuse_final() {
            return true;
        }
        let mut chart = (*chart).clone();
        if chart.delete_part(part) && self.edit_chart(id, chart) {
            self.chart_part = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::chart::ChartType;
    use zcel_core::{Book, CellRef, DrawingKind};

    #[test]
    fn a_part_of_a_locked_chart_is_not_changed() {
        let mut s = charted();
        s.select_chart_part(Some(Part::Legend));
        let before = chart(&s);
        s.protect_sheet(zcel_core::SheetProtection::default(), "");
        let red = FormatEdit::Fill(Some(Ink::rgb(0xFF0000)));
        assert!(!s.format_chart_part(&[red]));
        assert!(!s.reset_chart_part());
        // The key does not delete the cells under the chart instead.
        assert!(s.delete_chart_part());
        assert_eq!(chart(&s), before);
    }

    /// Three months of two regions, charted, the chart selected.
    fn charted() -> GridState {
        let mut s = GridState::new(Book::new());
        s.set_viewport(800., 600.);
        for (r, row) in ["M N S", "Jan 1 2", "Feb 3 4", "Mar 5 6"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
            }
        }
        s.insert_chart(ChartType::Column).unwrap();
        s
    }

    fn chart(s: &GridState) -> Chart {
        match &s.book.drawings(s.sheet()).next().unwrap().kind {
            DrawingKind::Chart(chart) => (**chart).clone(),
            _ => panic!("a chart"),
        }
    }

    #[test]
    fn a_click_selects_a_series_and_then_its_point() {
        let mut s = charted();
        assert_eq!(s.chart_part(), None);
        assert_eq!(s.chart_part_name().as_deref(), Some("Chart Area"));
        let bar = Part::Point {
            series: 1,
            point: 2,
        };
        s.click_chart_part(Some(bar));
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        assert_eq!(s.chart_part_name().as_deref(), Some("Series \"S\""));
        s.click_chart_part(Some(bar));
        assert_eq!(s.chart_part(), Some(bar));
        assert_eq!(
            s.chart_part_name().as_deref(),
            Some("Series \"S\" Point \"Mar\"")
        );
        // The box lists the series of the point.
        let (names, at) = s.chart_part_names();
        assert_eq!(at.map(|n| names[n].as_str()), Some("Series \"S\""));
        // Another drawing selected, or none, and no part is.
        s.select_drawing(None);
        assert_eq!(s.chart_part(), None);
        assert_eq!(s.chart_part_names(), (Vec::new(), None));
    }

    #[test]
    fn the_box_lists_the_parts_and_picks_one() {
        let mut s = charted();
        let (names, at) = s.chart_part_names();
        assert_eq!(
            names,
            [
                "Chart Area",
                "Chart Title",
                "Horizontal (Category) Axis",
                "Legend",
                "Plot Area",
                "Vertical (Value) Axis",
                "Vertical (Value) Axis Major Gridlines",
                "Series \"N\"",
                "Series \"S\"",
            ]
        );
        assert_eq!(at, Some(0));
        s.pick_chart_part(3);
        assert_eq!(s.chart_part(), Some(Part::Legend));
        assert_eq!(s.chart_part_names().1, Some(3));
    }

    #[test]
    fn the_arrows_walk_the_parts_and_esc_steps_out() {
        let mut s = charted();
        let before = s.selected_drawing().unwrap().anchor;
        s.arrow(Direction::Down, false);
        assert_eq!(s.chart_part(), Some(Part::Title));
        s.arrow(Direction::Up, false);
        s.arrow(Direction::Up, false);
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.arrow(Direction::Right, false);
        let first = Part::Point {
            series: 1,
            point: 0,
        };
        assert_eq!(s.chart_part(), Some(first));
        // The chart stays where it is.
        assert_eq!(s.selected_drawing().unwrap().anchor, before);
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::PlotArea));
        s.escape();
        assert_eq!(s.chart_part(), Some(Part::ChartArea));
        s.escape();
        assert!(s.selected_drawing().is_none());
    }

    #[test]
    fn delete_takes_the_part_and_is_one_step() {
        let mut s = charted();
        s.select_chart_part(Some(Part::Legend));
        assert!(chart(&s).legend.is_some());
        s.clear_contents();
        assert!(chart(&s).legend.is_none());
        assert_eq!(s.chart_part(), None);
        assert!(s.selected_chart().is_some(), "the chart is still there");
        s.undo();
        assert!(chart(&s).legend.is_some());
        // A series goes as one step too.
        s.select_chart_part(Some(Part::Series(0)));
        s.clear_contents();
        assert_eq!(chart(&s).all_series().count(), 1);
        s.undo();
        assert_eq!(chart(&s).all_series().count(), 2);
        // The plot area cannot be deleted, and the chart is not deleted for
        // it.
        s.select_chart_part(Some(Part::PlotArea));
        s.clear_contents();
        assert_eq!(s.book.drawings(s.sheet()).count(), 1);
        assert_eq!(s.chart_part(), Some(Part::PlotArea));
        // The chart as a whole is deleted.
        s.select_chart_part(None);
        s.clear_contents();
        assert_eq!(s.book.drawings(s.sheet()).count(), 0);
    }

    /// What Excel does with the two keys, part by part: both take what is
    /// selected, a point its series, and none but the chart's area the
    /// chart.
    #[test]
    fn delete_and_backspace_take_what_excel_takes() {
        let point = Part::Point {
            series: 0,
            point: 1,
        };
        let grid = Part::Gridlines {
            axis: 1,
            minor: false,
        };
        for key in [GridState::delete, GridState::backspace] {
            for part in [
                Part::Legend,
                Part::Title,
                Part::Axis(0),
                Part::Axis(1),
                grid,
                Part::Series(1),
                point,
                Part::LegendEntry(0),
            ] {
                let mut s = charted();
                let (id, chart_was) = s.selected_chart().unwrap();
                let mut titled = (*chart_was).clone();
                titled.title = Some(zcel_core::chart::Source::text("Sales"));
                assert!(s.edit_chart(id, titled));
                let (was, steps) = (chart(&s), s.undo.len());
                s.select_chart_part(Some(part));
                key(&mut s);
                assert_eq!(s.drawings().count(), 1, "{part:?}");
                assert_ne!(chart(&s), was, "{part:?}");
                assert_eq!(s.chart_part(), None);
                assert!(s.selected_chart().is_some());
                assert_eq!(s.undo.len(), steps + 1);
                s.undo();
                assert_eq!(chart(&s), was, "{part:?}");
            }
            let mut s = charted();
            s.select_chart_part(Some(point));
            key(&mut s);
            assert_eq!(chart(&s).all_series().count(), 1);
            s.select_chart_part(Some(Part::PlotArea));
            let was = chart(&s);
            key(&mut s);
            assert_eq!((chart(&s), s.chart_part()), (was, Some(Part::PlotArea)));
            s.select_chart_part(Some(Part::ChartArea));
            key(&mut s);
            assert_eq!(s.drawings().count(), 0);
        }
    }

    #[test]
    fn shape_fill_and_outline_format_the_part_selected_as_one_step() {
        use zcel_core::chart::look::Paint;
        use zcel_core::shape::color::ShapeColor;
        let mut s = charted();
        // With no part selected they are for the chart's area.
        assert!(s.chart_part_takes().fill);
        assert!(s.edit_shapes(&[ShapeEdit::Fill(Some(ShapeColor::rgb(0xFF_0000)))]));
        assert_eq!(chart(&s).look().area.fill.color(0), Some(0xFF_0000));
        s.undo();
        assert_ne!(chart(&s).look().area.fill.color(0), Some(0xFF_0000));
        // A series takes a fill and an outline, its bars drawn so.
        s.select_chart_part(Some(Part::Series(1)));
        let edits = [
            ShapeEdit::Fill(Some(ShapeColor::rgb(0x00_B050))),
            ShapeEdit::Line(Some(ShapeColor::rgb(0x00_00FF))),
            ShapeEdit::LineWidth(3.),
            ShapeEdit::LineDash("sysDash"),
        ];
        assert!(s.edit_shapes(&edits));
        let made = chart(&s);
        let (plot, at) = made.series_at(1).unwrap();
        assert_eq!(made.plots[plot].series[at].fill, Some(0x00_B050));
        let body = &made
            .look()
            .series
            .iter()
            .find(|l| l.index == 1 && l.point.is_none())
            .unwrap()
            .body;
        assert!(matches!(body.fill, Paint::Solid(shade) if shade.rgb == 0x00_B050));
        let line = body.line.unwrap();
        assert_eq!(
            (line.shade.rgb, line.width, line.dash),
            (0xFF, 4., Some((3., 1.)))
        );
        // The part stays selected, and all of it was one step.
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.undo();
        assert_eq!(chart(&s).formats, Vec::new());
        // Undone, the part is still the one selected.
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.redo();
        assert_eq!(s.chart_part(), Some(Part::Series(1)));
        s.undo();
        // Gridlines take a line and no fill; nothing is done to the cells
        // under the chart for it.
        s.select_chart_part(Some(Part::Gridlines {
            axis: 1,
            minor: false,
        }));
        let takes = s.chart_part_takes();
        assert!(takes.line && !takes.fill && !takes.text);
        assert!(!s.edit_shapes(&[ShapeEdit::Fill(None)]));
        assert_eq!(chart(&s).formats, Vec::new());
    }

    #[test]
    fn the_font_commands_format_the_text_of_the_part_selected() {
        use crate::state::FontToggle;
        let mut s = charted();
        s.select_chart_part(Some(Part::Legend));
        let was = s.chart_part_text().unwrap();
        assert_eq!(was.face, Face::PLAIN);
        s.toggle_font(FontToggle::Bold);
        assert!(chart(&s).look().legend.face.bold);
        s.toggle_font(FontToggle::Bold);
        assert!(!chart(&s).look().legend.face.bold);
        // Larger, from the nine points Excel gives a legend.
        assert_eq!(s.active_font_points(), 9.);
        s.change_font_size(true);
        assert_eq!(s.active_font_points(), 10.);
        s.set_font_color(Some(zcel_core::Color::rgb(0xFF_0000)));
        assert_eq!(chart(&s).look().legend.color, 0xFF_0000);
        // The cell under the chart keeps its own.
        let style = s.own_style(s.active);
        assert!(!style.bold && style.font_color.is_none());
        // A part with no text takes none of it, and neither do the cells.
        s.select_chart_part(Some(Part::PlotArea));
        assert!(s.chart_part_text().is_none());
        let before = chart(&s);
        s.toggle_font(FontToggle::Bold);
        assert_eq!(chart(&s), before);
        assert!(!s.own_style(s.active).bold);
    }

    #[test]
    fn italics_underline_and_a_font_are_the_parts_one_step_each() {
        use crate::state::FontToggle;
        let mut s = charted();
        s.select_chart_part(Some(Part::Title));
        let plain = chart(&s);
        s.toggle_font(FontToggle::Italic);
        assert!(s.chart_part_text().unwrap().face.italic);
        s.undo();
        assert_eq!(chart(&s), plain);
        s.toggle_font(FontToggle::Underline);
        assert!(s.chart_part_text().unwrap().face.underline);
        s.toggle_font(FontToggle::Underline);
        assert_eq!(s.chart_part_text().unwrap().face, Face::PLAIN);
        s.set_font_family(Some(zcel_core::FontFamily::named("Georgia")));
        let family = s.chart_part_text().unwrap().face.family;
        assert_eq!(family.map(|f| f.name()), Some("Georgia"));
        // The title has a box too, in the colour the theme calls it.
        let accent = ShapeColor {
            base: ColorBase::Theme(5),
            changes: Vec::new(),
        };
        assert!(s.edit_shapes(&[ShapeEdit::Fill(Some(accent.clone()))]));
        let made = chart(&s);
        let rgb = s.book.theme().colors.colors[5];
        let body = made.part_surface(Part::Title).unwrap();
        assert_eq!(body.fill.color(0), Some(rgb));
        let (_, format) = made.formats.last().unwrap();
        let ink = format.fill.clone().unwrap().unwrap();
        assert_eq!((ink.rgb, ink.theme), (rgb, Some(accent)));
        assert_eq!(s.chart_part(), Some(Part::Title));
    }

    #[test]
    fn reset_to_match_style_takes_back_what_was_set_on_the_part() {
        use zcel_core::shape::color::ShapeColor;
        let mut s = charted();
        let plain = chart(&s);
        s.select_chart_part(Some(Part::PlotArea));
        assert!(s.edit_shapes(&[ShapeEdit::Fill(Some(ShapeColor::rgb(0xFF_0000)))]));
        s.select_chart_part(Some(Part::Legend));
        assert!(s.edit_shapes(&[ShapeEdit::Fill(Some(ShapeColor::rgb(0x00_B050)))]));
        // Only the part selected goes back.
        assert!(s.reset_chart_part());
        let now = chart(&s);
        assert_eq!(now.look().legend_box, plain.look().legend_box);
        assert_eq!(now.look().plot.fill.color(0), Some(0xFF_0000));
        s.undo();
        assert_eq!(chart(&s).look().legend_box.fill.color(0), Some(0x00_B050));
    }
}
