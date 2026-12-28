//! Slicers in the grid: made of the table or PivotTable at the active
//! cell, chosen in with the pointer and the keyboard, connected to other
//! PivotTables, set and taken away, each as one undoable step. A slicer is
//! a drawing (`drawings.rs`), selected, moved and sized as one; what it
//! filters is the book's (`zcel_core`'s `slicers.rs`).
//!
//! What each click and key does was read from Excel 365 for Windows.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::Arc;

use zcel_core::{
    Anchor, DrawingId, DrawingKind, Follows, MAX_SLICER_COLUMNS, Marker, SLICER_SIZE, SheetId,
    Slicer, SlicerCache, SlicerCross, SlicerItem, SlicerPick, SlicerSource, slicer_layout,
};

use super::data::DataStep;
use super::drawings::DrawingStep;
use super::sizes::format_size;
use super::{Change, Direction, GridState, Rect, protection};

/// How far each slicer made with others is from the one before, across and
/// down, in pixels at 100%.
const CASCADE: f32 = 24.;

const PIXELS_PER_INCH: f32 = 96.;
const EMU_PER_INCH: f32 = 914_400.;

type Key = (SheetId, DrawingId);

/// What is said of a name another slicer or timeline has.
pub(super) fn name_taken(name: &str) -> String {
    format!("There is another slicer or timeline called \u{201c}{name}\u{201d}")
}

/// The buttons of each cache, by its name.
type CacheItems = HashMap<String, Rc<[SlicerItem]>>;

/// What this window remembers of the slicers it shows, which no file holds.
#[derive(Debug, Default)]
pub(super) struct SlicerSession {
    /// The slicers whose Multi-Select is on.
    multi: HashSet<Key>,
    /// The first row of buttons in view, of those scrolled here.
    rows: HashMap<Key, usize>,
    /// The item last clicked by itself, which Shift+click chooses from.
    anchors: HashMap<Key, String>,
    /// Where the keyboard is in the selected slicer.
    focus: Option<(Key, SlicerSpot)>,
    /// The buttons of each cache, for the revision they were made at.
    items: RefCell<(u64, CacheItems)>,
}

/// A part of a slicer the keyboard can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlicerSpot {
    /// The header's Multi-Select button.
    Multi,
    /// The header's Clear Filter button.
    Clear,
    Item(usize),
}

/// A slicer as it stands: how it looks, its buttons and what of it this
/// window remembers.
#[derive(Debug, Clone)]
pub struct SlicerView {
    pub slicer: Arc<Slicer>,
    pub items: Rc<[SlicerItem]>,
    pub multi: bool,
    /// Some item is not chosen, so that Clear Filter has something to do.
    pub filtered: bool,
    pub first_row: usize,
    pub focus: Option<SlicerSpot>,
}

/// The keys held at a click in a slicer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SlicerKeys {
    pub control: bool,
    pub shift: bool,
}

/// What the Slicer Settings dialog sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlicerSettings {
    pub name: String,
    pub caption: String,
    pub show_header: bool,
    pub descending: bool,
    pub custom_lists: bool,
    pub hide_no_data: bool,
    /// Items with no data are dimmed, and come last.
    pub mark_no_data: bool,
    pub no_data_last: bool,
    /// Items deleted from the data are shown. `None` for a table's slicer,
    /// which has none.
    pub show_missing: Option<bool>,
}

/// What the boxes of the Slicer tab set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlicerMeasure {
    Columns,
    ButtonHeight,
    ButtonWidth,
    Height,
    Width,
}

impl SlicerMeasure {
    /// The least and the most it can be, lengths in inches.
    fn limits(self) -> (f32, f32) {
        match self {
            Self::Columns => (1., MAX_SLICER_COLUMNS as f32),
            Self::ButtonHeight | Self::ButtonWidth => (0.1, 22.),
            Self::Height | Self::Width => (0.3, 100.),
        }
    }

    /// `value` as its box shows it: `3`, or `2.76"`.
    pub fn show(self, value: f32) -> String {
        let text = format_size(value);
        match self {
            Self::Columns => text,
            _ => format!("{text}\""),
        }
    }

    /// What was typed in its box.
    pub fn parse(self, typed: &str) -> Result<f32, String> {
        let number = typed.trim().trim_end_matches(['"', '\u{201d}']);
        let number = number.trim_end_matches("in").trim();
        let value: f32 = number
            .parse()
            .map_err(|_| "Your entry cannot be used. Type a number.".to_owned())?;
        let (least, most) = self.limits();
        if !(least..=most).contains(&value) || (self == Self::Columns && value.fract() != 0.) {
            return Err(format!(
                "Type a {} from {} to {}",
                match self {
                    Self::Columns => "whole number",
                    _ => "number of inches",
                },
                format_size(least),
                format_size(most)
            ));
        }
        Ok(value)
    }

    /// One press of its arrows from `value`: a column, or to the next
    /// tenth of an inch.
    pub fn step(self, value: f32, up: bool) -> f32 {
        let (least, most) = self.limits();
        let by = if up { 1. } else { -1. };
        let to = match self {
            Self::Columns => value + by,
            // A hair off, so that a tenth already is one goes to the next.
            _ if up => ((value * 10. + 0.01).floor() + 1.) / 10.,
            _ => ((value * 10. - 0.01).ceil() - 1.) / 10.,
        };
        to.clamp(least, most)
    }
}

/// A PivotTable Report Connections lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlicerConnection {
    /// Its place among the book's PivotTables.
    pub index: usize,
    pub name: String,
    pub sheet: String,
    pub connected: bool,
}

/// A slicer or timeline Filter Connections lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterConnection {
    /// The cache it shows, which others of it show too.
    pub cache: String,
    pub caption: String,
    pub name: String,
    pub sheet: String,
    pub connected: bool,
}

impl GridState {
    // ---- Reading -------------------------------------------------------

    fn slicer_of(&self, id: DrawingId) -> Option<&Arc<Slicer>> {
        self.book.slicer(self.sheet, id)
    }

    /// The selected slicer, if the selected drawing is one.
    pub fn selected_slicer(&self) -> Option<(DrawingId, Arc<Slicer>)> {
        let drawing = self.selected_drawing()?;
        match &drawing.kind {
            DrawingKind::Slicer(slicer) => Some((drawing.id, slicer.clone())),
            _ => None,
        }
    }

    /// The buttons of a slicer cache, worked out once for each change.
    pub fn slicer_buttons(&self, cache: &str) -> Rc<[SlicerItem]> {
        let mut held = self.slicing.items.borrow_mut();
        if held.0 != self.revision {
            *held = (self.revision, HashMap::new());
        }
        held.1
            .entry(cache.to_owned())
            .or_insert_with(|| self.book.slicer_items(cache, &self.custom_lists).into())
            .clone()
    }

    /// Slicer `id` of the current sheet as it stands.
    pub fn slicer_view(&self, id: DrawingId) -> Option<SlicerView> {
        let slicer = self.slicer_of(id)?.clone();
        let items = self.slicer_buttons(&slicer.cache);
        let key = (self.sheet, id);
        let columns = slicer.columns.max(1) as usize;
        let first_row = match self.slicing.rows.get(&key) {
            Some(row) => *row,
            None => slicer.start_item as usize / columns,
        };
        Some(SlicerView {
            multi: self.slicing.multi.contains(&key),
            filtered: items.iter().any(|i| !i.selected),
            first_row,
            focus: self.slicer_focus().filter(|(at, _)| *at == id).map(|f| f.1),
            slicer,
            items,
        })
    }

    /// Where the keyboard is in the selected slicer, while it is in it.
    pub fn slicer_focus(&self) -> Option<(DrawingId, SlicerSpot)> {
        let ((sheet, id), spot) = self.slicing.focus?;
        let held = sheet == self.sheet && self.drawing == Some(id) && self.editor.is_none();
        (held && self.slicer_of(id).is_some()).then_some((id, spot))
    }

    /// How large slicer `id` is, in pixels at 100%.
    pub fn slicer_size(&self, id: DrawingId) -> Option<(f32, f32)> {
        let drawing = self.book.drawing(self.sheet, id)?;
        let rect = self.anchor_rect(&drawing.anchor);
        Some((rect.w / self.zoom(), rect.h / self.zoom()))
    }

    /// A measure of slicer `id`: columns, or inches.
    pub fn slicer_measure(&self, id: DrawingId, what: SlicerMeasure) -> Option<f32> {
        let (w, h) = self.slicer_size(id)?;
        let inch = |pixels: f32| pixels / PIXELS_PER_INCH;
        // A timeline has these two.
        match what {
            SlicerMeasure::Height => return Some(inch(h)),
            SlicerMeasure::Width => return Some(inch(w)),
            _ => {}
        }
        let slicer = self.slicer_of(id)?;
        Some(match what {
            SlicerMeasure::Columns => slicer.columns as f32,
            SlicerMeasure::ButtonHeight => slicer.button_height as f32 / EMU_PER_INCH,
            SlicerMeasure::ButtonWidth => {
                let count = self.slicer_buttons(&slicer.cache).len();
                inch(slicer_layout(slicer, count, (w, h), 0).button_width)
            }
            SlicerMeasure::Height | SlicerMeasure::Width => return None,
        })
    }

    /// Sets a measure of slicer `id`, as one undoable step. Wider buttons
    /// make the slicer wider.
    pub fn set_slicer_measure(&mut self, id: DrawingId, what: SlicerMeasure, value: f32) {
        let Some(was) = self.slicer_measure(id, what) else {
            return;
        };
        let resize = |s: &mut Self, w: f32, h: f32| {
            let zoom = s.zoom();
            let Some(drawing) = s.book.drawing(s.sheet, id) else {
                return;
            };
            let rect = s.anchor_rect(&drawing.anchor);
            let rect = Rect {
                w: w * zoom,
                h: h * zoom,
                ..rect
            };
            s.place_drawing(id, rect);
        };
        let (w, h) = self.slicer_size(id).unwrap_or_default();
        match what {
            SlicerMeasure::Columns => {
                let columns = value.max(1.) as u32;
                self.change_slicer(id, |s| s.columns = columns.min(MAX_SLICER_COLUMNS));
            }
            SlicerMeasure::ButtonHeight => {
                let height = (value * EMU_PER_INCH).round() as i64;
                self.change_slicer(id, |s| s.button_height = height);
            }
            SlicerMeasure::ButtonWidth => {
                let columns = self.slicer_of(id).map_or(1, |s| s.columns) as f32;
                resize(self, w + (value - was) * columns * PIXELS_PER_INCH, h);
            }
            SlicerMeasure::Height => resize(self, w, value * PIXELS_PER_INCH),
            SlicerMeasure::Width => resize(self, value * PIXELS_PER_INCH, h),
        }
    }

    // ---- Choosing ------------------------------------------------------

    /// What a press on item `from` let go on item `to` of slicer `id`
    /// chooses.
    fn slicer_pick(&self, id: DrawingId, from: usize, to: usize, keys: SlicerKeys) -> SlicerPick {
        let run = |a: usize, b: usize| -> RangeInclusive<usize> { a.min(b)..=a.max(b) };
        let key = (self.sheet, id);
        if keys.shift {
            let items = self.slicer_view(id).map(|v| v.items);
            let anchor = self.slicing.anchors.get(&key);
            let at = items.iter().flat_map(|i| i.iter());
            let at = anchor.and_then(|a| at.into_iter().position(|i| i.item == *a));
            return SlicerPick::Only(run(at.unwrap_or(0), to));
        }
        match keys.control || self.slicing.multi.contains(&key) {
            true => SlicerPick::Toggle(run(from, to)),
            false => SlicerPick::Only(run(from, to)),
        }
    }

    /// Which items of slicer `id` would be chosen were the press on `from`
    /// let go on `to`: what is drawn while the pointer is held.
    pub fn slicer_preview(
        &self,
        id: DrawingId,
        from: usize,
        to: usize,
        keys: SlicerKeys,
    ) -> Vec<bool> {
        let Some(view) = self.slicer_view(id) else {
            return Vec::new();
        };
        let was: Vec<bool> = view.items.iter().map(|i| i.selected).collect();
        self.slicer_pick(id, from, to, keys).apply(&was)
    }

    /// A press on item `from` of slicer `id` let go on item `to`.
    pub fn choose_in_slicer(
        &mut self,
        id: DrawingId,
        from: usize,
        to: usize,
        keys: SlicerKeys,
    ) -> Result<(), String> {
        let pick = self.slicer_pick(id, from, to, keys);
        if !keys.shift
            && !keys.control
            && let Some(view) = self.slicer_view(id)
            && let Some(item) = view.items.get(from)
        {
            let key = (self.sheet, id);
            self.slicing.anchors.insert(key, item.item.clone());
        }
        self.pick_in_slicer(id, &pick)
    }

    /// Chooses every item of slicer `id` (Clear Filter).
    pub fn clear_slicer(&mut self, id: DrawingId) -> Result<(), String> {
        self.pick_in_slicer(id, &SlicerPick::All)
    }

    /// Turns Multi-Select of slicer `id` on or off. No step to undo.
    pub fn toggle_slicer_multi(&mut self, id: DrawingId) {
        let key = (self.sheet, id);
        if self.slicer_of(id).is_some() && !self.slicing.multi.remove(&key) {
            self.slicing.multi.insert(key);
        }
    }

    fn pick_in_slicer(&mut self, id: DrawingId, pick: &SlicerPick) -> Result<(), String> {
        let Some(cache) = self.slicer_of(id).map(|s| s.cache.clone()) else {
            return Ok(());
        };
        if self.is_grouped() || !self.commit() {
            return Ok(());
        }
        let lists = self.custom_lists.clone();
        self.slicer_step(std::slice::from_ref(&cache), |book| {
            Ok(book.pick_in_slicer(&cache, pick, &lists))
        })
    }

    /// Changes slicers or timelines with `change`, which says which PivotTables to work
    /// out again, as one undoable step; `caches` are those chosen in. What
    /// cannot be worked out is refused, all left as it was.
    pub(super) fn slicer_step(
        &mut self,
        caches: &[String],
        change: impl FnOnce(&mut zcel_core::Book) -> Result<Vec<usize>, String>,
    ) -> Result<(), String> {
        // Protection is each table's sheet's, whichever sheet shows.
        for cache in caches {
            if let Some(reason) = self.slicer_refusal(cache) {
                self.refuse(reason);
                return Ok(());
            }
        }
        let view = self.view();
        let drawings = DrawingStep::capture(self);
        let pivots = self.book.pivot_snapshot();
        let table = caches.iter().find_map(|c| {
            let (table, _) = self.book.slicer_column(self.book.slicer_cache(c)?)?;
            Some(table.sheet)
        });
        let tables = table.map(|sheet| self.tables_undo_of(sheet));
        let mut undo = Vec::new();
        let result = change(&mut self.book).and_then(|which| {
            for &index in &which {
                match self.book.refresh_pivot(index) {
                    Ok(before) => undo.push(before),
                    Err(e) => return Err(e.to_string()),
                }
            }
            Ok(which)
        });
        let which = match result {
            Ok(which) => which,
            Err(e) => {
                for before in undo.iter().rev() {
                    self.book.restore_inputs(before);
                }
                self.book.restore_pivots(pivots);
                drawings.restore(&mut self.book);
                if let Some(tables) = tables {
                    self.restore_tables(tables);
                }
                return Err(e);
            }
        };
        let tables = tables.filter(|t| !t.is_now(&self.book));
        let drawn = (self.book.drawing_snapshot() != drawings.0).then_some(drawings);
        let edits = undo.into_iter().rev().flatten().collect();
        let undo_len = self.undo.len();
        let step = self.pivot_step_from(pivots);
        if tables.is_none() && drawn.is_none() && step.is_none() {
            return Ok(());
        }
        self.revision += 1;
        self.origin = self.clamp_origin(self.origin);
        self.push_change(Change {
            edits,
            data: tables.map(|t| DataStep::Tables(Box::new(t))),
            drawings: drawn,
            pivots: step,
            ..Change::at(view)
        });
        if self.undo.len() > undo_len {
            self.pivots_to_fit = which;
        }
        Ok(())
    }

    /// Why protection keeps what slicer cache `cache` filters as it is.
    fn slicer_refusal(&self, cache: &str) -> Option<&'static str> {
        if let Some((table, _)) = self
            .book
            .slicer_cache(cache)
            .and_then(|c| self.book.slicer_column(c))
        {
            let p = self.book.active_protection(table.sheet)?;
            return (!p.auto_filter).then_some(protection::FILTER);
        }
        let mut pivots = self.book.slicer_pivots(cache);
        pivots.extend(self.book.timeline_pivots(cache));
        let sheets = pivots
            .into_iter()
            .map(|i| self.book.pivot_tables()[i].sheet);
        sheets
            .filter_map(|s| self.book.active_protection(s))
            .any(|p| !p.pivot_tables)
            .then_some(protection::PIVOTS)
    }

    // ---- The keyboard --------------------------------------------------

    /// Escape in a slicer: the keyboard leaves it, the slicer staying
    /// selected. Says whether it was in one.
    pub fn leave_slicer(&mut self) -> bool {
        let was = self.slicer_focus().is_some();
        self.slicing.focus = None;
        was
    }

    /// An arrow key in a slicer: to the next button that way; with `extend`
    /// every item from the one last chosen by itself is chosen. Says
    /// whether the keyboard was in one.
    pub fn slicer_arrow(&mut self, dir: Direction, extend: bool) -> Result<bool, String> {
        let Some((id, spot)) = self.slicer_focus() else {
            return Ok(false);
        };
        let Some(view) = self.slicer_view(id) else {
            return Ok(false);
        };
        let (count, columns) = (view.items.len(), view.slicer.columns.max(1) as usize);
        let next = match (spot, dir) {
            (SlicerSpot::Multi, Direction::Right) => SlicerSpot::Clear,
            (SlicerSpot::Clear, Direction::Left) => SlicerSpot::Multi,
            (SlicerSpot::Multi | SlicerSpot::Clear, Direction::Down) if count > 0 => {
                SlicerSpot::Item(0)
            }
            (SlicerSpot::Item(at), _) => {
                let to = match dir {
                    Direction::Left => at.checked_sub(1),
                    Direction::Right => Some(at + 1),
                    Direction::Up => at.checked_sub(columns),
                    Direction::Down => Some(at + columns),
                };
                SlicerSpot::Item(to.filter(|to| *to < count).unwrap_or(at))
            }
            _ => spot,
        };
        self.slicing.focus = Some(((self.sheet, id), next));
        if let (true, SlicerSpot::Item(at)) = (extend, next) {
            let keys = SlicerKeys {
                shift: true,
                control: false,
            };
            self.choose_in_slicer(id, at, at, keys)?;
        }
        Ok(true)
    }

    /// Tab with a slicer selected: into it, to its header's buttons and its
    /// first item, and on out of it, as in Excel. Says whether it stays with
    /// the slicer.
    pub fn slicer_tab(&mut self, back: bool) -> bool {
        let Some((id, slicer)) = self.selected_slicer() else {
            return false;
        };
        let spot = self.slicer_focus().map(|f| f.1);
        let item = SlicerSpot::Item(0);
        let next = match (spot, back) {
            (None, true) => return false,
            (None, false) if slicer.show_header => Some(SlicerSpot::Multi),
            (None, false) | (Some(SlicerSpot::Clear), false) => Some(item),
            (Some(SlicerSpot::Multi), false) => Some(SlicerSpot::Clear),
            (Some(SlicerSpot::Item(_)), false) | (Some(SlicerSpot::Multi), true) => None,
            (Some(SlicerSpot::Clear), true) => Some(SlicerSpot::Multi),
            (Some(SlicerSpot::Item(_)), true) => slicer.show_header.then_some(SlicerSpot::Clear),
        };
        self.slicing.focus = next.map(|spot| ((self.sheet, id), spot));
        // Back from the first is the slicer itself.
        next.is_some() || back
    }

    /// Moves the keyboard to item `to` of the slicer it is among the items
    /// of, or the last. Says whether it was.
    pub fn slicer_to(&mut self, to: usize) -> bool {
        let Some((id, SlicerSpot::Item(_))) = self.slicer_focus() else {
            return false;
        };
        let count = self.slicer_view(id).map_or(0, |v| v.items.len());
        let to = SlicerSpot::Item(to.min(count.saturating_sub(1)));
        self.slicing.focus = Some(((self.sheet, id), to));
        true
    }

    /// Enter or Space in a slicer: presses the button the keyboard is on.
    /// Says whether it was in one.
    pub fn press_in_slicer(&mut self, control: bool) -> Result<bool, String> {
        let Some((id, spot)) = self.slicer_focus() else {
            return Ok(false);
        };
        match spot {
            SlicerSpot::Multi => self.toggle_slicer_multi(id),
            SlicerSpot::Clear => self.clear_slicer(id)?,
            SlicerSpot::Item(at) => {
                let keys = SlicerKeys {
                    control,
                    shift: false,
                };
                self.choose_in_slicer(id, at, at, keys)?;
            }
        }
        Ok(true)
    }

    /// Scrolls slicer `id` so that `row` is the first in view. No step to
    /// undo.
    pub fn scroll_slicer(&mut self, id: DrawingId, row: usize) {
        self.slicing.rows.insert((self.sheet, id), row);
    }

    // ---- Making and changing -------------------------------------------

    /// The columns or fields Insert Slicers offers: those of the PivotTable
    /// at the active cell, or else of the table there.
    pub fn slicer_choices(&self) -> Result<Vec<String>, &'static str> {
        const NOTHING: &str = "Select a cell in a table or a PivotTable to insert a slicer";
        if self.is_grouped() || self.on_chart_sheet() {
            return Err(NOTHING);
        }
        if let Some(index) = self.pivot_in_hand() {
            let fields = self.book.pivot_tables()[index].fields.iter();
            let fields = fields.filter(|f| f.formula.is_none());
            return Ok(fields.map(|f| f.name.clone()).collect());
        }
        let table = self.active_table().ok_or(NOTHING)?;
        Ok(table.columns.iter().map(|c| c.name.clone()).collect())
    }

    /// Makes a slicer of each of `fields` of the PivotTable or table at the
    /// active cell, one over another about the middle of the window, and
    /// selects the last. One undoable step.
    pub fn insert_slicers(&mut self, fields: &[String]) -> Result<(), String> {
        if fields.is_empty() || !self.commit() {
            return Ok(());
        }
        self.slicer_choices()?;
        // Its own sheet lets objects be put on it.
        if !self.may_add_drawing() {
            return Ok(());
        }
        let pivot = self.pivot_in_hand();
        let table = self.active_table().map(|t| t.name.clone());
        if pivot.is_some_and(|index| !self.pivots_open(&[index])) {
            return Ok(());
        }
        let anchors: Vec<Anchor> = (0..fields.len())
            .map(|n| self.new_slicer_anchor(n, pivot.is_some(), SLICER_SIZE))
            .collect();
        let sheet = self.sheet;
        let mut last = None;
        self.slicer_step(&[], |book| {
            for (field, anchor) in fields.iter().zip(anchors) {
                let made = match (pivot, &table) {
                    (Some(index), _) => {
                        let of = book.pivot_tables()[index].fields.iter();
                        let at = of.clone().position(|f| f.name == *field);
                        at.and_then(|at| book.add_pivot_slicer(sheet, anchor, index, at))
                    }
                    (None, Some(table)) => book.add_table_slicer(sheet, anchor, table, field),
                    (None, None) => None,
                };
                last = made.or(last);
            }
            Ok(pivot.into_iter().collect())
        })?;
        if let Some(id) = last {
            self.select_drawing(Some(id));
        }
        Ok(())
    }

    /// Where the `n`th slicer or timeline made at once goes, `size` large
    /// in EMU. A table's stays where it
    /// is when cells are moved or hidden, which its own filter does; a
    /// PivotTable's moves with them.
    pub(super) fn new_slicer_anchor(&self, n: usize, of_pivot: bool, emu: (i64, i64)) -> Anchor {
        let zoom = self.zoom();
        let size = |emu: i64| emu as f32 / zcel_core::EMU_PER_PIXEL as f32 * zoom;
        let (w, h) = (size(emu.0), size(emu.1));
        let middle = |start: f32, view: f32, frozen: f32, len: f32| {
            let room = view - frozen - len;
            start + (room / 2.).max(0.) + n as f32 * CASCADE * zoom
        };
        let rect = Rect {
            x: middle(
                self.col_span(0, self.origin.col),
                self.viewport_width,
                self.frozen_width(),
                w,
            ),
            y: middle(
                self.row_span(0, self.origin.row),
                self.viewport_height,
                self.frozen_height(),
                h,
            ),
            w,
            h,
        };
        let like = Anchor::TwoCell {
            from: Marker::default(),
            to: Marker::default(),
            follows: match of_pivot {
                true => Follows::Move,
                false => Follows::Stay,
            },
            size: Some((0, 0)),
        };
        self.anchor_at(&like, rect)
    }

    /// Takes slicer `id` away. A PivotTable that only it filtered by a
    /// field in none of its areas shows all again, as in Excel.
    pub(super) fn remove_slicer(&mut self, id: DrawingId) -> Result<(), String> {
        let Some(cache) = self.slicer_of(id).map(|s| s.cache.clone()) else {
            return Ok(());
        };
        if !self.may_change_all(&[id]) {
            return Ok(());
        }
        let last = {
            let of_cache = self.book.slicers().filter(|(_, _, s)| s.cache == cache);
            of_cache.count() == 1
        };
        let sheet = self.sheet;
        // A table keeps its filter, so nothing of it is touched.
        let pivots = self.book.slicer_pivots(&cache);
        let touched = match last && !pivots.is_empty() {
            true => vec![cache],
            false => Vec::new(),
        };
        self.slicer_step(&touched, |book| Ok(book.remove_slicer(sheet, id)))?;
        if self.slicer_of(id).is_none() && self.drawing == Some(id) {
            self.drawing = None;
        }
        Ok(())
    }

    /// Changes how slicer `id` looks, as one undoable step.
    pub fn change_slicer(&mut self, id: DrawingId, change: impl FnOnce(&mut Slicer)) {
        let before = DrawingStep::capture(self);
        self.book.change_slicer(self.sheet, id, change);
        self.record_drawings_since(before, self.undo.len());
    }

    /// What Slicer Settings shows of slicer `id`.
    pub fn slicer_settings(&self, id: DrawingId) -> Option<SlicerSettings> {
        let slicer = self.slicer_of(id)?;
        let cache = self.book.slicer_cache(&slicer.cache)?;
        Some(SlicerSettings {
            name: slicer.name.clone(),
            caption: slicer.caption.clone(),
            show_header: slicer.show_header,
            descending: cache.descending,
            custom_lists: cache.custom_lists,
            hide_no_data: cache.hide_no_data,
            mark_no_data: cache.cross != SlicerCross::None,
            no_data_last: cache.cross == SlicerCross::DataFirst,
            show_missing: (cache.source == SlicerSource::Pivot).then_some(cache.show_missing),
        })
    }

    /// The cache slicer `id` shows: its field, and the name formulas have.
    pub fn slicer_cache_of(&self, id: DrawingId) -> Option<&SlicerCache> {
        self.book.slicer_cache(&self.slicer_of(id)?.cache)
    }

    /// Sets slicer `id` as Slicer Settings says, as one undoable step.
    pub fn set_slicer_settings(
        &mut self,
        id: DrawingId,
        settings: &SlicerSettings,
    ) -> Result<(), String> {
        let name = settings.name.trim();
        if name.is_empty() {
            return Err("Type a name for the slicer".to_owned());
        }
        let sheet = self.sheet;
        if self.book.is_slicer_name_taken(name, Some((sheet, id))) {
            return Err(name_taken(name));
        }
        let Some(cache) = self.slicer_of(id).map(|s| s.cache.clone()) else {
            return Ok(());
        };
        let before = DrawingStep::capture(self);
        self.book.change_slicer(sheet, id, |s| {
            s.name = name.to_owned();
            s.caption.clone_from(&settings.caption);
            s.show_header = settings.show_header;
        });
        self.book.change_slicer_cache(&cache, |c| {
            c.descending = settings.descending;
            c.custom_lists = settings.custom_lists;
            c.hide_no_data = settings.hide_no_data;
            c.cross = match (settings.mark_no_data, settings.no_data_last) {
                (false, _) => SlicerCross::None,
                (true, true) => SlicerCross::DataFirst,
                (true, false) => SlicerCross::InPlace,
            };
            c.show_missing = settings.show_missing.unwrap_or(c.show_missing);
        });
        self.record_drawings_since(before, self.undo.len());
        Ok(())
    }

    /// The PivotTables slicer or timeline `id` can be connected to, and
    /// which it is. Empty for a table's slicer, which has its table alone.
    pub fn slicer_connections(&self, id: DrawingId) -> Vec<SlicerConnection> {
        let (on, offered) = if let Some(slicer) = self.slicer_of(id) {
            let cache = &slicer.cache;
            let offered = self.book.slicer_connections(cache);
            (self.book.slicer_pivots(cache), offered)
        } else if let Some(timeline) = self.book.timeline(self.sheet, id) {
            let cache = &timeline.cache;
            let offered = self.book.timeline_connections(cache);
            (self.book.timeline_pivots(cache), offered)
        } else {
            return Vec::new();
        };
        offered
            .into_iter()
            .map(|index| {
                let pivot = &self.book.pivot_tables()[index];
                SlicerConnection {
                    index,
                    name: pivot.name.clone(),
                    sheet: self.book.sheet_name(pivot.sheet).to_owned(),
                    connected: on.contains(&index),
                }
            })
            .collect()
    }

    /// Connects slicer or timeline `id` to the PivotTables `to` alone, as
    /// one undoable step.
    pub fn connect_slicer(&mut self, id: DrawingId, to: &[usize]) -> Result<(), String> {
        let slicer = self.slicer_of(id).map(|s| s.cache.clone());
        let is_slicer = slicer.is_some();
        let timeline = || Some(self.book.timeline(self.sheet, id)?.cache.clone());
        let Some(cache) = slicer.or_else(timeline) else {
            return Ok(());
        };
        let is = match is_slicer {
            true => self.book.slicer_pivots(&cache),
            false => self.book.timeline_pivots(&cache),
        };
        let add: Vec<usize> = to.iter().copied().filter(|i| !is.contains(i)).collect();
        let drop: Vec<usize> = is.into_iter().filter(|i| !to.contains(i)).collect();
        let both: Vec<usize> = add.iter().chain(&drop).copied().collect();
        if !self.pivots_open(&both) {
            return Ok(());
        }
        self.slicer_step(&[], |book| {
            for &index in &both {
                let on = add.contains(&index);
                match is_slicer {
                    true => book.connect_slicer(&cache, index, on),
                    false => book.connect_timeline(&cache, index, on),
                }
            }
            Ok(both)
        })
    }

    /// The slicers and timelines the PivotTable in hand can be connected
    /// to, in the order of the sheets, and which it is: what Filter
    /// Connections lists. Excel has the command off when there is none.
    pub fn filter_connections(&self) -> Vec<FilterConnection> {
        let Some(index) = self.pivot_in_hand() else {
            return Vec::new();
        };
        let book = &self.book;
        let pivot = &book.pivot_tables()[index];
        let slicers = book
            .slicers()
            .filter(|(_, _, s)| book.slicer_connections(&s.cache).contains(&index))
            .map(|(sheet, _, s)| {
                let on = pivot.slicers.contains(&s.cache);
                (sheet, &s.cache, &s.caption, &s.name, on)
            });
        let timelines = book
            .timelines()
            .filter(|(_, _, t)| book.timeline_connections(&t.cache).contains(&index))
            .map(|(sheet, _, t)| {
                let on = pivot.timelines.contains(&t.cache);
                (sheet, &t.cache, &t.caption, &t.name, on)
            });
        slicers
            .chain(timelines)
            .map(
                |(sheet, cache, caption, name, connected)| FilterConnection {
                    cache: cache.clone(),
                    caption: caption.clone(),
                    name: name.clone(),
                    sheet: book.sheet_name(sheet).to_owned(),
                    connected,
                },
            )
            .collect()
    }

    /// Connects PivotTable `index` to the slicers and timelines of the
    /// caches `to` and to none other of those there are, as one undoable
    /// step.
    pub fn connect_filters(&mut self, index: usize, to: &[String]) -> Result<(), String> {
        let Some(pivot) = self.book.pivot_tables().get(index) else {
            return Ok(());
        };
        let slicers = self.book.slicer_caches().iter().map(|c| (&c.name, true));
        let timelines = self.book.timeline_caches().iter().map(|c| (&c.name, false));
        let changed: Vec<(String, bool, bool)> = slicers
            .chain(timelines)
            .filter_map(|(cache, is_slicer)| {
                let list = match is_slicer {
                    true => &pivot.slicers,
                    false => &pivot.timelines,
                };
                let on = to.contains(cache);
                (list.contains(cache) != on).then(|| (cache.clone(), is_slicer, on))
            })
            .collect();
        if changed.is_empty() || !self.pivots_open(&[index]) {
            return Ok(());
        }
        self.slicer_step(&[], |book| {
            for (cache, is_slicer, on) in &changed {
                match is_slicer {
                    true => book.connect_slicer(cache, index, *on),
                    false => book.connect_timeline(cache, index, *on),
                }
            }
            Ok(vec![index])
        })
    }

    /// Before a step is recorded: slicers and timelines whose table or column it took
    /// away go with it, in the same step.
    pub(super) fn settle_slicers(&mut self, change: &mut Change) {
        // Lines inserted or deleted settle them themselves.
        let none = self.book.slicer_caches().is_empty() && self.book.timeline_caches().is_empty();
        if none || change.lines.is_some() {
            return;
        }
        let before = DrawingStep::capture(self);
        if self.book.settle_slicers() {
            change.drawings.get_or_insert(before);
        }
    }
}

#[cfg(test)]
mod tests {
    use zcel_core::{Book, CellRef, SheetProtection};

    use super::*;

    const PLAIN: SlicerKeys = SlicerKeys {
        control: false,
        shift: false,
    };
    const CONTROL: SlicerKeys = SlicerKeys {
        control: true,
        shift: false,
    };
    const SHIFT: SlicerKeys = SlicerKeys {
        control: false,
        shift: true,
    };

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// Sales by region and quarter, in A1:C7.
    fn list() -> GridState {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let rows = [
            ["Region", "Quarter", "Amount"],
            ["North", "Q1", "10"],
            ["South", "Q2", "20"],
            ["East", "Q1", "30"],
            ["West", "Q3", "40"],
            ["North", "Q2", "50"],
            ["East", "Q3", "60"],
        ];
        for (row, cells) in (0u32..).zip(rows) {
            for (col, text) in (0u32..).zip(cells) {
                book.set_input(sheet, CellRef::new(row, col), text).unwrap();
            }
        }
        let mut s = GridState::new(book);
        s.set_viewport(600., 900.);
        s.select(at("A1"), false);
        s
    }

    fn table() -> GridState {
        let mut s = list();
        let range = zcel_core::CellRange::new(at("A1"), at("C7"));
        s.insert_table(range, true).unwrap();
        s
    }

    fn pivot() -> GridState {
        let mut s = list();
        s.insert_pivot_table().unwrap();
        s.select(at("A4"), false);
        s
    }

    fn make(s: &mut GridState, fields: &[&str]) -> DrawingId {
        let fields: Vec<String> = fields.iter().map(|f| (*f).to_owned()).collect();
        s.insert_slicers(&fields).unwrap();
        s.selected_slicer().unwrap().0
    }

    /// `+` or `-` for each item, chosen or not, `~` for one with no data.
    fn items(s: &GridState, id: DrawingId) -> String {
        let view = s.slicer_view(id).unwrap();
        let one = |i: &SlicerItem| {
            let mark = if i.selected { "+" } else { "-" };
            let none = if i.has_data { "" } else { "~" };
            format!("{mark}{}{none}", i.label)
        };
        view.items.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn hidden(s: &GridState) -> Vec<u32> {
        let hides = |r: &u32| s.book.is_row_hidden(s.sheet(), *r);
        (0..8).filter(hides).map(|r| r + 1).collect()
    }

    fn shown(s: &GridState, cell: &str) -> String {
        s.book.display(s.sheet(), at(cell)).unwrap_or_default()
    }

    #[test]
    fn insert_slicers_offers_the_columns_and_makes_one_step_of_them_all() {
        let mut s = list();
        assert!(s.slicer_choices().is_err());
        let mut s2 = table();
        assert_eq!(
            s2.slicer_choices().unwrap(),
            ["Region", "Quarter", "Amount"]
        );
        let last = make(&mut s2, &["Region", "Quarter"]);
        assert_eq!(s2.book.slicers().count(), 2);
        assert_eq!(s2.slicer_view(last).unwrap().slicer.caption, "Quarter");
        // Each a little below and right of the one before.
        let corners: Vec<Rect> = s2.drawings().map(|d| s2.anchor_rect(&d.anchor)).collect();
        assert_eq!(corners[1].x - corners[0].x, 24.);
        assert_eq!(corners[1].y - corners[0].y, 24.);
        assert_eq!((corners[0].w, corners[0].h), (192., 265.));
        s2.undo();
        assert_eq!(s2.book.slicers().count(), 0);
        assert!(s2.book.slicer_caches().is_empty());
        s2.redo();
        assert_eq!(s2.book.slicers().count(), 2);
        s = pivot();
        assert_eq!(s.slicer_choices().unwrap().len(), 3);
    }

    #[test]
    fn clicks_choose_as_excels_do_each_one_step() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let all = "+East +North +South +West";
        assert_eq!(items(&s, id), all);
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        assert_eq!(items(&s, id), "-East +North -South -West");
        assert_eq!(hidden(&s), [3, 4, 5, 7]);
        // The only one chosen, clicked again, stays; nothing is recorded.
        let steps = s.undo.len();
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        assert_eq!(s.undo.len(), steps);
        s.choose_in_slicer(id, 3, 3, CONTROL).unwrap();
        assert_eq!(items(&s, id), "-East +North -South +West");
        // Shift runs from the item last clicked by itself.
        s.choose_in_slicer(id, 2, 2, SHIFT).unwrap();
        assert_eq!(items(&s, id), "-East +North +South -West");
        // A drag chooses what it runs over, and the last one off is all on.
        s.choose_in_slicer(id, 3, 2, PLAIN).unwrap();
        assert_eq!(items(&s, id), "-East -North +South +West");
        s.choose_in_slicer(id, 2, 3, CONTROL).unwrap();
        assert_eq!(items(&s, id), all);
        assert_eq!(hidden(&s), [0; 0]);
        for before in ["-East -North +South +West", "-East +North +South -West"] {
            s.undo();
            assert_eq!(items(&s, id), before);
        }
        s.clear_slicer(id).unwrap();
        assert_eq!(items(&s, id), all);
    }

    #[test]
    fn multi_select_makes_a_click_toggle_and_stays_through_clear() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let steps = s.undo.len();
        s.toggle_slicer_multi(id);
        assert_eq!(s.undo.len(), steps);
        assert_eq!(
            s.slicer_preview(id, 0, 1, PLAIN),
            [false, false, true, true]
        );
        s.choose_in_slicer(id, 0, 1, PLAIN).unwrap();
        assert_eq!(items(&s, id), "-East -North +South +West");
        s.clear_slicer(id).unwrap();
        assert!(s.slicer_view(id).unwrap().multi);
    }

    #[test]
    fn a_table_s_slicer_filters_its_own_sheet_from_another() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let (home, slicer) = (s.sheet(), s.selected_slicer().unwrap().1);
        s.add_sheet();
        let away = s.sheet();
        let anchor = s.new_slicer_anchor(0, false, SLICER_SIZE);
        let cache = slicer.cache.clone();
        let kind = DrawingKind::Slicer(Arc::new(Slicer::new("Region 1", &cache, "Region")));
        let other = s.book.add_drawing(away, anchor, kind, None).unwrap();
        s.choose_in_slicer(other, 0, 0, PLAIN).unwrap();
        s.switch_sheet(home);
        assert_eq!(hidden(&s), [2, 3, 5, 6]);
        assert_eq!(items(&s, id), "+East -North -South -West");
        s.undo();
        s.switch_sheet(home);
        assert_eq!(hidden(&s), [0; 0]);
    }

    #[test]
    fn a_pivot_table_is_worked_out_again_and_comes_back_with_one_undo() {
        let mut s = pivot();
        let id = make(&mut s, &["Quarter"]);
        let total = |s: &GridState| {
            let last = s.book.pivot_tables()[0].range.end;
            s.book.display(s.sheet(), last).unwrap()
        };
        assert_eq!(total(&s), "210");
        s.choose_in_slicer(id, 0, 0, PLAIN).unwrap();
        assert_eq!(items(&s, id), "+Q1 -Q2 -Q3");
        assert_eq!(total(&s), "40");
        s.undo();
        assert_eq!(
            (items(&s, id).as_str(), total(&s).as_str()),
            ("+Q1 +Q2 +Q3", "210")
        );
        s.redo();
        assert_eq!(total(&s), "40");
        // A field on no axis is filtered by its slicer alone: it going
        // takes the filter, and Undo brings both back.
        s.select_drawing(Some(id));
        assert!(s.delete_drawing());
        assert_eq!(total(&s), "210");
        assert_eq!(s.book.slicers().count(), 0);
        s.undo();
        assert_eq!(
            (items(&s, id).as_str(), total(&s).as_str()),
            ("+Q1 -Q2 -Q3", "40")
        );
    }

    #[test]
    fn a_table_s_slicer_deleted_leaves_the_filter() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        s.choose_in_slicer(id, 0, 0, PLAIN).unwrap();
        s.select_drawing(Some(id));
        s.delete_drawing();
        assert_eq!(s.book.slicers().count(), 0);
        assert_eq!(hidden(&s), [2, 3, 5, 6]);
        s.undo();
        assert_eq!(items(&s, id), "+East -North -South -West");
    }

    #[test]
    fn slicers_go_with_their_table_and_come_back_with_it() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        s.select(at("A2"), false);
        s.convert_table_to_range().unwrap();
        assert_eq!(s.book.slicers().count(), 0);
        s.undo();
        assert_eq!(items(&s, id), "+East +North +South +West");
        s.redo();
        assert_eq!(s.book.slicers().count(), 0);
    }

    #[test]
    fn a_pivot_table_removed_leaves_its_slicer_with_its_items() {
        let mut s = pivot();
        let id = make(&mut s, &["Quarter"]);
        s.select(at("A4"), false);
        s.remove_pivot().unwrap();
        assert_eq!(items(&s, id), "+Q1 +Q2 +Q3");
        assert!(s.slicer_connections(id).is_empty());
        s.undo();
        assert_eq!(s.slicer_connections(id).len(), 1);
        assert!(s.slicer_connections(id)[0].connected);
    }

    #[test]
    fn report_connections_filters_another_table_too() {
        let mut s = pivot();
        let id = make(&mut s, &["Quarter"]);
        s.choose_in_slicer(id, 0, 0, PLAIN).unwrap();
        let mut second = s.book.pivot_tables()[0].clone();
        second.name = "Second".into();
        second.slicers.clear();
        second.range = zcel_core::CellRange::single(at("H3"));
        for field in &mut second.fields {
            field.hidden = Vec::new();
        }
        let index = s.book.add_pivot_table(second);
        s.book.refresh_pivot(index).unwrap();
        let total = |s: &GridState| {
            let last = s.book.pivot_tables()[index].range.end;
            s.book.display(s.sheet(), last).unwrap()
        };
        assert_eq!(total(&s), "210");
        let offered = s.slicer_connections(id);
        assert_eq!(offered.len(), 2);
        assert!(offered[0].connected && !offered[1].connected);
        s.connect_slicer(id, &[0, index]).unwrap();
        assert_eq!(total(&s), "40");
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        assert_eq!(total(&s), "70");
        s.undo();
        s.undo();
        assert_eq!(total(&s), "210");
        assert!(!s.slicer_connections(id)[1].connected);
    }

    #[test]
    fn filter_connections_is_the_same_from_the_table_s_side() {
        let mut s = pivot();
        assert!(s.filter_connections().is_empty());
        let quarter = make(&mut s, &["Quarter"]);
        s.choose_in_slicer(quarter, 0, 0, PLAIN).unwrap();
        s.select(at("A4"), false);
        make(&mut s, &["Region"]);
        let mut second = s.book.pivot_tables()[0].clone();
        second.name = "Second".into();
        second.slicers.clear();
        second.range = zcel_core::CellRange::single(at("H3"));
        for field in &mut second.fields {
            field.hidden = Vec::new();
        }
        let index = s.book.add_pivot_table(second);
        s.book.refresh_pivot(index).unwrap();
        s.select_drawing(None);
        s.select(at("H4"), false);
        let listed = |s: &GridState| {
            let all = s.filter_connections().into_iter();
            all.map(|c| (c.caption, c.connected)).collect::<Vec<_>>()
        };
        let both = |quarter, region| {
            vec![
                ("Quarter".to_owned(), quarter),
                ("Region".to_owned(), region),
            ]
        };
        assert_eq!(listed(&s), both(false, false));
        let total = |s: &GridState| {
            let last = s.book.pivot_tables()[index].range.end;
            s.book.display(s.sheet(), last).unwrap()
        };
        let caches: Vec<String> = s
            .filter_connections()
            .into_iter()
            .map(|c| c.cache)
            .collect();
        s.connect_filters(index, &caches).unwrap();
        assert_eq!((listed(&s), total(&s)), (both(true, true), "40".into()));
        s.connect_filters(index, &caches[1..]).unwrap();
        assert_eq!(listed(&s), both(false, true));
        s.undo();
        assert_eq!(listed(&s), both(true, true));
        // Both connections were one step.
        s.undo();
        assert_eq!((listed(&s), total(&s)), (both(false, false), "210".into()));
        // Away from a PivotTable there is nothing to list.
        s.select(at("Z90"), false);
        assert!(s.filter_connections().is_empty());
    }

    #[test]
    fn a_slicer_is_copied_cut_and_pasted_in_a_step_each() {
        let mut s = pivot();
        let id = make(&mut s, &["Region"]);
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        let names = |s: &GridState| {
            let all = s.book.slicers().map(|(_, _, one)| one.name.clone());
            all.collect::<Vec<_>>()
        };
        let one = items(&s, id);
        s.select_drawing(Some(id));
        let copied = s.copy_drawing(None).unwrap();
        assert!(s.paste_drawing(&copied, true));
        assert_eq!(names(&s), ["Region", "Region 1"]);
        let second = s.selected_slicer().unwrap().0;
        assert_eq!(items(&s, second), one);
        // The two are of one cache, so a choice in one is the other's.
        s.choose_in_slicer(second, 0, 0, PLAIN).unwrap();
        assert_eq!(items(&s, id), items(&s, second));
        s.undo();
        assert_eq!(items(&s, id), one);
        s.undo();
        assert_eq!(names(&s), ["Region"]);
        s.redo();
        assert_eq!(names(&s), ["Region", "Region 1"]);
        s.undo();
        // The last cut and pasted is as it was, filter and all.
        s.select_drawing(Some(id));
        let cut = s.copy_drawing(None).unwrap();
        s.delete_drawing();
        assert_eq!(
            (s.book.slicers().count(), s.book.slicer_caches().len()),
            (0, 0)
        );
        assert!(s.paste_drawing(&cut, true));
        assert_eq!(names(&s), ["Region"]);
        let back = s.selected_slicer().unwrap().0;
        assert_eq!(items(&s, back), one);
        s.undo();
        assert_eq!(s.book.slicers().count(), 0);
        s.undo();
        assert_eq!(items(&s, id), one);
        // Another workbook has nothing for it to filter.
        let mut other = GridState::new(Book::new());
        assert!(!other.paste_drawing(&cut, false));
    }

    #[test]
    fn the_name_in_the_selection_pane_is_the_slicers_own() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let other = make(&mut s, &["Quarter"]);
        assert!(s.name_drawing(id, "Where"));
        let name = |s: &GridState| {
            let d = s.book.drawing(s.sheet(), id).unwrap();
            let DrawingKind::Slicer(slicer) = &d.kind else {
                panic!("not a slicer")
            };
            (d.name.clone(), slicer.name.clone())
        };
        assert_eq!(name(&s), ("Where".into(), "Where".into()));
        assert!(!s.name_drawing(other, "WHERE"), "names are one each");
        s.undo();
        assert_eq!(name(&s), ("Region".into(), "Region".into()));
    }

    #[test]
    fn deleting_the_sheet_of_a_slicer_takes_its_filter() {
        let mut s = pivot();
        let id = make(&mut s, &["Region"]);
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        let was = items(&s, id);
        s.select_drawing(Some(id));
        let cut = s.copy_drawing(None).unwrap();
        s.delete_drawing();
        s.add_sheet();
        assert!(s.paste_drawing(&cut, true));
        let away = s.sheet();
        let moved = s.selected_slicer().unwrap().0;
        let of = s.slicer_view(moved).unwrap().slicer.cache.clone();
        assert_eq!(items(&s, moved), was);
        s.remove_sheet().unwrap();
        assert_ne!(s.sheet(), away);
        assert!(s.book.slicer_cache(&of).is_none());
        assert!(s.book.pivot_tables().iter().all(|p| p.slicers.is_empty()));
        // The deletion cannot be undone; the step before it, the cut, can.
        s.undo();
        assert!(s.book.slicer_cache(&of).is_some());
        assert_eq!(s.book.slicer_pivots(&of).len(), 1);
    }

    #[test]
    fn the_keyboard_goes_into_a_slicer_and_about_it() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let spot = |s: &GridState| s.slicer_focus().map(|f| f.1);
        s.choose_in_slicer(id, 1, 1, PLAIN).unwrap();
        for _ in 0..3 {
            assert!(s.slicer_tab(false));
        }
        assert_eq!(spot(&s), Some(SlicerSpot::Item(0)));
        s.slicer_arrow(Direction::Down, false).unwrap();
        assert_eq!(spot(&s), Some(SlicerSpot::Item(1)));
        assert!(s.slicer_arrow(Direction::Down, false).unwrap());
        assert_eq!(items(&s, id), "-East +North -South -West");
        assert!(s.press_in_slicer(false).unwrap());
        assert_eq!(items(&s, id), "-East -North +South -West");
        s.slicer_arrow(Direction::Down, true).unwrap();
        assert_eq!(items(&s, id), "-East -North +South +West");
        s.slicer_arrow(Direction::Down, false).unwrap();
        assert_eq!(spot(&s), Some(SlicerSpot::Item(3)), "the last stays");
        s.slicer_to(0);
        assert_eq!(spot(&s), Some(SlicerSpot::Item(0)));
        s.slicer_to(9);
        assert_eq!(spot(&s), Some(SlicerSpot::Item(3)));
        assert!(!s.slicer_tab(false), "on to the next drawing");
        assert_eq!(spot(&s), None);
        assert!(s.slicer_tab(false));
        assert_eq!(spot(&s), Some(SlicerSpot::Multi));
        s.press_in_slicer(false).unwrap();
        assert!(s.slicer_view(id).unwrap().multi);
        s.slicer_tab(false);
        s.press_in_slicer(false).unwrap();
        assert_eq!(items(&s, id), "+East +North +South +West");
        assert!(s.leave_slicer());
        assert_eq!(s.selected_slicer().unwrap().0, id);
        assert!(!s.slicer_arrow(Direction::Down, false).unwrap());
    }

    #[test]
    fn settings_and_measures_are_a_step_each() {
        let mut s = table();
        let id = make(&mut s, &["Region", "Quarter"]);
        let mut set = s.slicer_settings(id).unwrap();
        assert_eq!((set.name.as_str(), set.show_missing), ("Quarter", None));
        set.name = "region".into();
        assert!(s.set_slicer_settings(id, &set).is_err());
        set.name = "Quarters".into();
        set.descending = true;
        set.show_header = false;
        s.set_slicer_settings(id, &set).unwrap();
        assert_eq!(items(&s, id), "+Q3 +Q2 +Q1");
        assert_eq!(s.slicer_settings(id).unwrap(), set);
        s.undo();
        assert_eq!(items(&s, id), "+Q1 +Q2 +Q3");
        // Two inches wide, 174 pixels of it the button.
        let measure = |s: &GridState, what| what_shows(s, id, what);
        assert_eq!(measure(&s, SlicerMeasure::Width), "2\"");
        assert_eq!(measure(&s, SlicerMeasure::ButtonWidth), "1.81\"");
        s.set_slicer_measure(id, SlicerMeasure::Columns, 2.);
        s.set_slicer_measure(id, SlicerMeasure::ButtonWidth, 1.);
        assert_eq!(measure(&s, SlicerMeasure::ButtonWidth), "1\"");
        assert_eq!(measure(&s, SlicerMeasure::Width), "2.22\"");
        s.undo();
        s.undo();
        assert_eq!(measure(&s, SlicerMeasure::Columns), "1");
        assert_eq!(measure(&s, SlicerMeasure::Width), "2\"");
        assert_eq!(SlicerMeasure::Width.step(2.76, true), 2.8);
        assert_eq!(SlicerMeasure::Width.step(2.8, false), 2.7);
        assert_eq!(SlicerMeasure::Width.parse(" 1.5\""), Ok(1.5));
        assert!(SlicerMeasure::Columns.parse("1.5").is_err());
    }

    fn what_shows(s: &GridState, id: DrawingId, what: SlicerMeasure) -> String {
        what.show(s.slicer_measure(id, what).unwrap())
    }

    #[test]
    fn slicers_and_shapes_are_moved_and_deleted_together() {
        let mut s = table();
        let slicer = make(&mut s, &["Region"]);
        let rect = Rect {
            x: 300.,
            y: 300.,
            w: 50.,
            h: 50.,
        };
        let oval = zcel_core::shape::gallery::by_label("Oval").unwrap();
        assert!(s.insert_shape(oval, rect, (false, false)));
        let shape = s.selected_drawing().unwrap().id;
        s.toggle_drawing(slicer);
        let place = |s: &GridState, id| {
            let rect = s.anchor_rect(&s.book.drawing(s.sheet(), id).unwrap().anchor);
            (rect.x.round(), rect.y.round())
        };
        let (was, own) = (place(&s, slicer), place(&s, shape));
        // Locked, the slicer stays, and the shape goes alone.
        s.change_slicer(slicer, |s| s.locked = true);
        assert!(s.move_drawings(10., 0.));
        assert_eq!(place(&s, slicer), was);
        assert_eq!(place(&s, shape), (own.0 + 10., own.1));
        // No group has a slicer in it.
        assert!(!s.can_group());
        assert!(s.delete_drawing());
        assert_eq!(s.drawings().count(), 0);
        s.undo();
        assert_eq!(s.drawings().count(), 2);
        assert!(s.slicer_view(slicer).is_some());
    }

    #[test]
    fn a_locked_slicer_stays_where_it_is() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        s.change_slicer(id, |s| s.locked = true);
        let steps = s.undo.len();
        s.nudge_drawing(5., 5.);
        assert_eq!(s.undo.len(), steps);
    }

    /// The Format Slicer pane changes nothing of a slicer on a protected
    /// sheet.
    #[test]
    fn a_protected_sheet_keeps_its_slicer_as_the_pane_has_it() {
        use crate::state::format_object::{FormatMemory, Value, What};
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        s.select_drawing(Some(id));
        let sheet = s.sheet();
        s.book
            .set_sheet_protection(sheet, Some(SheetProtection::default()));
        let mut memory = FormatMemory::default();
        s.follow_format(&mut memory);
        let (steps, was) = (s.undo.len(), s.book.drawing(sheet, id).cloned());
        for (what, value) in [
            (What::SlicerLocked, Value::On(true)),
            (What::SlicerColumns, Value::Number(3.)),
            (What::ButtonHeight, Value::Number(0.5)),
            (What::ButtonWidth, Value::Number(2.)),
            (What::Across, Value::Number(4.)),
        ] {
            assert!(!s.set_format(&mut memory, what, value), "{what:?}");
        }
        assert_eq!(s.undo.len(), steps);
        assert_eq!(s.book.drawing(sheet, id).cloned(), was);
    }

    #[test]
    fn protection_and_groups_keep_what_a_slicer_filters() {
        let mut s = table();
        let id = make(&mut s, &["Region"]);
        let sheet = s.sheet();
        s.book.set_sheet_protection(
            sheet,
            Some(SheetProtection {
                on: true,
                ..SheetProtection::default()
            }),
        );
        s.choose_in_slicer(id, 0, 0, PLAIN).unwrap();
        assert!(s.take_refusal().is_some());
        assert_eq!(items(&s, id), "+East +North +South +West");
        // Sheets protected with filters allowed take the choice.
        let allows = SheetProtection {
            on: true,
            auto_filter: true,
            ..SheetProtection::default()
        };
        s.book.set_sheet_protection(sheet, Some(allows));
        s.choose_in_slicer(id, 0, 0, PLAIN).unwrap();
        assert!(s.take_refusal().is_none());
        assert_eq!(items(&s, id), "+East -North -South -West");
        assert_eq!(shown(&s, "A1"), "Region");
    }
}
