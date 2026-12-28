//! Sparklines: the small charts that sit inside single cells, each
//! reading a row or column of numbers. They come in groups that share a
//! kind, colours and axis settings.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::Book;
use crate::chart::{Mark, Source};
use crate::{CellRange, CellRef, Color, LineEdit, MAX_COLS, MAX_ROWS, SheetId, formula};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SparklineKind {
    #[default]
    Line,
    Column,
    /// A bar up for a gain and down for a loss, all the same size.
    WinLoss,
}

/// What a sparkline does where a cell is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmptyAs {
    #[default]
    Gap,
    Zero,
    /// A line carries on to the next point.
    Span,
}

/// Where one end of a sparkline's value axis comes from.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum AxisBound {
    /// Each sparkline's own smallest or largest value.
    #[default]
    Individual,
    /// The smallest or largest value in the whole group.
    Group,
    Custom(f64),
}

/// The colours of a group. A file always gives all eight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SparklineColors {
    pub series: Color,
    pub negative: Color,
    pub axis: Color,
    pub markers: Color,
    pub first: Color,
    pub last: Color,
    pub high: Color,
    pub low: Color,
}

impl Default for SparklineColors {
    /// The colours Excel gives a new group.
    fn default() -> Self {
        let accent = Color::rgb(0xD00000);
        Self {
            series: Color::rgb(0x376092),
            negative: accent,
            axis: Color::BLACK,
            markers: accent,
            first: accent,
            last: accent,
            high: accent,
            low: accent,
        }
    }
}

/// Why a sparkline group's cells or data were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SparklineRangeError {
    /// There is no sparkline in the cell named.
    NoSparkline,
    /// The cells to draw in are not one row or column.
    Location,
    /// The data is not one range of cells.
    Data,
    /// One sparkline's data is not one row or column.
    NotOneLine,
    /// The data has neither as many rows nor as many columns as there
    /// are cells to draw in.
    Mismatch,
}

/// One sparkline: the cell it is drawn in and the cells it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sparkline {
    pub at: CellRef,
    /// A range, as a formula without its `=`: `Sheet1!B2:F2`.
    pub formula: String,
}

/// Sparklines that share their looks.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SparklineGroup {
    pub kind: SparklineKind,
    pub colors: SparklineColors,
    /// Line width in points.
    pub line_weight: Option<f32>,
    /// Which points are picked out.
    pub markers: bool,
    pub high: bool,
    pub low: bool,
    pub first: bool,
    pub last: bool,
    pub negative: bool,
    /// A line is drawn at zero.
    pub show_axis: bool,
    /// Hidden rows and columns are read too.
    pub show_hidden: bool,
    pub right_to_left: bool,
    /// The dates the points are spaced by, as a range formula, which zcel
    /// keeps but does not space by.
    pub date_axis: Option<String>,
    pub empty_as: EmptyAs,
    pub min: AxisBound,
    pub max: AxisBound,
    pub sparklines: Vec<Sparkline>,
}

impl SparklineGroup {
    /// A group of `kind` with Excel's defaults.
    pub fn new(kind: SparklineKind) -> Self {
        Self {
            kind,
            ..Self::default()
        }
    }
}

/// A sheet's sparkline groups, with where each sparkline is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sparklines {
    groups: Vec<Arc<SparklineGroup>>,
    /// The group and the sparkline in it drawn in each cell. A cell named
    /// twice shows the last, as Excel does.
    by_cell: BTreeMap<CellRef, (u32, u32)>,
}

impl Sparklines {
    /// These with what they and their dates read as `rewrite` writes it,
    /// or `None` when that changes nothing.
    pub(super) fn with_formulas(&self, rewrite: &dyn Fn(&str) -> Option<String>) -> Option<Self> {
        let any = std::cell::Cell::new(false);
        let new = self.map(|group| {
            let mut group = group.clone();
            let reads = group.sparklines.iter_mut().map(|s| &mut s.formula);
            for f in reads.chain(&mut group.date_axis) {
                if let Some(text) = rewrite(f) {
                    *f = text;
                    any.set(true);
                }
            }
            group
        });
        any.get().then_some(new)
    }

    /// The groups in the colours a change of theme gives them.
    pub(super) fn rethemed(&self, change: &crate::theme::Retheme<'_>) -> Self {
        let groups = self.groups.iter().map(|group| {
            let mut group = (**group).clone();
            let c = &mut group.colors;
            for color in [
                &mut c.series,
                &mut c.negative,
                &mut c.axis,
                &mut c.markers,
                &mut c.first,
                &mut c.last,
                &mut c.high,
                &mut c.low,
            ] {
                *color = change.color(*color);
            }
            Arc::new(group)
        });
        Self::new(groups.collect())
    }

    fn new(groups: Vec<Arc<SparklineGroup>>) -> Self {
        let mut by_cell = BTreeMap::new();
        for (g, group) in groups.iter().enumerate() {
            for (i, sparkline) in group.sparklines.iter().enumerate() {
                by_cell.insert(sparkline.at, (g as u32, i as u32));
            }
        }
        Self { groups, by_cell }
    }

    pub fn groups(&self) -> &[Arc<SparklineGroup>] {
        &self.groups
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    /// The sparklines drawn in the cells of `range`, in reading order,
    /// each with its group.
    pub fn in_range(
        &self,
        range: CellRange,
    ) -> impl Iterator<Item = (&SparklineGroup, &Sparkline)> + '_ {
        let last = CellRef::new(range.end.row, u32::MAX);
        self.by_cell
            .range(CellRef::new(range.start.row, 0)..=last)
            .filter(move |(at, _)| at.col >= range.start.col && at.col <= range.end.col)
            .map(|(_, (g, i))| {
                let group = &self.groups[*g as usize];
                (&**group, &group.sparklines[*i as usize])
            })
    }

    /// The group and sparkline indices of the sparklines in `range`.
    fn in_range_indices(&self, range: CellRange) -> impl Iterator<Item = (u32, u32)> + '_ {
        let last = CellRef::new(range.end.row, u32::MAX);
        self.by_cell
            .range(CellRef::new(range.start.row, 0)..=last)
            .filter(move |(at, _)| range.contains_col(at.col))
            .map(|(_, gi)| *gi)
    }

    /// The groups of the sparklines in `range`, each holding only those,
    /// in the order of the groups.
    fn groups_in(&self, range: CellRange) -> Vec<SparklineGroup> {
        let mut found: BTreeMap<u32, SparklineGroup> = BTreeMap::new();
        let last = CellRef::new(range.end.row, u32::MAX);
        for (at, (g, i)) in self.by_cell.range(CellRef::new(range.start.row, 0)..=last) {
            if !range.contains_col(at.col) {
                continue;
            }
            let group = &self.groups[*g as usize];
            found
                .entry(*g)
                .or_insert_with(|| SparklineGroup {
                    sparklines: Vec::new(),
                    ..(**group).clone()
                })
                .sparklines
                .push(group.sparklines[*i as usize].clone());
        }
        found.into_values().collect()
    }

    /// The groups with `change` made to each; one left without sparklines
    /// goes.
    fn map(&self, change: impl Fn(&SparklineGroup) -> SparklineGroup) -> Self {
        Self::new(
            self.groups
                .iter()
                .map(|g| change(g))
                .filter(|g| !g.sparklines.is_empty())
                .map(Arc::new)
                .collect(),
        )
    }
}

/// The range a sparkline copied `(rows, cols)` away reads, shifted as a
/// copied formula's references are; `None` when it would leave the sheet,
/// as Excel then leaves the copy out of the file.
fn shifted(formula: &str, rows: i64, cols: i64) -> Option<String> {
    let moved = formula::shift_references(formula, rows, cols);
    (!moved.contains("#REF!")).then_some(moved)
}

/// `at` moved `(rows, cols)`, if it stays on the sheet.
fn offset(at: CellRef, (rows, cols): (i64, i64)) -> Option<CellRef> {
    let row = u32::try_from(i64::from(at.row) + rows).ok()?;
    let col = u32::try_from(i64::from(at.col) + cols).ok()?;
    (row < MAX_ROWS && col < MAX_COLS).then(|| CellRef::new(row, col))
}

/// Every sheet's sparklines, kept to undo a change to them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SparklineSnapshot(Vec<(SheetId, Sparklines)>);

impl Book {
    /// A sheet's sparklines.
    pub fn sparklines(&self, sheet: SheetId) -> Option<&Sparklines> {
        self.grid(sheet).map(|g| &g.sparklines)
    }

    /// Sets a sheet's sparkline groups, as a file has them.
    pub fn set_sparkline_groups(&mut self, sheet: SheetId, groups: Vec<SparklineGroup>) {
        if let Some(grid) = self.grid_mut(sheet) {
            grid.sparklines = Sparklines::new(
                groups
                    .into_iter()
                    .filter(|g| !g.sparklines.is_empty())
                    .map(Arc::new)
                    .collect(),
            );
        }
    }

    /// Adds a group to a sheet. Its cells lose the sparklines they had.
    pub fn add_sparkline_group(&mut self, sheet: SheetId, group: SparklineGroup) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let taken: Vec<CellRef> = group.sparklines.iter().map(|s| s.at).collect();
        let mut kept = grid.sparklines.map(|g| {
            let mut g = g.clone();
            g.sparklines.retain(|s| !taken.contains(&s.at));
            g
        });
        if !group.sparklines.is_empty() {
            kept.groups.push(Arc::new(group));
        }
        grid.sparklines = Sparklines::new(kept.groups);
    }

    /// Takes the sparklines off the cells of `range`. Says whether there
    /// were any.
    pub fn clear_sparklines(&mut self, sheet: SheetId, range: CellRange) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        if grid.sparklines.in_range(range).next().is_none() {
            return false;
        }
        grid.sparklines = grid.sparklines.map(|g| {
            let mut g = g.clone();
            g.sparklines.retain(|s| !range.contains(s.at));
            g
        });
        true
    }

    /// The sparklines drawn in the cells of `range`, as groups holding
    /// only those, for a copy.
    pub fn sparkline_groups_in(&self, sheet: SheetId, range: CellRange) -> Vec<SparklineGroup> {
        self.sparklines(sheet)
            .map(|s| s.groups_in(range))
            .unwrap_or_default()
    }

    /// Pastes copied sparklines (from [`Book::sparkline_groups_in`]) into
    /// `dest`, once for each of `offsets` (rows and columns from where each
    /// was), as Excel's Paste does: the sparklines in `dest` go first, and
    /// each copied group comes again as one new group. The range each copy
    /// reads shifts as a copied formula's references do; a copy whose
    /// range would leave the sheet is left out. Copied from the sheet
    /// named `from` onto another, the ranges that read `from` read the
    /// sheet pasted on instead, as Excel has it.
    pub fn paste_sparklines(
        &mut self,
        sheet: SheetId,
        dest: CellRange,
        from: Option<&str>,
        groups: &[SparklineGroup],
        offsets: &[(i64, i64)],
    ) {
        if self.grid(sheet).is_none() {
            return;
        }
        let here = self.sheet_name(sheet).to_owned();
        let elsewhere = from.filter(|name| !name.eq_ignore_ascii_case(&here));
        self.clear_sparklines(sheet, dest);
        for group in groups {
            let sparklines: Vec<Sparkline> = offsets
                .iter()
                .flat_map(|&(rows, cols)| {
                    let here = &here;
                    group.sparklines.iter().filter_map(move |s| {
                        let formula = shifted(&s.formula, rows, cols)?;
                        let formula = match elsewhere {
                            Some(old) => {
                                formula::rename_sheet_references(&formula, old, Some(here))
                            }
                            None => formula,
                        };
                        Some(Sparkline {
                            at: offset(s.at, (rows, cols))?,
                            formula,
                        })
                    })
                })
                .collect();
            if !sparklines.is_empty() {
                self.add_sparkline_group(
                    sheet,
                    SparklineGroup {
                        sparklines,
                        ..group.clone()
                    },
                );
            }
        }
    }

    /// Fills sparklines from `source` into `dest` beside it, down (or up)
    /// when `vertical`, else across, as Excel's fills do: each cell of
    /// `dest` takes the sparkline of the source cell it repeats, joining
    /// that sparkline's group with its range shifted, and loses its own
    /// sparkline when that cell has none.
    pub fn fill_sparklines(
        &mut self,
        sheet: SheetId,
        source: CellRange,
        dest: CellRange,
        vertical: bool,
    ) {
        let Some(grid) = self.grid_mut(sheet) else {
            return;
        };
        let current = &grid.sparklines;
        let from: Vec<(usize, Sparkline)> = current
            .by_cell
            .iter()
            .filter(|(at, _)| source.contains(**at))
            .map(|(_, (g, i))| {
                let g = *g as usize;
                (g, current.groups[g].sparklines[*i as usize].clone())
            })
            .collect();
        if from.is_empty() && current.in_range(dest).next().is_none() {
            return;
        }
        let mut groups: Vec<SparklineGroup> = current
            .groups
            .iter()
            .map(|g| {
                let mut g = (**g).clone();
                g.sparklines.retain(|s| !dest.contains(s.at));
                g
            })
            .collect();
        let line = |at: CellRef| i64::from(if vertical { at.row } else { at.col });
        let len = line(source.end) - line(source.start) + 1;
        let (d0, d1) = (line(dest.start), line(dest.end));
        for (g, sparkline) in from {
            // The first line of `dest` that repeats this sparkline's, then
            // every `len` lines on.
            let own = line(sparkline.at);
            let first = own + (d0 - own).div_euclid(len) * len;
            let first = if first < d0 { first + len } else { first };
            let mut to = first;
            while to <= d1 {
                let delta = if vertical {
                    (to - own, 0)
                } else {
                    (0, to - own)
                };
                if let (Some(at), Some(formula)) = (
                    offset(sparkline.at, delta),
                    shifted(&sparkline.formula, delta.0, delta.1),
                ) {
                    groups[g].sparklines.push(Sparkline { at, formula });
                }
                to += len;
            }
        }
        grid.sparklines = Sparklines::new(
            groups
                .into_iter()
                .filter(|g| !g.sparklines.is_empty())
                .map(Arc::new)
                .collect(),
        );
    }

    /// Moves sparklines with cells cut from `source` on `from` and pasted
    /// at `to` on `sheet`, as Excel does: ranges anywhere that read only
    /// cut cells follow them, the sparklines in the cut cells move with
    /// them on the same sheet (onto another sheet they stay, as in Excel),
    /// and the sparklines where the cells land go.
    pub fn move_sparklines(
        &mut self,
        from: SheetId,
        source: CellRange,
        sheet: SheetId,
        to: CellRef,
    ) {
        let delta = (
            i64::from(to.row) - i64::from(source.start.row),
            i64::from(to.col) - i64::from(source.start.col),
        );
        let Some(end) = offset(source.end, delta) else {
            return;
        };
        if self.grid(from).is_none() || self.grid(sheet).is_none() {
            return;
        }
        let dest = CellRange::new(to, end);
        let from_name = self.sheet_name(from).to_owned();
        let dest_name = self.sheet_name(sheet).to_owned();
        let same = from == sheet;
        // What lands takes the place of what was there.
        if let Some(grid) = self.grid_mut(sheet) {
            grid.sparklines = grid.sparklines.map(|g| {
                let mut g = g.clone();
                g.sparklines
                    .retain(|s| !dest.contains(s.at) || same && source.contains(s.at));
                g
            });
        }
        self.rewrite_sparklines(
            &|on, at| match offset(at, delta) {
                Some(moved) if same && on == from && source.contains(at) => Some(moved),
                _ => Some(at),
            },
            &|on, reads| {
                let on_source = |prefix: Option<&str>| match prefix {
                    None => on == from,
                    Some(name) => name.eq_ignore_ascii_case(&from_name),
                };
                formula::move_references(reads, &on_source, source, delta, Some(&dest_name), None)
            },
        );
    }

    /// The numbers a sparkline reads, as of now: `None` where a cell
    /// holds no number.
    pub fn sparkline_values(
        &self,
        sheet: SheetId,
        group: &SparklineGroup,
        sparkline: &Sparkline,
    ) -> Vec<Option<f64>> {
        let source = Source {
            formula: Some(sparkline.formula.clone()),
            ..Source::default()
        };
        self.chart_source(sheet, &source, !group.show_hidden)
            .0
            .into_iter()
            .map(|(number, _)| number)
            .collect()
    }

    /// The dates a group's points are spaced by, as of now, one for each
    /// value its sparklines read: `None` for a group without a date axis.
    pub fn sparkline_dates(
        &self,
        sheet: SheetId,
        group: &SparklineGroup,
    ) -> Option<Vec<Option<f64>>> {
        let source = Source {
            formula: Some(group.date_axis.clone()?),
            ..Source::default()
        };
        Some(
            self.chart_source(sheet, &source, !group.show_hidden)
                .0
                .into_iter()
                .map(|(number, _)| number)
                .collect(),
        )
    }

    /// The group of the sparkline in `at`, if there is one there.
    pub fn sparkline_group_at(&self, sheet: SheetId, at: CellRef) -> Option<&SparklineGroup> {
        let sparklines = self.sparklines(sheet)?;
        let (g, _) = sparklines.by_cell.get(&at)?;
        Some(&sparklines.groups[*g as usize])
    }

    /// Gives every group with a sparkline in `range` the looks of
    /// `looks`: its kind, colours, points, axes and dates, all but its
    /// sparklines. Says whether there was such a group.
    pub fn set_sparkline_looks(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        looks: &SparklineGroup,
    ) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let touched: Vec<u32> = grid
            .sparklines
            .in_range_indices(range)
            .map(|(g, _)| g)
            .collect();
        if touched.is_empty() {
            return false;
        }
        let groups = grid
            .sparklines
            .groups
            .iter()
            .enumerate()
            .map(|(g, group)| {
                if touched.contains(&(g as u32)) {
                    Arc::new(SparklineGroup {
                        sparklines: group.sparklines.clone(),
                        ..looks.clone()
                    })
                } else {
                    group.clone()
                }
            })
            .collect();
        grid.sparklines = Sparklines::new(groups);
        true
    }

    /// The groups as they are, to change and put back with
    /// [`Book::put_sparkline_groups`].
    fn sparkline_groups_owned(&self, sheet: SheetId) -> Vec<SparklineGroup> {
        self.sparklines(sheet)
            .map(|s| s.groups.iter().map(|g| (**g).clone()).collect())
            .unwrap_or_default()
    }

    /// Replaces a sheet's groups, dropping those left without sparklines.
    /// Says whether anything changed.
    fn put_sparkline_groups(&mut self, sheet: SheetId, groups: Vec<SparklineGroup>) -> bool {
        let Some(grid) = self.grid_mut(sheet) else {
            return false;
        };
        let new = Sparklines::new(
            groups
                .into_iter()
                .filter(|g| !g.sparklines.is_empty())
                .map(Arc::new)
                .collect(),
        );
        if new == grid.sparklines {
            return false;
        }
        grid.sparklines = new;
        true
    }

    /// The indices of the groups with a sparkline in `range`.
    fn groups_touched(&self, sheet: SheetId, range: CellRange) -> Vec<usize> {
        let mut touched: Vec<usize> = self
            .sparklines(sheet)
            .map(|s| s.in_range_indices(range).map(|(g, _)| g as usize).collect())
            .unwrap_or_default();
        touched.sort_unstable();
        touched.dedup();
        touched
    }

    /// Excel's Sparkline > Group: the sparklines in `range` join the
    /// group of the one in `active`, taking its settings, and leave the
    /// groups they were in; the sparklines of that group outside `range`
    /// stay in it. Says whether anything changed: nothing does unless
    /// `active` holds a sparkline and `range` one of another group.
    pub fn group_sparklines(&mut self, sheet: SheetId, range: CellRange, active: CellRef) -> bool {
        let Some(&(target, _)) = self.sparklines(sheet).and_then(|s| s.by_cell.get(&active)) else {
            return false;
        };
        let target = target as usize;
        let mut groups = self.sparkline_groups_owned(sheet);
        let mut joining = Vec::new();
        for (g, group) in groups.iter_mut().enumerate() {
            if g == target {
                continue;
            }
            let (moved, kept) = group
                .sparklines
                .drain(..)
                .partition(|s| range.contains(s.at));
            group.sparklines = kept;
            joining.extend::<Vec<Sparkline>>(moved);
        }
        if joining.is_empty() {
            return false;
        }
        groups[target].sparklines.extend(joining);
        self.put_sparkline_groups(sheet, groups)
    }

    /// Excel's Sparkline > Ungroup: each sparkline in `range` leaves its
    /// group for a group of its own with the same settings, just after
    /// it. Says whether anything changed.
    pub fn ungroup_sparklines(&mut self, sheet: SheetId, range: CellRange) -> bool {
        let mut groups = Vec::new();
        for group in self.sparkline_groups_owned(sheet) {
            let (alone, kept): (Vec<Sparkline>, Vec<Sparkline>) = group
                .sparklines
                .iter()
                .cloned()
                .partition(|s| range.contains(s.at));
            let looks = SparklineGroup {
                sparklines: Vec::new(),
                ..group
            };
            groups.push(SparklineGroup {
                sparklines: kept,
                ..looks.clone()
            });
            for sparkline in alone {
                groups.push(SparklineGroup {
                    sparklines: vec![sparkline],
                    ..looks.clone()
                });
            }
        }
        self.put_sparkline_groups(sheet, groups)
    }

    /// Excel's Clear Selected Sparkline Groups: every group with a
    /// sparkline in `range` goes, whole. Says whether there was one.
    pub fn clear_sparkline_groups(&mut self, sheet: SheetId, range: CellRange) -> bool {
        let touched = self.groups_touched(sheet, range);
        if touched.is_empty() {
            return false;
        }
        let groups = self
            .sparkline_groups_owned(sheet)
            .into_iter()
            .enumerate()
            .filter(|(g, _)| !touched.contains(g))
            .map(|(_, g)| g)
            .collect();
        self.put_sparkline_groups(sheet, groups)
    }

    /// The theme's colours, in the order files number them: the file's
    /// theme, or the Office theme.
    pub fn theme_colors(&self) -> Vec<u32> {
        let theme = &self.table_looks().theme;
        if theme.is_empty() {
            super::table_styles::OFFICE_THEME.to_vec()
        } else {
            theme.clone()
        }
    }

    /// Gives every group with a sparkline in `range` style `style` of
    /// [`SPARKLINE_STYLES`](super::sparkline_styles::SPARKLINE_STYLES):
    /// its seven colours, in this book's theme, as Excel's style gallery
    /// does. Says whether there was such a group.
    pub fn set_sparkline_style(&mut self, sheet: SheetId, range: CellRange, style: usize) -> bool {
        let Some(style) = super::sparkline_styles::SPARKLINE_STYLES.get(style) else {
            return false;
        };
        let touched = self.groups_touched(sheet, range);
        if touched.is_empty() {
            return false;
        }
        let theme = self.theme_colors();
        let mut groups = self.sparkline_groups_owned(sheet);
        for g in touched {
            groups[g].colors = style.apply(groups[g].colors, &theme);
        }
        self.put_sparkline_groups(sheet, groups);
        true
    }

    /// The one range `data` names, with its sheet, or why not.
    fn sparkline_data_range(
        &self,
        sheet: SheetId,
        data: &str,
    ) -> Result<(SheetId, CellRange), SparklineRangeError> {
        match self.chart_ranges(sheet, data).as_deref() {
            Some([one]) => Ok(*one),
            _ => Err(SparklineRangeError::Data),
        }
    }

    /// `range` on `on` as a sparkline reads it: `Sheet1!A1:E1`.
    fn sparkline_formula(&self, on: SheetId, range: CellRange) -> String {
        format!("{}!{range}", formula::quote_sheet_name(self.sheet_name(on)))
    }

    /// The ranges `count` sparklines read of the cells `data` names, as
    /// Excel's Create and Edit Sparklines dialogs share them out: one
    /// sparkline reads a single row or column; several read a row each
    /// when there are as many rows, else a column each when there are as
    /// many columns.
    pub fn sparkline_data_ranges(
        &self,
        sheet: SheetId,
        data: &str,
        count: u32,
    ) -> Result<Vec<String>, SparklineRangeError> {
        let (on, range) = self.sparkline_data_range(sheet, data)?;
        let (top, left) = (range.start.row, range.start.col);
        let ranges: Vec<CellRange> = if count == 1 {
            if range.rows() != 1 && range.cols() != 1 {
                return Err(SparklineRangeError::NotOneLine);
            }
            vec![range]
        } else if range.rows() == count {
            (0..count)
                .map(|i| {
                    CellRange::new(
                        CellRef::new(top + i, left),
                        CellRef::new(top + i, range.end.col),
                    )
                })
                .collect()
        } else if range.cols() == count {
            (0..count)
                .map(|i| {
                    CellRange::new(
                        CellRef::new(top, left + i),
                        CellRef::new(range.end.row, left + i),
                    )
                })
                .collect()
        } else {
            return Err(SparklineRangeError::Mismatch);
        };
        Ok(ranges
            .into_iter()
            .map(|r| self.sparkline_formula(on, r))
            .collect())
    }

    /// Excel's Edit Group Location & Data: the group of the sparkline in
    /// `at` is drawn in the cells of `location`, one row or column of
    /// cells, reading `data` shared out as
    /// [`Book::sparkline_data_ranges`] does; it keeps its settings. Cells
    /// of `location` holding another group's sparkline lose it.
    pub fn edit_sparkline_group(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        data: &str,
        location: CellRange,
    ) -> Result<(), SparklineRangeError> {
        let Some(&(target, _)) = self.sparklines(sheet).and_then(|s| s.by_cell.get(&at)) else {
            return Err(SparklineRangeError::NoSparkline);
        };
        if location.rows() != 1 && location.cols() != 1 {
            return Err(SparklineRangeError::Location);
        }
        let count = location.rows().max(location.cols());
        let formulas = self.sparkline_data_ranges(sheet, data, count)?;
        let cells = (0..count).map(|i| {
            if location.rows() == 1 {
                CellRef::new(location.start.row, location.start.col + i)
            } else {
                CellRef::new(location.start.row + i, location.start.col)
            }
        });
        let sparklines: Vec<Sparkline> = cells
            .zip(formulas)
            .map(|(at, formula)| Sparkline { at, formula })
            .collect();
        let mut groups = self.sparkline_groups_owned(sheet);
        for (g, group) in groups.iter_mut().enumerate() {
            if g != target as usize {
                group.sparklines.retain(|s| !location.contains(s.at));
            }
        }
        groups[target as usize].sparklines = sparklines;
        self.put_sparkline_groups(sheet, groups);
        Ok(())
    }

    /// Excel's Edit Single Sparkline's Data: the sparkline in `at` reads
    /// `data`, which must be one row or column of cells.
    pub fn edit_sparkline_data(
        &mut self,
        sheet: SheetId,
        at: CellRef,
        data: &str,
    ) -> Result<(), SparklineRangeError> {
        let Some(&(g, i)) = self.sparklines(sheet).and_then(|s| s.by_cell.get(&at)) else {
            return Err(SparklineRangeError::NoSparkline);
        };
        let formula = self
            .sparkline_data_ranges(sheet, data, 1)?
            .pop()
            .expect("one range for one sparkline");
        let mut groups = self.sparkline_groups_owned(sheet);
        groups[g as usize].sparklines[i as usize].formula = formula;
        self.put_sparkline_groups(sheet, groups);
        Ok(())
    }

    /// The smallest and largest value any sparkline of a group reads, for
    /// groups whose sparklines share an axis.
    pub fn sparkline_group_range(
        &self,
        sheet: SheetId,
        group: &SparklineGroup,
    ) -> Option<(f64, f64)> {
        if group.min != AxisBound::Group && group.max != AxisBound::Group {
            return None;
        }
        group
            .sparklines
            .iter()
            .flat_map(|s| self.sparkline_values(sheet, group, s))
            .flatten()
            .fold(None, |range, v| match range {
                None => Some((v, v)),
                Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
            })
    }

    /// Moves every sparkline of every sheet with `at`, which is given the
    /// sheet it is on and may drop it, and rewrites the ranges they and
    /// their groups' dates read with `reads`.
    fn rewrite_sparklines(
        &mut self,
        at: &dyn Fn(SheetId, CellRef) -> Option<CellRef>,
        reads: &dyn Fn(SheetId, &str) -> String,
    ) {
        for data in &mut self.sheets {
            if data.grid.sparklines.is_empty() {
                continue;
            }
            let sheet = data.id;
            let new = data.grid.sparklines.map(|g| {
                let mut g = g.clone();
                g.sparklines = g
                    .sparklines
                    .iter()
                    .filter_map(|s| {
                        Some(Sparkline {
                            at: at(sheet, s.at)?,
                            formula: reads(sheet, &s.formula),
                        })
                    })
                    .collect();
                g.date_axis = g.date_axis.as_deref().map(|f| reads(sheet, f));
                g
            });
            if new != data.grid.sparklines {
                data.grid.sparklines = new;
            }
        }
    }

    /// Moves sparklines, and the ranges they read, with the rows and
    /// columns of `sheet`. One in a deleted cell goes with it.
    pub(super) fn edit_lines_in_sparklines(&mut self, sheet: SheetId, edit: &LineEdit) {
        let names: Vec<(SheetId, String)> =
            self.sheets.iter().map(|s| (s.id, s.name.clone())).collect();
        self.rewrite_sparklines(
            &|on, at| {
                if on == sheet {
                    edit.map_cell(at)
                } else {
                    Some(at)
                }
            },
            &|on, reads| {
                formula::adjust_references(reads, edit, &|name| match name {
                    None => on == sheet,
                    Some(name) => names
                        .iter()
                        .any(|(id, n)| *id == sheet && n.eq_ignore_ascii_case(name)),
                })
            },
        );
    }

    /// Follows a sheet's new name in the ranges sparklines read.
    pub(super) fn rename_sheet_in_sparklines(&mut self, old: &str, new: Option<&str>) {
        self.rewrite_sparklines(&|_, at| Some(at), &|_, reads| {
            formula::rename_sheet_references(reads, old, new)
        });
    }

    /// Every sheet's sparklines, to put back with
    /// [`Book::restore_sparklines`].
    pub fn sparkline_snapshot(&self) -> SparklineSnapshot {
        SparklineSnapshot(
            self.sheets
                .iter()
                .filter(|s| !s.grid.sparklines.is_empty())
                .map(|s| (s.id, s.grid.sparklines.clone()))
                .collect(),
        )
    }

    /// Puts back sparklines from a snapshot, returning the ones they
    /// replaced.
    pub fn restore_sparklines(&mut self, snapshot: SparklineSnapshot) -> SparklineSnapshot {
        let current = self.sparkline_snapshot();
        for data in &mut self.sheets {
            data.grid.sparklines = snapshot
                .0
                .iter()
                .find(|(id, _)| *id == data.id)
                .map(|(_, s)| s.clone())
                .unwrap_or_default();
        }
        current
    }
}

/// `sparklines` with what they read put through `text`, without those
/// `goes` says cannot be where they are now.
pub(super) fn rewritten(
    sparklines: &Sparklines,
    text: &dyn Fn(&str) -> String,
    goes: &mut dyn FnMut(&str) -> bool,
) -> Sparklines {
    let goes = std::cell::RefCell::new(goes);
    sparklines.map(|g| {
        let mut g = g.clone();
        g.sparklines.retain_mut(|sparkline| {
            sparkline.formula = text(&sparkline.formula);
            !goes.borrow_mut()(&sparkline.formula)
        });
        g.date_axis = g.date_axis.as_deref().map(text);
        g.date_axis.take_if(|dates| goes.borrow_mut()(dates));
        g
    })
}

/// Lays a sparkline out in a cell `w` by `h` pixels. `dates`, for a
/// group with a date axis, holds the date of each value: the points are
/// then spaced by date, a slot a day, and a value with no date is left
/// out, as in Excel. Without dates each value has a slot of its own.
/// `shared` is the range of the whole group's values, for groups that
/// share an axis.
pub fn layout(
    group: &SparklineGroup,
    values: &[Option<f64>],
    dates: Option<&[Option<f64>]>,
    shared: Option<(f64, f64)>,
    (w, h): (f32, f32),
) -> Vec<Mark> {
    let mut marks = Vec::new();
    let pad = 3.;
    let (w, h) = (w - 2. * pad, h - 2. * pad);
    if values.is_empty() || w < 4. || h < 4. {
        return marks;
    }
    let values: Vec<Option<f64>> = values
        .iter()
        .map(|v| match (v, group.empty_as) {
            (None, EmptyAs::Zero) => Some(0.),
            _ => *v,
        })
        .collect();
    // Each value's slot along the axis, in the order of the values, and
    // how many slots there are. Dates that do not pair off with the
    // values are passed over.
    let (slots, count): (Vec<Option<f64>>, f64) =
        match dates.filter(|d| d.len() == values.len() && d.iter().any(Option::is_some)) {
            Some(dates) => {
                let present = dates.iter().flatten().copied();
                let first = present.clone().fold(f64::INFINITY, f64::min);
                let last = present.fold(f64::NEG_INFINITY, f64::max);
                (
                    dates.iter().map(|d| d.map(|d| d - first)).collect(),
                    last - first + 1.,
                )
            }
            None => (
                (0..values.len()).map(|i| Some(i as f64)).collect(),
                values.len() as f64,
            ),
        };
    // Dates years apart would give slots narrower than a pixel's
    // thousandth; nothing useful is drawn then.
    if !count.is_finite() || count > 1e6 {
        return marks;
    }
    // The points drawn, left to right: the index of the value, its slot
    // and the value.
    let mut points: Vec<(usize, f64, Option<f64>)> = values
        .iter()
        .zip(&slots)
        .enumerate()
        .filter_map(|(i, (v, slot))| {
            let slot = (*slot)?;
            let slot = if group.right_to_left {
                count - 1. - slot
            } else {
                slot
            };
            Some((i, slot, *v))
        })
        .collect();
    points.sort_by(|a, b| a.1.total_cmp(&b.1));
    let present: Vec<f64> = points.iter().filter_map(|p| p.2).collect();
    if present.is_empty() {
        return marks;
    }
    let own = (
        present.iter().copied().fold(f64::INFINITY, f64::min),
        present.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    );
    let bound = |bound: AxisBound, own: f64, shared: Option<f64>| match bound {
        AxisBound::Individual => own,
        AxisBound::Group => shared.unwrap_or(own),
        AxisBound::Custom(v) => v,
    };
    let mut lo = bound(group.min, own.0, shared.map(|s| s.0));
    let mut hi = bound(group.max, own.1, shared.map(|s| s.1));
    let series = group.colors.series.to_rgb();
    // The first and last points are the first and last values drawn in
    // the order of the values, wherever right to left puts them.
    let drawn = |&(i, _, v): &(usize, f64, Option<f64>)| v.map(|_| i);
    let first_at = points.iter().filter_map(drawn).min();
    let last_at = points.iter().filter_map(drawn).max();
    // The colour a point is picked out in, if it is one of those picked
    // out: the first rule that applies, in Excel's order.
    let picked = |i: usize, v: f64| -> Option<u32> {
        let c = &group.colors;
        if group.high && v == own.1 {
            Some(c.high.to_rgb())
        } else if group.low && v == own.0 {
            Some(c.low.to_rgb())
        } else if group.first && Some(i) == first_at {
            Some(c.first.to_rgb())
        } else if group.last && Some(i) == last_at {
            Some(c.last.to_rgb())
        } else if group.negative && v < 0. {
            Some(c.negative.to_rgb())
        } else {
            None
        }
    };
    let axis = |marks: &mut Vec<Mark>, y: f32| {
        if group.show_axis {
            marks.push(Mark::Line {
                points: vec![(pad, y), (pad + w, y)],
                color: group.colors.axis.to_rgb(),
                width: 1.,
            });
        }
    };
    // The slots share the cell's width; a point sits in the middle of
    // its slot.
    let band = w / count as f32;
    match group.kind {
        SparklineKind::Line => {
            if hi == lo {
                (lo, hi) = (lo - 1., hi + 1.);
            }
            let x = |slot: f64| pad + band * (slot as f32 + 0.5);
            let y = |v: f64| pad + h - ((v.clamp(lo, hi) - lo) / (hi - lo)) as f32 * h;
            if lo <= 0. && hi >= 0. {
                axis(&mut marks, y(0.));
            }
            // Runs of points; a gap ends a run unless lines span gaps.
            let mut runs: Vec<Vec<(f32, f32)>> = vec![Vec::new()];
            for &(_, slot, v) in &points {
                match v {
                    Some(v) => runs.last_mut().expect("never empty").push((x(slot), y(v))),
                    None if group.empty_as == EmptyAs::Span => {}
                    None => runs.push(Vec::new()),
                }
            }
            let width = group.line_weight.map_or(0.75, |w| w.clamp(0.25, 6.)) * 96. / 72.;
            for run in runs.into_iter().filter(|r| r.len() > 1) {
                marks.push(Mark::Line {
                    points: run,
                    color: series,
                    width,
                });
            }
            for &(i, slot, v) in &points {
                let Some(v) = v else {
                    continue;
                };
                let fill =
                    picked(i, v).or_else(|| group.markers.then(|| group.colors.markers.to_rgb()));
                if let Some(fill) = fill {
                    let (cx, cy) = (x(slot), y(v));
                    let r = 2.;
                    marks.push(Mark::Rect {
                        x: cx - r,
                        y: cy - r,
                        w: 2. * r,
                        h: 2. * r,
                        fill: Some(fill),
                        stroke: None,
                    });
                }
            }
        }
        SparklineKind::Column | SparklineKind::WinLoss => {
            let win_loss = group.kind == SparklineKind::WinLoss;
            if win_loss {
                (lo, hi) = (-1., 1.);
            } else {
                // Columns stand on zero when it is in view, else on the
                // low end with the smallest still showing.
                if lo > 0. && group.min == AxisBound::Individual {
                    lo -= (hi - lo).max(hi.abs() * 0.1) * 0.15;
                    lo = lo.max(0.);
                }
                if hi < 0. && group.max == AxisBound::Individual {
                    hi = 0.;
                }
                if hi == lo {
                    hi = lo + 1.;
                }
            }
            // Excel's columns take seven tenths of their slot.
            let bar = (band * 0.7).max(1.);
            let y = |v: f64| pad + h - ((v.clamp(lo, hi) - lo) / (hi - lo)) as f32 * h;
            let base = y(0f64.clamp(lo, hi));
            for &(i, slot, v) in &points {
                let Some(v) = v else {
                    continue;
                };
                let top = if win_loss {
                    match v.partial_cmp(&0.) {
                        Some(std::cmp::Ordering::Greater) => y(1.),
                        Some(std::cmp::Ordering::Less) => y(-1.),
                        _ => continue,
                    }
                } else {
                    y(v)
                };
                marks.push(Mark::Rect {
                    x: pad + band * slot as f32 + (band - bar) / 2.,
                    y: top.min(base),
                    w: bar,
                    h: (top - base).abs().max(1.),
                    fill: Some(picked(i, v).unwrap_or(series)),
                    stroke: None,
                });
            }
            if lo <= 0. && hi >= 0. {
                axis(&mut marks, base);
            }
        }
    }
    marks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Axis;

    const S: SheetId = SheetId(0);
    const SERIES: u32 = 0x376092;
    const ACCENT: u32 = 0xD00000;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn book() -> Book {
        let mut book = Book::new();
        for (cell, text) in [
            ("A1", "3"),
            ("B1", "-1"),
            ("C1", "4"),
            ("D1", ""),
            ("E1", "2"),
        ] {
            book.set_input(S, at(cell), text).unwrap();
        }
        book
    }

    fn group(kind: SparklineKind, cells: &[(&str, &str)]) -> SparklineGroup {
        SparklineGroup {
            sparklines: cells
                .iter()
                .map(|(cell, formula)| Sparkline {
                    at: at(cell),
                    formula: (*formula).to_owned(),
                })
                .collect(),
            ..SparklineGroup::new(kind)
        }
    }

    fn rects(marks: &[Mark]) -> Vec<(f32, f32, f32, f32, u32)> {
        marks
            .iter()
            .filter_map(|m| match m {
                Mark::Rect {
                    x,
                    y,
                    w,
                    h,
                    fill: Some(fill),
                    ..
                } => Some((*x, *y, *w, *h, *fill)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn sparklines_are_found_by_cell_and_read_their_ranges() {
        let mut book = book();
        book.add_sparkline_group(
            S,
            group(
                SparklineKind::Line,
                &[("F1", "Sheet1!A1:E1"), ("F3", "A3:E3")],
            ),
        );
        let sparklines = book.sparklines(S).unwrap();
        let found: Vec<CellRef> = sparklines
            .in_range(CellRange::new(at("A1"), at("Z2")))
            .map(|(_, s)| s.at)
            .collect();
        assert_eq!(found, [at("F1")]);
        assert_eq!(
            sparklines
                .in_range(CellRange::new(at("G1"), at("Z9")))
                .count(),
            0
        );
        let (g, s) = sparklines
            .in_range(CellRange::single(at("F1")))
            .next()
            .unwrap();
        assert_eq!(
            book.sparkline_values(S, g, s),
            [Some(3.), Some(-1.), Some(4.), None, Some(2.)]
        );

        // A new group takes over the cells it names; clearing takes
        // sparklines off, and a group left empty goes.
        book.add_sparkline_group(S, group(SparklineKind::Column, &[("F1", "A1:C1")]));
        let sparklines = book.sparklines(S).unwrap();
        assert_eq!(sparklines.groups().len(), 2);
        assert_eq!(sparklines.groups()[0].sparklines.len(), 1);
        assert!(book.clear_sparklines(S, CellRange::new(at("F2"), at("F9"))));
        assert_eq!(book.sparklines(S).unwrap().groups().len(), 1);
        assert!(!book.clear_sparklines(S, CellRange::single(at("A1"))));
    }

    #[test]
    fn sparklines_follow_rows_columns_and_sheet_names() {
        let mut book = book();
        book.add_sparkline_group(S, group(SparklineKind::Line, &[("F1", "Sheet1!A1:E1")]));
        let only = |book: &Book| {
            let s = &book.sparklines(S).unwrap().groups()[0].sparklines[0];
            (s.at, s.formula.clone())
        };
        let undo = book
            .edit_lines(S, LineEdit::insert(Axis::Cols, 1, 2))
            .unwrap();
        assert_eq!(only(&book), (at("H1"), "Sheet1!A1:G1".to_owned()));
        book.undo_lines(undo);
        assert_eq!(only(&book), (at("F1"), "Sheet1!A1:E1".to_owned()));
        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        assert_eq!(only(&book), (at("F2"), "Sheet1!A2:E2".to_owned()));
        book.rename_sheet(S, "Data").unwrap();
        assert_eq!(only(&book).1, "Data!A2:E2");
        // Deleting its column takes a sparkline with it, undoably.
        let before = book.sparkline_snapshot();
        book.edit_lines(S, LineEdit::delete(Axis::Cols, 5, 1))
            .unwrap();
        assert!(book.sparklines(S).unwrap().is_empty());
        book.restore_sparklines(before);
        assert_eq!(only(&book).0, at("F2"));
    }

    fn placed(book: &Book, sheet: SheetId) -> Vec<Vec<(String, String)>> {
        book.sparklines(sheet)
            .unwrap()
            .groups()
            .iter()
            .map(|g| {
                g.sparklines
                    .iter()
                    .map(|s| (s.at.to_string(), s.formula.clone()))
                    .collect()
            })
            .collect()
    }

    fn pairs(cells: &[(&str, &str)]) -> Vec<(String, String)> {
        cells
            .iter()
            .map(|(a, f)| ((*a).to_owned(), (*f).to_owned()))
            .collect()
    }

    #[test]
    fn pasted_sparklines_read_ranges_shifted_as_formulas_are() {
        let mut book = book();
        let mut g = group(
            SparklineKind::Column,
            &[("F1", "Sheet1!A1:E1"), ("G1", "Sheet1!$A$1:$E$1")],
        );
        g.negative = true;
        book.add_sparkline_group(S, g);
        book.add_sparkline_group(S, group(SparklineKind::Line, &[("H3", "Sheet1!A9:B9")]));
        let copied = book.sparkline_groups_in(S, CellRange::new(at("F1"), at("G1")));
        assert_eq!(copied.len(), 1);
        assert!(copied[0].negative, "the group's looks come along");

        // Pasted twice down from F3: one new group, ranges shifted, the
        // absolute one kept, the sparkline that was at H3 gone.
        book.paste_sparklines(
            S,
            CellRange::new(at("F3"), at("H4")),
            Some("Sheet1"),
            &copied,
            &[(2, 0), (3, 0)],
        );
        let groups = placed(&book, S);
        assert_eq!(groups.len(), 2);
        assert_eq!(
            groups[1],
            pairs(&[
                ("F3", "Sheet1!A3:E3"),
                ("G3", "Sheet1!$A$1:$E$1"),
                ("F4", "Sheet1!A4:E4"),
                ("G4", "Sheet1!$A$1:$E$1"),
            ])
        );
        assert!(book.sparklines(S).unwrap().groups()[1].negative);

        // A range pushed off the sheet leaves its copy out, as Excel does.
        book.paste_sparklines(
            S,
            CellRange::single(at("B1")),
            Some("Sheet1"),
            &copied,
            &[(0, -4)],
        );
        assert!(
            book.sparklines(S)
                .unwrap()
                .in_range(CellRange::single(at("B1")))
                .next()
                .is_none()
        );

        // Onto another sheet, ranges of the sheet copied from read the
        // sheet pasted on; others keep their sheet.
        let other = book.add_sheet(Some("Other"), None).unwrap();
        let mut away = copied.clone();
        away[0].sparklines.push(Sparkline {
            at: at("F1"),
            formula: "Data!A1:E1".to_owned(),
        });
        away[0].sparklines[2].at = at("F2");
        book.paste_sparklines(
            other,
            CellRange::new(at("F2"), at("G3")),
            Some("Sheet1"),
            &away,
            &[(1, 0)],
        );
        assert_eq!(
            placed(&book, other),
            [pairs(&[
                ("F2", "Other!A2:E2"),
                ("G2", "Other!$A$1:$E$1"),
                ("F3", "Data!A2:E2"),
            ])]
        );
    }

    #[test]
    fn filled_sparklines_join_their_group() {
        let mut book = book();
        book.add_sparkline_group(S, group(SparklineKind::Line, &[("F1", "Sheet1!A1:E1")]));
        book.add_sparkline_group(S, group(SparklineKind::Column, &[("F3", "Sheet1!A9:E9")]));
        book.fill_sparklines(
            S,
            CellRange::single(at("F1")),
            CellRange::new(at("F2"), at("F4")),
            true,
        );
        assert_eq!(
            placed(&book, S),
            [pairs(&[
                ("F1", "Sheet1!A1:E1"),
                ("F2", "Sheet1!A2:E2"),
                ("F3", "Sheet1!A3:E3"),
                ("F4", "Sheet1!A4:E4"),
            ])],
            "the column sparkline filled over goes, and its group with it"
        );

        // Across, and from two cells, one of them without a sparkline,
        // which empties what it repeats onto.
        book.fill_sparklines(
            S,
            CellRange::new(at("E1"), at("F1")),
            CellRange::new(at("G1"), at("J1")),
            false,
        );
        assert_eq!(
            placed(&book, S)[0][4..],
            pairs(&[("H1", "Sheet1!C1:G1"), ("J1", "Sheet1!E1:I1")])
        );
        book.fill_sparklines(
            S,
            CellRange::single(at("G1")),
            CellRange::new(at("H1"), at("H1")),
            false,
        );
        assert_eq!(placed(&book, S)[0].len(), 5, "H1 emptied");

        // Up: the source repeats backwards.
        book.fill_sparklines(
            S,
            CellRange::new(at("F3"), at("F4")),
            CellRange::new(at("F1"), at("F2")),
            true,
        );
        assert_eq!(
            placed(&book, S)[0][..4],
            pairs(&[
                ("F3", "Sheet1!A3:E3"),
                ("F4", "Sheet1!A4:E4"),
                ("J1", "Sheet1!E1:I1"),
                ("F1", "Sheet1!A1:E1"),
            ])
        );
    }

    #[test]
    fn cut_sparklines_move_and_ranges_reading_cut_cells_follow() {
        let mut book = book();
        let other = book.add_sheet(Some("Other"), None).unwrap();
        book.add_sparkline_group(
            S,
            group(
                SparklineKind::Line,
                &[
                    ("F1", "Sheet1!A1:E1"),
                    ("G1", "Sheet1!$A$1:$E$1"),
                    ("H2", "Sheet1!A1:C1"),
                    ("B6", "Sheet1!A8:B8"),
                ],
            ),
        );
        book.add_sparkline_group(other, group(SparklineKind::Line, &[("A1", "Sheet1!B1:C1")]));
        // A1:G1 cut to B6: the two sparklines in it move, every range
        // inside it follows, absolute or not, and B6's goes.
        book.move_sparklines(S, CellRange::new(at("A1"), at("G1")), S, at("B6"));
        assert_eq!(
            placed(&book, S),
            [pairs(&[
                ("G6", "Sheet1!B6:F6"),
                ("H6", "Sheet1!$B$6:$F$6"),
                ("H2", "Sheet1!B6:D6"),
            ])]
        );
        assert_eq!(placed(&book, other), [pairs(&[("A1", "Sheet1!C6:D6")])]);

        // Cut onto another sheet, Excel leaves the sparklines where they
        // were, reading the cells where they went.
        book.move_sparklines(S, CellRange::new(at("B6"), at("H6")), other, at("A3"));
        assert_eq!(
            placed(&book, S)[0][..2],
            pairs(&[("G6", "Other!A3:E3"), ("H6", "Other!$A$3:$E$3")])
        );
    }

    #[test]
    fn a_line_runs_through_its_points_and_breaks_at_gaps() {
        let mut g = group(SparklineKind::Line, &[]);
        let values = [Some(3.), Some(-1.), Some(4.), None, Some(2.), Some(2.5)];
        let marks = layout(&g, &values, None, None, (106., 26.));
        let lines: Vec<&Vec<(f32, f32)>> = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, .. } => Some(points),
                _ => None,
            })
            .collect();
        assert_eq!(lines.iter().map(|l| l.len()).collect::<Vec<_>>(), [3, 2]);
        // Left to right across the cell, each point in the middle of its
        // slot as in Excel, higher values higher up.
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(lines[0][0].0, 3. + 100. / 12.));
        assert!(near(lines[1][1].0, 103. - 100. / 12.));
        assert!(lines[0][2].1 < lines[0][0].1 && lines[0][0].1 < lines[0][1].1);
        assert_eq!(lines[0][2].1, 3., "the largest touches the top");
        assert_eq!(lines[0][1].1, 23., "the smallest the bottom");

        g.empty_as = EmptyAs::Span;
        let marks = layout(&g, &values, None, None, (106., 26.));
        assert!(matches!(&marks[..], [Mark::Line { points, .. }] if points.len() == 5));

        // Picked-out points: the high one, the negative one, the last.
        g.high = true;
        g.negative = true;
        g.last = true;
        g.colors.high = Color::rgb(0x00FF00);
        let picked = rects(&layout(&g, &values, None, None, (106., 26.)));
        assert_eq!(
            picked.iter().map(|r| r.4).collect::<Vec<_>>(),
            [ACCENT, 0x00FF00, ACCENT]
        );
        g.markers = true;
        assert_eq!(
            rects(&layout(&g, &values, None, None, (106., 26.))).len(),
            5
        );
        assert!(layout(&g, &[None, None], None, None, (106., 26.)).is_empty());
        assert!(layout(&g, &values, None, None, (5., 5.)).is_empty());
    }

    #[test]
    fn columns_stand_on_zero_and_wins_and_losses_are_all_one_size() {
        let mut g = group(SparklineKind::Column, &[]);
        g.negative = true;
        let values = [Some(2.), Some(-1.), Some(4.), None];
        let bars = rects(&layout(&g, &values, None, None, (86., 26.)));
        assert_eq!(bars.len(), 3);
        let base = bars[0].1 + bars[0].3;
        assert!((bars[2].1 + bars[2].3 - base).abs() < 0.01);
        assert!((bars[1].1 - base).abs() < 0.01, "a negative hangs below");
        assert!((bars[2].3 / bars[0].3 - 2.).abs() < 0.01);
        assert_eq!(bars[1].4, ACCENT);
        assert_eq!(bars[0].4, SERIES);
        assert!(bars[1].0 > bars[0].0 && bars[0].2 == bars[1].2);

        // A shared axis scales every sparkline of the group alike.
        g.max = AxisBound::Group;
        g.min = AxisBound::Custom(0.);
        let shared = rects(&layout(&g, &[Some(2.)], None, Some((0., 8.)), (86., 26.)));
        assert!((shared[0].3 - 5.).abs() < 0.01, "a quarter of the height");

        let g = group(SparklineKind::WinLoss, &[]);
        let bars = rects(&layout(
            &g,
            &[Some(9.), Some(-0.5), Some(0.)],
            None,
            None,
            (86., 26.),
        ));
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].3, bars[1].3);
        assert!(bars[0].1 < bars[1].1);
    }

    #[test]
    fn group_ranges_cover_every_sparkline() {
        let mut book = book();
        book.set_input(S, at("A2"), "10").unwrap();
        let mut g = group(SparklineKind::Column, &[("F1", "A1:E1"), ("F2", "A2:E2")]);
        assert_eq!(book.sparkline_group_range(S, &g), None);
        g.max = AxisBound::Group;
        assert_eq!(book.sparkline_group_range(S, &g), Some((-1., 10.)));
    }

    #[test]
    fn a_copied_sheets_sparklines_read_the_copy_and_other_sheets_as_before() {
        let mut book = book();
        let mut own = group(
            SparklineKind::Line,
            &[("F1", "Sheet1!A1:E1"), ("F2", "Other!A1:E1")],
        );
        own.date_axis = Some("Sheet1!A3:E3".to_owned());
        book.add_sparkline_group(S, own);
        let copy = book.duplicate_sheet(S).unwrap();
        let groups = book.sparklines(copy).unwrap().groups();
        let formulas: Vec<&str> = groups[0]
            .sparklines
            .iter()
            .map(|s| s.formula.as_str())
            .collect();
        assert_eq!(formulas, ["'Sheet1 (2)'!A1:E1", "Other!A1:E1"]);
        assert_eq!(groups[0].date_axis.as_deref(), Some("'Sheet1 (2)'!A3:E3"));
        let original = &book.sparklines(S).unwrap().groups()[0];
        assert_eq!(original.sparklines[0].formula, "Sheet1!A1:E1");
    }

    /// The middle of each rectangle across, rounded to a tenth.
    fn centres(marks: &[Mark]) -> Vec<f32> {
        rects(marks)
            .iter()
            .map(|r| ((r.0 + r.2 / 2.) * 10.).round() / 10.)
            .collect()
    }

    #[test]
    fn a_date_axis_spaces_points_by_date_as_excel_does() {
        // Excel's columns for these dates (days 0, 1, 9, 10 and 31) sit a
        // day's slot apart, 32 slots across the cell, each column seven
        // tenths of a slot wide.
        let mut g = group(SparklineKind::Column, &[]);
        let values = [Some(3.), Some(5.), Some(2.), Some(6.), Some(4.)];
        let dates = [
            Some(45292.),
            Some(45293.),
            Some(45301.),
            Some(45302.),
            Some(45323.),
        ];
        let (w, h) = (3. + 320. + 3., 40.);
        let marks = layout(&g, &values, Some(&dates), None, (w, h));
        let slot = 10.;
        assert_eq!(
            centres(&marks),
            [0., 1., 9., 10., 31.].map(|d: f32| 3. + slot * (d + 0.5))
        );
        assert!(rects(&marks).iter().all(|r| (r.2 - 7.).abs() < 0.01));
        // Without dates each value has a slot of its own.
        let even = layout(&g, &values, None, None, (w, h));
        assert_eq!(centres(&even), [35., 99., 163., 227., 291.]);
        assert!((rects(&even)[0].2 - 44.8).abs() < 0.01);
        // Dates that do not pair off with the values are passed over.
        let marks = layout(&g, &values, Some(&dates[..4]), None, (w, h));
        assert_eq!(centres(&marks), centres(&even));

        // A line runs through its points in date order, whatever the
        // order of the cells; a value without a date is left out, and
        // does not count as the lowest.
        g.kind = SparklineKind::Line;
        g.low = true;
        let dates = [Some(4.), Some(0.), None, Some(1.), Some(3.)];
        let marks = layout(&g, &values, Some(&dates), None, (w, h));
        let Some(Mark::Line { points, .. }) = marks.first() else {
            panic!("a line first: {marks:?}")
        };
        let xs: Vec<f32> = points.iter().map(|p| p.0).collect();
        assert_eq!(xs, [0., 1., 3., 4.].map(|d: f32| 3. + 64. * (d + 0.5)));
        let ys: Vec<f32> = points.iter().map(|p| p.1).collect();
        // Values 5, 6, 4, 3 by date: 6 at the top, 3 at the bottom.
        assert_eq!((ys[1], ys[3]), (3., h - 3.));
        assert_eq!(centres(&marks), [3. + 64. * 4.5], "the low point is 3");
    }

    #[test]
    fn right_to_left_mirrors_the_points_but_first_is_still_the_first_value() {
        // As Excel draws it: the last value at the left in the last
        // point's colour, the first at the right in the first's.
        let mut g = group(SparklineKind::Column, &[]);
        g.right_to_left = true;
        g.first = true;
        g.last = true;
        g.colors.last = Color::rgb(0x00FF00);
        let values = [Some(3.), Some(5.), Some(2.), Some(6.), Some(4.)];
        let bars = rects(&layout(&g, &values, None, None, (106., 26.)));
        let fills: Vec<u32> = bars.iter().map(|r| r.4).collect();
        assert_eq!(fills, [0x00FF00, SERIES, SERIES, SERIES, ACCENT]);
        assert!(bars[0].0 < bars[4].0);
        // The tallest bar, the 6, is second from the left.
        let tallest = bars
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.3.total_cmp(&b.1.3))
            .unwrap()
            .0;
        assert_eq!(tallest, 1);
    }

    /// Three groups as Excel's probes had them: a line in F1:F2, columns
    /// in F4:F5 and a win/loss in G7, each reading its row.
    fn three_groups() -> Book {
        let mut book = book();
        let mut lines = group(
            SparklineKind::Line,
            &[("F1", "Sheet1!A1:E1"), ("F2", "Sheet1!A2:E2")],
        );
        lines.markers = true;
        book.add_sparkline_group(S, lines);
        let mut columns = group(
            SparklineKind::Column,
            &[("F4", "Sheet1!A4:E4"), ("F5", "Sheet1!A5:E5")],
        );
        columns.high = true;
        book.add_sparkline_group(S, columns);
        book.add_sparkline_group(S, group(SparklineKind::WinLoss, &[("G7", "Sheet1!A7:E7")]));
        book
    }

    /// Each group's kind and cells.
    fn shape(book: &Book) -> Vec<(SparklineKind, Vec<String>)> {
        book.sparklines(S)
            .map(|s| {
                s.groups()
                    .iter()
                    .map(|g| {
                        (
                            g.kind,
                            g.sparklines.iter().map(|s| s.at.to_string()).collect(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn strings(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn grouping_takes_the_active_cells_group_settings_as_excel_does() {
        use SparklineKind::*;
        let range = |a: &str, b: &str| CellRange::new(at(a), at(b));
        // Everything grouped from F5: the columns' settings for all.
        let mut book = three_groups();
        assert!(book.group_sparklines(S, range("F1", "G7"), at("F5")));
        let groups = book.sparklines(S).unwrap().groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].kind, Column);
        assert!(groups[0].high && !groups[0].markers);
        assert_eq!(groups[0].sparklines.len(), 5);

        // F2 and F5 grouped from F5: F2 leaves the lines, F1 stays there,
        // and F4 stays with F5.
        let mut book = three_groups();
        assert!(book.group_sparklines(S, range("F2", "F5"), at("F5")));
        let mut found = shape(&book);
        found.sort_by_key(|(k, _)| *k as u8);
        assert_eq!(
            found,
            [
                (Line, strings(&["F1"])),
                (Column, strings(&["F4", "F5", "F2"])),
                (WinLoss, strings(&["G7"])),
            ]
        );

        // Nothing to group: no sparkline in the active cell, or none of
        // another group selected.
        let mut book = three_groups();
        assert!(!book.group_sparklines(S, range("F1", "G7"), at("A1")));
        assert!(!book.group_sparklines(S, range("F1", "F2"), at("F1")));
    }

    #[test]
    fn ungrouping_gives_each_selected_sparkline_a_group_of_its_own() {
        use SparklineKind::*;
        let mut book = three_groups();
        assert!(book.group_sparklines(S, CellRange::new(at("F1"), at("G7")), at("F1")));
        // F2 and F4 out of the five: each alone, with the group's
        // settings; the other three stay together.
        assert!(book.ungroup_sparklines(S, CellRange::new(at("F2"), at("F4"))));
        let groups = book.sparklines(S).unwrap().groups();
        assert_eq!(
            shape(&book),
            [
                (Line, strings(&["F1", "F5", "G7"])),
                (Line, strings(&["F2"])),
                (Line, strings(&["F4"])),
            ]
        );
        assert!(groups.iter().all(|g| g.markers));
        // A group of one stays as it is.
        assert!(!book.ungroup_sparklines(S, CellRange::single(at("F2"))));
        // A whole group selected comes apart.
        assert!(book.ungroup_sparklines(S, CellRange::new(at("A1"), at("H8"))));
        assert_eq!(book.sparklines(S).unwrap().groups().len(), 5);
    }

    #[test]
    fn clearing_groups_takes_every_group_the_selection_touches_whole() {
        use SparklineKind::*;
        let mut book = three_groups();
        assert!(book.clear_sparkline_groups(S, CellRange::single(at("F5"))));
        assert_eq!(
            shape(&book),
            [(Line, strings(&["F1", "F2"])), (WinLoss, strings(&["G7"]))]
        );
        assert!(!book.clear_sparkline_groups(S, CellRange::single(at("F5"))));
        // Clear Selected takes only the sparklines selected.
        assert!(book.clear_sparklines(S, CellRange::single(at("F2"))));
        assert_eq!(shape(&book)[0], (Line, strings(&["F1"])));
    }

    #[test]
    fn a_groups_data_is_shared_out_by_rows_then_columns_as_excel_does() {
        let mut book = three_groups();
        let other = book.add_sheet(Some("Q 1"), None).unwrap();
        let _ = other;
        let ranges = |book: &Book, data: &str, n: u32| book.sparkline_data_ranges(S, data, n);
        assert_eq!(
            ranges(&book, "A1:E3", 3),
            Ok(strings(&["Sheet1!A1:E1", "Sheet1!A2:E2", "Sheet1!A3:E3"]))
        );
        // As many columns as cells: a column each; square, a row each.
        assert_eq!(
            ranges(&book, "A1:B5", 2),
            Ok(strings(&["Sheet1!A1:A5", "Sheet1!B1:B5"]))
        );
        assert_eq!(
            ranges(&book, "A1:B2", 2),
            Ok(strings(&["Sheet1!A1:B1", "Sheet1!A2:B2"]))
        );
        assert_eq!(
            ranges(&book, "'Q 1'!A1:E2", 2),
            Ok(strings(&["'Q 1'!A1:E1", "'Q 1'!A2:E2"]))
        );
        assert_eq!(ranges(&book, "=$A$1:$E$1", 5).unwrap()[4], "Sheet1!E1");
        assert_eq!(
            ranges(&book, "A1:E3", 2),
            Err(SparklineRangeError::Mismatch)
        );
        assert_eq!(
            ranges(&book, "A1:E2", 1),
            Err(SparklineRangeError::NotOneLine)
        );
        assert_eq!(ranges(&book, "A1", 1), Ok(strings(&["Sheet1!A1"])));
        assert_eq!(ranges(&book, "xyz", 1), Err(SparklineRangeError::Data));
        assert_eq!(
            ranges(&book, "A1:E1,A2:E2", 2),
            Err(SparklineRangeError::Data)
        );

        // The group moves to its new cells, keeping its settings; the
        // columns drawn there lose those cells.
        assert_eq!(
            book.edit_sparkline_group(S, at("F2"), "A1:E3", CellRange::new(at("F3"), at("F5"))),
            Ok(())
        );
        let groups = book.sparklines(S).unwrap().groups();
        assert_eq!(groups.len(), 2, "the columns are gone");
        assert!(groups[0].markers);
        assert_eq!(
            placed(&book, S)[0],
            pairs(&[
                ("F3", "Sheet1!A1:E1"),
                ("F4", "Sheet1!A2:E2"),
                ("F5", "Sheet1!A3:E3")
            ])
        );
        assert_eq!(
            book.edit_sparkline_group(S, at("F3"), "A1:E2", CellRange::new(at("F1"), at("G2"))),
            Err(SparklineRangeError::Location)
        );
        assert_eq!(
            book.edit_sparkline_group(S, at("A1"), "A1:E2", CellRange::new(at("F1"), at("F2"))),
            Err(SparklineRangeError::NoSparkline)
        );

        // One sparkline's data: one row or column, any length.
        assert_eq!(book.edit_sparkline_data(S, at("F4"), "C1:C8"), Ok(()));
        assert_eq!(placed(&book, S)[0][1].1, "Sheet1!C1:C8");
        assert_eq!(
            book.edit_sparkline_data(S, at("F4"), "A3:C4"),
            Err(SparklineRangeError::NotOneLine)
        );
    }

    #[test]
    fn a_style_gives_the_selected_groups_its_colours_in_the_books_theme() {
        let mut book = three_groups();
        assert!(book.set_sparkline_style(S, CellRange::new(at("F2"), at("F4")), 30));
        let groups = book.sparklines(S).unwrap().groups();
        assert_eq!(groups[0].colors.markers.to_rgb(), 0xD70077);
        assert_eq!(groups[1].colors.series.to_rgb(), 0x5F5F5F);
        assert_eq!(groups[2].colors, SparklineColors::default());
        assert!(!book.set_sparkline_style(S, CellRange::single(at("A1")), 0));
        assert!(!book.set_sparkline_style(S, CellRange::single(at("F1")), 36));
    }

    #[test]
    fn dates_are_read_and_follow_edits_and_looks_are_set_on_whole_groups() {
        let mut book = book();
        for (cell, date) in [("A3", "1"), ("B3", "2"), ("C3", "5"), ("E3", "9")] {
            book.set_input(S, at(cell), date).unwrap();
        }
        let mut dated = group(SparklineKind::Line, &[("F1", "Sheet1!A1:E1")]);
        dated.date_axis = Some("Sheet1!A3:E3".to_owned());
        book.add_sparkline_group(S, dated);
        book.add_sparkline_group(
            S,
            group(SparklineKind::Line, &[("F5", "A1:E1"), ("F6", "A1:E1")]),
        );
        let g = book.sparkline_group_at(S, at("F1")).unwrap().clone();
        assert_eq!(
            book.sparkline_dates(S, &g),
            Some(vec![Some(1.), Some(2.), Some(5.), None, Some(9.)])
        );
        let other = book.sparkline_group_at(S, at("F6")).unwrap();
        assert_eq!(book.sparkline_dates(S, other), None);
        assert!(book.sparkline_group_at(S, at("F2")).is_none());

        book.edit_lines(S, LineEdit::insert(Axis::Rows, 0, 1))
            .unwrap();
        book.rename_sheet(S, "Data").unwrap();
        let g = book.sparkline_group_at(S, at("F2")).unwrap();
        assert_eq!(g.date_axis.as_deref(), Some("Data!A4:E4"));
        assert_eq!(g.sparklines[0].formula, "Data!A2:E2");

        // New looks go to every group the range touches, whole, keeping
        // each group's sparklines.
        let mut looks = SparklineGroup::new(SparklineKind::Column);
        looks.high = true;
        looks.max = AxisBound::Custom(10.);
        assert!(book.set_sparkline_looks(S, CellRange::single(at("F7")), &looks));
        assert!(!book.set_sparkline_looks(S, CellRange::single(at("A1")), &looks));
        let groups = book.sparklines(S).unwrap().groups();
        assert_eq!(groups[0].kind, SparklineKind::Line);
        assert_eq!(groups[1].kind, SparklineKind::Column);
        assert!(groups[1].high);
        assert_eq!(groups[1].max, AxisBound::Custom(10.));
        assert_eq!(groups[1].sparklines.len(), 2);
    }
}
