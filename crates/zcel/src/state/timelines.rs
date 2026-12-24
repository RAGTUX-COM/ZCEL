//! Timelines in the grid: made of the dates of the PivotTable at the active
//! cell, chosen in with the pointer and the keyboard, set and taken away,
//! each as one undoable step. As slicers (`slicers.rs`) they are drawings,
//! and what they filter is the book's (`zcel_core`'s `timelines.rs`).
//!
//! What each click does was read from Excel 365 for Windows.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use zcel_core::{
    Anchor, Drawing, DrawingId, DrawingKind, SheetId, TIMELINE_SIZE, Timeline, TimelineChoice,
    TimelineLevel, TimelineShown, TimelineTies,
};

use super::drawings::DrawingStep;
use super::{GridState, Rect, protection};

type Key = (SheetId, DrawingId);

/// What each cache shows, by its name.
type CacheShown = HashMap<String, Rc<TimelineShown>>;

/// What this window remembers of the timelines it shows, which no file
/// holds.
#[derive(Debug, Default)]
pub(super) struct TimelineSession {
    /// The first day in view, of those scrolled here.
    firsts: HashMap<Key, f64>,
    /// Where the keyboard is in the selected timeline.
    focus: Option<(Key, TimelineFocus)>,
    /// What each cache shows, for the revision it was worked out at.
    shown: RefCell<(u64, CacheShown)>,
}

/// A part of a timeline the keyboard can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineFocus {
    /// The header's Clear Filter button.
    Clear,
    /// The box that says the time level.
    Level,
    /// The periods.
    Periods,
}

/// A timeline as it stands: how it looks, what is chosen and what of it
/// this window remembers.
#[derive(Debug, Clone)]
pub struct TimelineView {
    pub timeline: Arc<Timeline>,
    pub shown: Rc<TimelineShown>,
    /// The first day in view; the last days there are without one.
    pub first: Option<f64>,
    pub focus: Option<TimelineFocus>,
}

impl TimelineView {
    /// Some dates are not chosen, so that Clear Filter has something to do.
    pub fn filtered(&self) -> bool {
        self.shown.choice != TimelineChoice::All
    }
}

impl GridState {
    // ---- Reading -------------------------------------------------------

    fn timeline_of(&self, id: DrawingId) -> Option<&Arc<Timeline>> {
        self.book.timeline(self.sheet, id)
    }

    /// The selected timeline, if the selected drawing is one.
    pub fn selected_timeline(&self) -> Option<(DrawingId, Arc<Timeline>)> {
        let drawing = self.selected_drawing()?;
        match &drawing.kind {
            DrawingKind::Timeline(timeline) => Some((drawing.id, timeline.clone())),
            _ => None,
        }
    }

    /// Timeline `id` of the current sheet as it stands, what it shows
    /// worked out once for each change.
    pub fn timeline_view(&self, id: DrawingId) -> Option<TimelineView> {
        let timeline = self.timeline_of(id)?.clone();
        let mut held = self.timing.shown.borrow_mut();
        if held.0 != self.revision {
            *held = (self.revision, HashMap::new());
        }
        let shown = match held.1.get(&timeline.cache) {
            Some(shown) => shown.clone(),
            None => {
                let shown = Rc::new(self.book.timeline_shown(&timeline.cache)?);
                held.1.insert(timeline.cache.clone(), shown.clone());
                shown
            }
        };
        let first = self.timing.firsts.get(&(self.sheet, id)).copied();
        Some(TimelineView {
            first: first.or(timeline.scroll),
            focus: self
                .timeline_focus()
                .filter(|(at, _)| *at == id)
                .map(|f| f.1),
            timeline,
            shown,
        })
    }

    /// Where the keyboard is in the selected timeline, while it is in it.
    pub fn timeline_focus(&self) -> Option<(DrawingId, TimelineFocus)> {
        let ((sheet, id), focus) = self.timing.focus?;
        let held = sheet == self.sheet && self.drawing == Some(id) && self.editor.is_none();
        (held && self.timeline_of(id).is_some()).then_some((id, focus))
    }

    // ---- Choosing ------------------------------------------------------

    /// Lets through the days `days` alone, both whole, or every date
    /// (Clear Filter), in the tables of timeline `id`.
    pub fn choose_in_timeline(
        &mut self,
        id: DrawingId,
        days: Option<(f64, f64)>,
    ) -> Result<(), String> {
        let Some(cache) = self.timeline_of(id).map(|t| t.cache.clone()) else {
            return Ok(());
        };
        if self.is_grouped() || !self.commit() {
            return Ok(());
        }
        self.slicer_step(std::slice::from_ref(&cache), |book| {
            Ok(book.filter_by_timeline(&cache, days))
        })?;
        // One connected to no table holds its days itself.
        self.revision += 1;
        Ok(())
    }

    /// Left or Right among the periods: the one beside what is chosen, or
    /// the first of `view` (its days in view) with nothing chosen; with
    /// `extend` the run chosen ends a period further that way.
    pub fn step_in_timeline(
        &mut self,
        forward: bool,
        extend: bool,
        view: (f64, f64),
    ) -> Result<(), String> {
        let Some((id, TimelineFocus::Periods)) = self.timeline_focus() else {
            return Ok(());
        };
        let Some(at) = self.timeline_view(id) else {
            return Ok(());
        };
        let level = at.timeline.level;
        let (start, end) = at.shown.bounds;
        let period = |day: f64| {
            let day = day.clamp(start, end - 1.);
            (level.start(day), level.next(day) - 1.)
        };
        let to = match (at.shown.choice, forward, extend) {
            (TimelineChoice::Days(from, to), true, false) => period(to.max(from) + 1.),
            (TimelineChoice::Days(from, _), false, false) => period(from - 1.),
            (TimelineChoice::Days(from, to), true, true) => (from, period(to + 1.).1.max(to)),
            (TimelineChoice::Days(from, to), false, true) => {
                match level.start(to) > from {
                    // The run gives back its last period, and past its
                    // first grows the other way.
                    true => (from, level.start(to) - 1.),
                    false => (period(from - 1.).0.min(from), to),
                }
            }
            (_, true, _) => period(view.0),
            (_, false, _) => period(view.1),
        };
        self.choose_in_timeline(id, Some(to))
    }

    // ---- The keyboard --------------------------------------------------

    /// Selects timeline `id` with the keyboard in it at `focus`.
    pub fn focus_timeline(&mut self, id: DrawingId, focus: TimelineFocus) {
        self.select_drawing(Some(id));
        self.timing.focus = Some(((self.sheet, id), focus));
    }

    /// Escape in a timeline: the keyboard leaves it, the timeline staying
    /// selected.
    pub fn leave_timeline(&mut self) {
        self.timing.focus = None;
    }

    /// Tab in a timeline: from its periods to the header's button, the
    /// level and round, past what it does not show.
    pub fn timeline_tab(&mut self, back: bool) {
        let Some((id, focus)) = self.timeline_focus() else {
            return;
        };
        let Some(timeline) = self.timeline_of(id) else {
            return;
        };
        let mut round = Vec::new();
        if timeline.show_header {
            round.push(TimelineFocus::Clear);
        }
        if timeline.show_level {
            round.push(TimelineFocus::Level);
        }
        round.push(TimelineFocus::Periods);
        let at = round.iter().position(|f| *f == focus).unwrap_or(0);
        let step = if back { round.len() - 1 } else { 1 };
        let next = round[(at + step) % round.len()];
        self.timing.focus = Some(((self.sheet, id), next));
    }

    /// Scrolls timeline `id` so that `day` is the first in view. No step to
    /// undo.
    pub fn scroll_timeline(&mut self, id: DrawingId, day: f64) {
        self.timing.firsts.insert((self.sheet, id), day);
    }

    // ---- Making and changing -------------------------------------------

    /// The fields Insert Timelines offers: those of the PivotTable at the
    /// active cell that hold dates.
    pub fn timeline_choices(&self) -> Result<Vec<String>, &'static str> {
        const NOTHING: &str = "Select a cell in a PivotTable to insert a timeline";
        if self.is_grouped() || self.on_chart_sheet() {
            return Err(NOTHING);
        }
        let index = self.pivot_in_hand().ok_or(NOTHING)?;
        let of_dates = self.book.timeline_fields(index);
        if of_dates.is_empty() {
            return Err(
                "We can't create a Timeline for this report because it doesn't have a field \
                 formatted as Date.",
            );
        }
        let fields = &self.book.pivot_tables()[index].fields;
        Ok(of_dates.iter().map(|f| fields[*f].name.clone()).collect())
    }

    /// Makes a timeline of each of `fields` of the PivotTable at the active
    /// cell, about the middle of the window, and selects the last. One
    /// undoable step.
    pub fn insert_timelines(&mut self, fields: &[String]) -> Result<(), String> {
        if fields.is_empty() || !self.commit() {
            return Ok(());
        }
        self.timeline_choices()?;
        let Some(index) = self.pivot_in_hand() else {
            return Ok(());
        };
        if !self.may_drag_drawing() || !self.pivots_open(&[index]) {
            return Ok(());
        }
        let anchors: Vec<Anchor> = (0..fields.len())
            .map(|n| self.new_slicer_anchor(n, true, TIMELINE_SIZE))
            .collect();
        let sheet = self.sheet;
        let mut last = None;
        self.slicer_step(&[], |book| {
            for (field, anchor) in fields.iter().zip(anchors) {
                let mut of = book.pivot_tables()[index].fields.iter();
                let at = of.position(|f| f.name == *field);
                let made = at.and_then(|at| book.add_timeline(sheet, anchor, index, at));
                last = made.or(last);
            }
            Ok(vec![index])
        })?;
        if let Some(id) = last {
            self.select_drawing(Some(id));
        }
        Ok(())
    }

    /// Whether the sheets of the PivotTables `which` let them be used; says
    /// so when one does not.
    pub(super) fn pivots_open(&mut self, which: &[usize]) -> bool {
        let kept = which.iter().any(|index| {
            let sheet = self.book.pivot_tables()[*index].sheet;
            let kept = self.book.active_protection(sheet);
            kept.is_some_and(|p| !p.pivot_tables)
        });
        if kept {
            self.refuse(protection::PIVOTS);
        }
        !kept
    }

    /// Takes timeline `id` away. A PivotTable it filtered by a field in
    /// none of its areas shows every date again, as in Excel.
    pub(super) fn remove_timeline(&mut self, id: DrawingId) -> Result<(), String> {
        let Some(cache) = self.timeline_of(id).map(|t| t.cache.clone()) else {
            return Ok(());
        };
        if !self.may_drag_drawing() {
            return Ok(());
        }
        let of_cache = self.book.timelines().filter(|(_, _, t)| t.cache == cache);
        let touched = match of_cache.count() {
            1 => vec![cache],
            _ => Vec::new(),
        };
        let sheet = self.sheet;
        self.slicer_step(&touched, |book| Ok(book.remove_timeline(sheet, id)))?;
        if self.timeline_of(id).is_none() && self.drawing == Some(id) {
            self.drawing = None;
        }
        Ok(())
    }

    /// Puts a copied or cut timeline of this book on the sheet and selects
    /// it, as one undoable step. Says whether it is there.
    pub(super) fn paste_timeline(&mut self, drawing: Drawing, ties: &TimelineTies) -> bool {
        let again = self.book.tied_pivots(ties);
        if !self.may_drag_drawing() || !self.pivots_open(&again) {
            return false;
        }
        let sheet = self.sheet;
        let mut made = None;
        let done = self.slicer_step(&[], |book| {
            let (id, again) = book
                .paste_timeline(sheet, drawing, ties)
                .ok_or("The timeline can't be pasted here")?;
            made = Some(id);
            Ok(again)
        });
        if let Err(e) = done {
            self.refuse(&e);
            return false;
        }
        self.select_drawing(made);
        made.is_some()
    }

    /// Changes how timeline `id` looks, as one undoable step.
    pub fn change_timeline(&mut self, id: DrawingId, change: impl FnOnce(&mut Timeline)) {
        let before = DrawingStep::capture(self);
        self.book.change_timeline(self.sheet, id, change);
        self.record_drawings_since(before, self.undo.len());
    }

    /// Shows or hides a part of timeline `id`, which gets as much higher or
    /// lower as Excel makes it. One undoable step.
    pub fn show_timeline_part(&mut self, id: DrawingId, part: TimelinePart, on: bool) {
        let Some(timeline) = self.timeline_of(id) else {
            return;
        };
        if part.is_shown(timeline) == on {
            return;
        }
        let before_height = parts_height(timeline);
        let before = DrawingStep::capture(self);
        self.book
            .change_timeline(self.sheet, id, |t| *part.of(t) = on);
        if let Some(anchor) = self.book.drawing(self.sheet, id).map(|d| d.anchor) {
            let rect = self.anchor_rect(&anchor);
            let after = self
                .timeline_of(id)
                .map_or(before_height, |t| parts_height(t));
            let h = (rect.h + (after - before_height) * self.zoom()).max(1.);
            let anchor = self.anchor_at(&anchor, Rect { h, ..rect });
            self.book.set_drawing_anchor(self.sheet, id, anchor);
        }
        self.record_drawings_since(before, self.undo.len());
    }

    /// Sets the time level of timeline `id`, as one undoable step.
    pub fn set_timeline_level(&mut self, id: DrawingId, level: TimelineLevel) {
        self.change_timeline(id, |t| t.level = level);
    }
}

/// A part of a timeline the Show group turns on and off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelinePart {
    Header,
    Label,
    Bar,
    Level,
}

impl TimelinePart {
    pub fn is_shown(self, timeline: &Timeline) -> bool {
        match self {
            Self::Header => timeline.show_header,
            Self::Label => timeline.show_label,
            Self::Bar => timeline.show_bar,
            Self::Level => timeline.show_level,
        }
    }

    fn of(self, timeline: &mut Timeline) -> &mut bool {
        match self {
            Self::Header => &mut timeline.show_header,
            Self::Label => &mut timeline.show_label,
            Self::Bar => &mut timeline.show_bar,
            Self::Level => &mut timeline.show_level,
        }
    }
}

/// What the parts `timeline` shows add to its height in Excel, in pixels at
/// 100%. The selection label and the time level share a row.
fn parts_height(timeline: &Timeline) -> f32 {
    let row = match (timeline.show_label, timeline.show_level) {
        (true, _) => 20.15,
        (false, true) => 19.29,
        (false, false) => 0.,
    };
    let header = if timeline.show_header { 20.14 } else { 0. };
    let bar = if timeline.show_bar { 15. } else { 0. };
    (header + row + bar) * 4. / 3.
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, PivotCompare, PivotLabelTest, SheetProtection};

    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn day(y: i64, m: i64, d: i64) -> f64 {
        zcel_core::format::date_serial(y, m, d)
    }

    /// Amounts by region and day with two PivotTables of them, the cursor in
    /// the first, and a timeline of the first.
    fn made() -> (GridState, DrawingId) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = [
            ["Region", "Amount", "When"],
            ["North", "120", "2024-01-15"],
            ["North", "80", "2024-02-29"],
            ["South", "95", "2024-04-01"],
            ["East", "150", "2025-10-24"],
        ];
        for (row, cells) in (0u32..).zip(rows) {
            for (col, text) in (0u32..).zip(cells) {
                book.set_input(sheet, CellRef::new(row, col), text).unwrap();
            }
        }
        let mut s = GridState::new(book);
        s.set_viewport(900., 700.);
        s.select(at("A1"), false);
        s.insert_pivot_table().unwrap();
        let mut second = s.book.pivot_tables()[0].clone();
        second.name = "Second".to_owned();
        let start = second.range.start;
        second.range = zcel_core::CellRange::single(CellRef::new(start.row + 20, start.col));
        let index = s.book.add_pivot_table(second);
        s.book.refresh_pivot(index).unwrap();
        s.select(start, false);
        assert_eq!(s.timeline_choices().unwrap(), ["When"]);
        s.insert_timelines(&["When".to_owned()]).unwrap();
        let id = s.selected_timeline().unwrap().0;
        (s, id)
    }

    fn label(s: &GridState, id: DrawingId) -> String {
        s.timeline_view(id).unwrap().shown.label.clone()
    }

    fn total(s: &GridState, index: usize) -> String {
        let pivot = &s.book.pivot_tables()[index];
        s.book
            .display(pivot.sheet, pivot.range.end)
            .unwrap_or_default()
    }

    #[test]
    fn a_choice_is_one_step_and_reaches_every_connected_table() {
        let (mut s, id) = made();
        assert_eq!(label(&s, id), "All Periods");
        assert_eq!(s.slicer_connections(id).len(), 2);
        s.connect_slicer(id, &[0, 1]).unwrap();
        s.choose_in_timeline(id, Some((day(2024, 2, 1), day(2024, 4, 30))))
            .unwrap();
        assert_eq!(label(&s, id), "Feb - Apr 2024");
        assert_eq!((total(&s, 0), total(&s, 1)), ("175".into(), "175".into()));
        s.undo();
        assert_eq!(label(&s, id), "All Periods");
        assert_eq!((total(&s, 0), total(&s, 1)), ("445".into(), "445".into()));
        s.redo();
        assert_eq!(total(&s, 1), "175");

        // The field's own filter in one table is the timeline's.
        let test = PivotLabelTest::Date {
            compare: PivotCompare::Greater,
            value: day(2024, 3, 1),
            high: 0.,
        };
        s.arrange_pivot(1, |p| p.filter_labels(2, Some(test)))
            .unwrap();
        assert_eq!(label(&s, id), "After Mar 1, 2024");
        assert_eq!((total(&s, 0), total(&s, 1)), ("245".into(), "245".into()));
        s.undo();
        assert_eq!((total(&s, 0), total(&s, 1)), ("175".into(), "175".into()));
    }

    #[test]
    fn a_pivot_chart_takes_one_and_follows_it() {
        let (mut s, id) = made();
        s.select_drawing(None);
        s.insert_chart(zcel_core::chart::ChartForm::ClusteredColumn)
            .unwrap();
        assert_eq!(s.chart_pivot(), Some(0));
        assert!(s.timeline_choices().is_ok(), "for the chart's table");
        let made = s.selected_chart().unwrap().0;
        let shown = |s: &GridState| {
            let drawing = s.book.drawing(s.sheet(), made).unwrap();
            let zcel_core::DrawingKind::Chart(chart) = &drawing.kind else {
                panic!("a chart")
            };
            let data = s.book.chart_data(s.sheet(), chart);
            let values = data.plots.into_iter().flatten().flat_map(|s| s.values);
            values.flatten().sum::<f64>()
        };
        assert_eq!(shown(&s), 445.);
        s.choose_in_timeline(id, Some((day(2024, 1, 1), day(2024, 1, 31))))
            .unwrap();
        assert_eq!(shown(&s), 120.);
        s.undo();
        assert_eq!(shown(&s), 445.);
    }

    #[test]
    fn deleting_it_shows_every_date_and_undo_brings_it_back() {
        let (mut s, id) = made();
        s.choose_in_timeline(id, Some((day(2024, 1, 1), day(2024, 1, 31))))
            .unwrap();
        assert_eq!(total(&s, 0), "120");
        s.delete_drawing();
        assert_eq!(total(&s, 0), "445");
        assert!(s.book.timeline_caches().is_empty());
        s.undo();
        assert_eq!(total(&s, 0), "120");
        assert_eq!(label(&s, id), "Jan 2024");
    }

    #[test]
    fn it_is_copied_and_cut_with_what_it_filters() {
        let (mut s, id) = made();
        s.connect_slicer(id, &[0, 1]).unwrap();
        s.choose_in_timeline(id, Some((day(2024, 1, 1), day(2024, 1, 31))))
            .unwrap();
        s.scroll_timeline(id, day(2024, 2, 1));
        let copied = s.copy_drawing(None).unwrap();
        assert!(s.paste_drawing(&copied, true));
        let (copy, timeline) = s.selected_timeline().unwrap();
        assert_eq!((copy != id, &*timeline.name), (true, "When 1"));
        assert_eq!(timeline.scroll, Some(day(2024, 2, 1)));
        // A choice in one is the other's.
        s.choose_in_timeline(copy, Some((day(2024, 2, 1), day(2024, 2, 29))))
            .unwrap();
        assert_eq!(label(&s, id), "Feb 2024");
        s.undo();
        s.undo();
        assert_eq!(s.book.timelines().count(), 1);

        // Cut and pasted on another sheet it filters what it did.
        s.select_drawing(Some(id));
        let cut = s.copy_drawing(None).unwrap();
        s.delete_drawing();
        assert_eq!((total(&s, 0), total(&s, 1)), ("445".into(), "445".into()));
        s.add_sheet();
        assert!(s.paste_drawing(&cut, true));
        let (moved, timeline) = s.selected_timeline().unwrap();
        assert_eq!(&*timeline.name, "When");
        assert_eq!(label(&s, moved), "Jan 2024");
        assert_eq!((total(&s, 0), total(&s, 1)), ("120".into(), "120".into()));
        s.undo();
        assert_eq!(s.book.timelines().count(), 0);
        assert_eq!(total(&s, 1), "445");
        // Another book has nothing for it to filter.
        let mut other = GridState::new(Book::new());
        assert!(!other.paste_drawing(&cut, false));
        assert_eq!(other.drawings().count(), 0);
    }

    #[test]
    fn text_among_the_dates_takes_it_away_at_the_next_refresh() {
        let (mut s, id) = made();
        s.choose_in_timeline(id, Some((day(2024, 1, 1), day(2024, 1, 31))))
            .unwrap();
        let source = s.book.pivot_tables()[0].source.sheet.clone().unwrap();
        let sheet = s.book.sheet_by_name(&source).unwrap();
        s.book.set_input(sheet, at("C3"), "soon").unwrap();
        s.refresh_pivot().unwrap();
        assert!(s.book.timelines().next().is_none());
        assert_eq!(total(&s, 0), "445");
        s.undo();
        assert_eq!(s.book.timelines().count(), 1);
        assert_eq!(total(&s, 0), "120");
    }

    #[test]
    fn the_keyboard_goes_from_period_to_period() {
        let (mut s, id) = made();
        let view = (day(2024, 3, 10), day(2024, 11, 2));
        s.focus_timeline(id, TimelineFocus::Periods);
        let mut step = |forward, extend| {
            s.step_in_timeline(forward, extend, view).unwrap();
            label(&s, id)
        };
        assert_eq!(step(true, false), "Mar 2024");
        assert_eq!(step(true, false), "Apr 2024");
        assert_eq!(step(true, true), "Apr - May 2024");
        assert_eq!(step(false, true), "Apr 2024");
        assert_eq!(step(false, true), "Mar - Apr 2024");
        assert_eq!(step(false, false), "Feb 2024");
        for _ in 0..3 {
            step(false, false);
        }
        assert_eq!(step(false, false), "Jan 2024", "no further than the data");
        s.timeline_tab(false);
        assert_eq!(s.timeline_focus(), Some((id, TimelineFocus::Clear)));
        s.timeline_tab(false);
        s.timeline_tab(false);
        assert_eq!(s.timeline_focus(), Some((id, TimelineFocus::Periods)));
    }

    #[test]
    fn a_part_hidden_makes_it_lower_in_one_step() {
        let (mut s, id) = made();
        let (_, high) = s.slicer_size(id).unwrap();
        s.show_timeline_part(id, TimelinePart::Bar, false);
        let (_, low) = s.slicer_size(id).unwrap();
        assert!((high - low - 20.).abs() < 1., "{high} {low}");
        assert!(!s.timeline_view(id).unwrap().timeline.show_bar);
        s.undo();
        assert_eq!(s.slicer_size(id).unwrap().1, high);
        assert!(s.timeline_view(id).unwrap().timeline.show_bar);
        // The time level is beside the label, whose row stays.
        s.show_timeline_part(id, TimelinePart::Level, false);
        assert!((s.slicer_size(id).unwrap().1 - high).abs() < 1.);
        s.show_timeline_part(id, TimelinePart::Label, false);
        assert!((high - s.slicer_size(id).unwrap().1 - 26.9).abs() < 1.);
    }

    #[test]
    fn a_protected_sheet_keeps_its_dates() {
        let (mut s, id) = made();
        let sheet = s.sheet();
        s.book.set_sheet_protection(
            sheet,
            Some(SheetProtection {
                on: true,
                ..SheetProtection::default()
            }),
        );
        s.choose_in_timeline(id, Some((day(2024, 1, 1), day(2024, 1, 31))))
            .unwrap();
        assert_eq!(label(&s, id), "All Periods");
        assert_eq!(total(&s, 0), "445");
    }
}
