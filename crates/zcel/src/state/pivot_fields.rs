//! What Excel's PivotTable Fields pane does to a table's layout: a field
//! ticked goes to the area Excel chooses for it, and the fields in the
//! four areas (Filters, Columns, Rows, Values) are moved within an area,
//! between areas and off the table. Each works on a layout, the table's
//! own or one held back while Defer Layout Update is on, and
//! [`GridState::set_pivot_layout`] gives the table the result as one
//! undoable step.

use zcel_core::{
    Aggregate, Book, DataField, DateUnit, FieldKind, GroupBy, Grouping, PivotDim, PivotField,
    PivotTable,
};

use super::GridState;

/// One of the pane's four areas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldArea {
    Filters,
    Columns,
    Rows,
    Values,
}

impl FieldArea {
    /// In the order the pane shows them: Filters and Columns over Rows
    /// and Values.
    pub const ALL: [Self; 4] = [Self::Filters, Self::Columns, Self::Rows, Self::Values];

    /// What the pane heads the area with.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Filters => "Filters",
            Self::Columns => "Columns",
            Self::Rows => "Rows",
            Self::Values => "Values",
        }
    }

    /// What a field's menu calls moving to the area.
    pub const fn move_label(self) -> &'static str {
        match self {
            Self::Filters => "Move to Report Filter",
            Self::Rows => "Move to Row Labels",
            Self::Columns => "Move to Column Labels",
            Self::Values => "Move to Values",
        }
    }

    const fn is_axis(self) -> bool {
        matches!(self, Self::Rows | Self::Columns)
    }
}

/// What an area holds: a field, a value field (by its place among them),
/// or the values themselves, which Excel shows as a field of the rows or
/// columns once there are two value fields or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldChip {
    Field(usize),
    Value(usize),
    Values,
}

/// What a field's menu in an area does with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChipMove {
    Up,
    Down,
    Beginning,
    End,
    To(FieldArea),
    Remove,
}

/// What is dragged onto an area: a field from the list, or the `n`th
/// field of an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dragged {
    Field(usize),
    Chip(FieldArea, usize),
}

/// The fields in `area` of `pivot`, in order.
pub fn chips(pivot: &PivotTable, area: FieldArea) -> Vec<FieldChip> {
    let of_dims = |dims: Vec<PivotDim>| {
        dims.into_iter()
            .map(|d| match d {
                PivotDim::Field(f) => FieldChip::Field(f),
                PivotDim::Values => FieldChip::Values,
            })
            .collect()
    };
    match area {
        FieldArea::Filters => pivot
            .filters
            .iter()
            .map(|(f, _)| FieldChip::Field(*f))
            .collect(),
        FieldArea::Columns => of_dims(pivot.col_dims()),
        FieldArea::Rows => of_dims(pivot.row_dims()),
        FieldArea::Values => (0..pivot.data.len()).map(FieldChip::Value).collect(),
    }
}

/// What the pane calls `chip`.
pub fn chip_name(pivot: &PivotTable, chip: FieldChip) -> String {
    match chip {
        FieldChip::Field(f) => pivot
            .fields
            .get(f)
            .map(|f| f.shown_name().to_owned())
            .unwrap_or_default(),
        FieldChip::Value(d) => pivot
            .data
            .get(d)
            .map(|d| d.name.clone())
            .unwrap_or_default(),
        FieldChip::Values => "Values".to_owned(),
    }
}

/// Whether field `field` is on the table itself, in any area.
fn placed(pivot: &PivotTable, field: usize) -> bool {
    pivot.rows.contains(&field)
        || pivot.cols.contains(&field)
        || pivot.filters.iter().any(|(f, _)| *f == field)
        || pivot.data.iter().any(|d| d.field == field)
}

/// The fields that group the dates of `field`.
fn groups_of(pivot: &PivotTable, field: usize) -> Vec<usize> {
    (0..pivot.fields.len())
        .filter(|f| {
            *f != field
                && pivot.fields[*f]
                    .group
                    .as_ref()
                    .is_some_and(|g| g.base == field && matches!(g.by, GroupBy::Dates { .. }))
        })
        .collect()
}

/// Whether the pane shows `field` ticked: it is in an area, or a field
/// grouping its dates is.
pub fn ticked(pivot: &PivotTable, field: usize) -> bool {
    placed(pivot, field)
        || groups_of(pivot, field)
            .into_iter()
            .any(|g| placed(pivot, g))
}

/// Whether `field` can go on the rows, the columns or the filters: a
/// calculated field goes only in the values.
fn takes_axis(field: &PivotField) -> bool {
    field.formula.is_none()
}

/// Whether `field` can be summed up in the values: a field made by
/// grouping another cannot.
fn takes_values(field: &PivotField) -> bool {
    field.database || field.formula.is_some()
}

fn dims(pivot: &PivotTable, area: FieldArea) -> Vec<PivotDim> {
    if area == FieldArea::Rows {
        pivot.row_dims()
    } else {
        pivot.col_dims()
    }
}

/// Makes `dims` the levels of the rows or columns of `pivot`, the values
/// going with them where they are among them.
fn put_dims(pivot: &mut PivotTable, area: FieldArea, dims: &[PivotDim]) {
    let fields: Vec<usize> = dims
        .iter()
        .filter_map(|d| match d {
            PivotDim::Field(f) => Some(*f),
            PivotDim::Values => None,
        })
        .collect();
    if let Some(at) = dims.iter().position(|d| *d == PivotDim::Values) {
        pivot.data_on_rows = area == FieldArea::Rows;
        pivot.data_position = (at + 1 < dims.len()).then_some(at);
    }
    if area == FieldArea::Rows {
        pivot.rows = fields;
    } else {
        pivot.cols = fields;
    }
}

/// Takes `field` off the rows, the columns and the filters.
fn take_off(pivot: &mut PivotTable, field: usize) {
    for area in [FieldArea::Rows, FieldArea::Columns] {
        let mut on = dims(pivot, area);
        if on.contains(&PivotDim::Field(field)) {
            on.retain(|d| *d != PivotDim::Field(field));
            put_dims(pivot, area, &on);
        }
    }
    pivot.filters.retain(|(f, _)| *f != field);
}

/// The values as a level of their own come and go with the second value
/// field: Excel puts them last on the columns when it comes.
fn settle_values(pivot: &mut PivotTable, before: usize) {
    if pivot.data.len() < 2 || before < 2 {
        pivot.data_on_rows = false;
        pivot.data_position = None;
    }
}

/// Takes value field `at` away.
fn take_value(pivot: &mut PivotTable, at: usize) -> Option<DataField> {
    if at >= pivot.data.len() {
        return None;
    }
    let before = pivot.data.len();
    let taken = pivot.data.remove(at);
    if pivot.data.len() < 2 {
        settle_values(pivot, before);
    }
    Some(taken)
}

/// A name for a value field summing `field` up with `function`, as Excel
/// names them: "Sum of Qty", and "Sum of Qty2" for the next.
fn value_name(pivot: &PivotTable, field: usize, function: Aggregate) -> String {
    let base = format!(
        "{} of {}",
        function.label(),
        pivot.fields.get(field).map_or("", |f| f.name.as_str())
    );
    let taken = |name: &str| {
        pivot.data.iter().any(|d| d.name.eq_ignore_ascii_case(name))
            || pivot
                .fields
                .iter()
                .any(|f| f.shown_name().eq_ignore_ascii_case(name))
    };
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|name| !taken(name))
        .unwrap_or(base)
}

/// Puts `field` in `area` of `pivot`, `at` among the fields there (last
/// when `None`), off whichever of the rows, columns and filters it was
/// on. In the values it is summed up as Excel first sums it, beside any
/// value field of it already there. `false`, changing nothing, where the
/// field cannot go there.
fn put_field(
    book: &Book,
    index: usize,
    pivot: &mut PivotTable,
    field: usize,
    area: FieldArea,
    at: Option<usize>,
) -> bool {
    let Some(target) = pivot.fields.get(field) else {
        return false;
    };
    if area == FieldArea::Values {
        if !takes_values(target) {
            return false;
        }
        let function = if target.formula.is_some() {
            Aggregate::Sum
        } else {
            book.pivot_field_summary(index, field)
        };
        let value = DataField {
            field,
            name: value_name(pivot, field, function),
            function,
            ..DataField::default()
        };
        let before = pivot.data.len();
        let at = at.unwrap_or(before).min(before);
        pivot.data.insert(at, value);
        settle_values(pivot, before);
        return true;
    }
    if !takes_axis(target) {
        return false;
    }
    // A field that comes onto the table lists its items as Excel first
    // lists them, A to Z, whatever order the data or a file's cache has
    // them in; one that only moves keeps the order it has.
    let fresh = !placed(pivot, field);
    take_off(pivot, field);
    let f = &mut pivot.fields[field];
    if fresh && f.group.is_none() {
        let mut items = book.pivot_field_first_items(index, field);
        // Items it has that the data has not (calculated ones) stay.
        let others: Vec<String> = f
            .items
            .iter()
            .filter(|i| !items.contains(i))
            .cloned()
            .collect();
        items.extend(others);
        f.items = items;
    }
    if area == FieldArea::Filters {
        let at = at.unwrap_or(pivot.filters.len()).min(pivot.filters.len());
        pivot.filters.insert(at, (field, None));
    } else {
        let mut on = dims(pivot, area);
        let at = at.unwrap_or(on.len()).min(on.len());
        on.insert(at, PivotDim::Field(field));
        put_dims(pivot, area, &on);
    }
    true
}

/// Ticks `field` in the pane's list: Excel adds a field of numbers to the
/// values, summed, and any other to the rows, dates grouped by month (and
/// by quarter and year where they are of more than one year).
pub fn tick(book: &Book, index: usize, pivot: &mut PivotTable, field: usize) {
    let Some(target) = pivot.fields.get(field) else {
        return;
    };
    if ticked(pivot, field) {
        return;
    }
    if target.formula.is_some() {
        put_field(book, index, pivot, field, FieldArea::Values, None);
        return;
    }
    if !target.database {
        put_field(book, index, pivot, field, FieldArea::Rows, None);
        return;
    }
    match book.pivot_field_kind(index, field) {
        FieldKind::Numbers => {
            put_field(book, index, pivot, field, FieldArea::Values, None);
        }
        FieldKind::Dates => {
            put_field(book, index, pivot, field, FieldArea::Rows, None);
            let units: Vec<DateUnit> = book.pivot_date_units(index, field);
            let grouped = pivot
                .fields
                .iter()
                .any(|f| f.group.as_ref().is_some_and(|g| g.base == field));
            if !units.is_empty() && !grouped {
                let grouping = Grouping::Dates {
                    units,
                    start: None,
                    end: None,
                    days: 1.,
                };
                if let Ok(with) = book.pivot_grouped(index, pivot, field, &grouping) {
                    *pivot = with;
                }
            }
        }
        FieldKind::Items => {
            put_field(book, index, pivot, field, FieldArea::Rows, None);
        }
    }
}

/// Clears `field` in the pane's list: it leaves every area, its value
/// fields with it, and so do the fields grouping its dates.
pub fn untick(pivot: &mut PivotTable, field: usize) {
    for f in std::iter::once(field).chain(groups_of(pivot, field)) {
        take_off(pivot, f);
        let before = pivot.data.len();
        pivot.data.retain(|d| d.field != f);
        if pivot.data.len() != before {
            settle_values(pivot, before);
        }
    }
}

/// Whether the menu of the `at`th field of `area` offers `change`.
pub fn can_move(pivot: &PivotTable, area: FieldArea, at: usize, change: ChipMove) -> bool {
    let all = chips(pivot, area);
    let Some(chip) = all.get(at).copied() else {
        return false;
    };
    match change {
        ChipMove::Up | ChipMove::Beginning => at > 0,
        ChipMove::Down | ChipMove::End => at + 1 < all.len(),
        ChipMove::Remove => true,
        ChipMove::To(to) if to == area => false,
        ChipMove::To(to) => match chip {
            FieldChip::Values => to.is_axis(),
            FieldChip::Value(d) => pivot
                .data
                .get(d)
                .and_then(|d| pivot.fields.get(d.field))
                .is_some_and(takes_axis),
            FieldChip::Field(f) => pivot.fields.get(f).is_some_and(|f| {
                if to == FieldArea::Values {
                    takes_values(f)
                } else {
                    takes_axis(f)
                }
            }),
        },
    }
}

/// Puts the `from`th of `area`'s own fields `to` among them.
fn reorder(pivot: &mut PivotTable, area: FieldArea, from: usize, to: usize) {
    fn shift<T>(list: &mut Vec<T>, from: usize, to: usize) {
        if from < list.len() {
            let item = list.remove(from);
            list.insert(to.min(list.len()), item);
        }
    }
    match area {
        FieldArea::Filters => shift(&mut pivot.filters, from, to),
        FieldArea::Values => shift(&mut pivot.data, from, to),
        FieldArea::Rows | FieldArea::Columns => {
            let mut on = dims(pivot, area);
            shift(&mut on, from, to);
            put_dims(pivot, area, &on);
        }
    }
}

/// Takes the `at`th field of `area` to `to`, `place` among the fields
/// there (last when `None`).
fn carry(
    book: &Book,
    index: usize,
    pivot: &mut PivotTable,
    (area, at): (FieldArea, usize),
    to: FieldArea,
    place: Option<usize>,
) -> bool {
    if !can_move(pivot, area, at, ChipMove::To(to)) {
        return false;
    }
    match chips(pivot, area)[at] {
        FieldChip::Values => {
            let mut from = dims(pivot, area);
            from.retain(|d| *d != PivotDim::Values);
            put_dims(pivot, area, &from);
            let mut on = dims_without_values(pivot, to);
            let place = place.unwrap_or(on.len()).min(on.len());
            on.insert(place, PivotDim::Values);
            put_dims(pivot, to, &on);
            true
        }
        FieldChip::Value(d) => {
            let Some(field) = pivot.data.get(d).map(|d| d.field) else {
                return false;
            };
            take_value(pivot, d);
            put_field(book, index, pivot, field, to, place)
        }
        FieldChip::Field(field) => {
            if to == FieldArea::Values {
                take_off(pivot, field);
            }
            put_field(book, index, pivot, field, to, place)
        }
    }
}

/// The fields of the rows or columns, the values left out.
fn dims_without_values(pivot: &PivotTable, area: FieldArea) -> Vec<PivotDim> {
    let fields = if area == FieldArea::Rows {
        &pivot.rows
    } else {
        &pivot.cols
    };
    fields.iter().map(|f| PivotDim::Field(*f)).collect()
}

/// Does what the menu of the `at`th field of `area` says. `false`,
/// changing nothing, where the menu would not offer it.
pub fn move_chip(
    book: &Book,
    index: usize,
    pivot: &mut PivotTable,
    area: FieldArea,
    at: usize,
    change: ChipMove,
) -> bool {
    if !can_move(pivot, area, at, change) {
        return false;
    }
    let last = chips(pivot, area).len() - 1;
    match change {
        ChipMove::Up => reorder(pivot, area, at, at - 1),
        ChipMove::Down => reorder(pivot, area, at, at + 1),
        ChipMove::Beginning => reorder(pivot, area, at, 0),
        ChipMove::End => reorder(pivot, area, at, last),
        ChipMove::To(to) => return carry(book, index, pivot, (area, at), to, None),
        ChipMove::Remove => match chips(pivot, area)[at] {
            FieldChip::Field(f) => take_off(pivot, f),
            FieldChip::Value(d) => {
                take_value(pivot, d);
            }
            // The values as a whole: every value field goes.
            FieldChip::Values => {
                pivot.data.clear();
                pivot.data_on_rows = false;
                pivot.data_position = None;
            }
        },
    }
    true
}

/// Drops `what` on `area`, before the `at`th field there (after them all
/// when `at` is their count). `false`, changing nothing, where it cannot
/// go there.
pub fn drop_on(
    book: &Book,
    index: usize,
    pivot: &mut PivotTable,
    what: Dragged,
    area: FieldArea,
    at: usize,
) -> bool {
    match what {
        Dragged::Field(field) => {
            // A field already in the area moves within it.
            let here = chips(pivot, area)
                .iter()
                .position(|c| *c == FieldChip::Field(field));
            match here {
                Some(from) if area != FieldArea::Values => {
                    drop_on(book, index, pivot, Dragged::Chip(area, from), area, at)
                }
                _ => put_field(book, index, pivot, field, area, Some(at)),
            }
        }
        Dragged::Chip(from, n) if from == area => {
            let count = chips(pivot, area).len();
            if n >= count {
                return false;
            }
            // Before the field after it, or before itself: where it is.
            let to = if at > n { at - 1 } else { at }.min(count - 1);
            if to == n {
                return false;
            }
            reorder(pivot, area, n, to);
            true
        }
        Dragged::Chip(from, n) => carry(book, index, pivot, (from, n), area, Some(at)),
    }
}

/// Drags the `at`th field of `area` off the pane: the same as Remove
/// Field.
pub fn drop_off(pivot: &mut PivotTable, area: FieldArea, at: usize) -> bool {
    if chips(pivot, area).get(at).is_none() {
        return false;
    }
    match chips(pivot, area)[at] {
        FieldChip::Field(f) => take_off(pivot, f),
        FieldChip::Value(d) => {
            take_value(pivot, d);
        }
        FieldChip::Values => {
            pivot.data.clear();
            pivot.data_on_rows = false;
            pivot.data_position = None;
        }
    }
    true
}

impl GridState {
    /// Gives pivot table `index` the layout `layout` (its own with fields
    /// added, moved or taken off in the PivotTable Fields pane) and works
    /// it out again, with any table reading the same data that the
    /// change reaches, as one undoable step. A layout that cannot be
    /// worked out is refused, the table left as it was.
    pub fn set_pivot_layout(&mut self, index: usize, layout: PivotTable) -> Result<(), String> {
        if self.book.pivot_tables().get(index) == Some(&layout) {
            return Ok(());
        }
        self.change_pivot(index, |book| {
            book.arrange_pivot(index, |p| *p = layout);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zcel_core::{CellRange, CellRef, PivotSource};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The data Excel was measured with on the first sheet, and a table
    /// of it at H3 with no fields.
    fn state() -> GridState {
        let mut state = GridState::new(Book::new());
        let rows = [
            ["Region", "Product", "Date", "Qty", "Amount"],
            ["North", "Apples", "1/15/2024", "3", "10"],
            ["North", "Pears", "2/20/2024", "7", "20"],
            ["South", "Apples", "1/9/2025", "1", "5"],
            ["South", "Figs", "3/3/2024", "4", "8"],
            ["East", "Pears", "7/1/2024", "2", "12"],
            ["East", "Apples", "11/30/2025", "5", "30"],
            ["North", "Figs", "5/5/2025", "6", "7"],
        ];
        for (r, line) in rows.iter().enumerate() {
            for (c, text) in line.iter().enumerate() {
                state.select(CellRef::new(r as u32, c as u32), false);
                state.type_text(text);
                state.commit();
            }
        }
        let sheet = state.sheet();
        let mut pivot = PivotTable::new("PT1", sheet, at("H3"));
        pivot.source = PivotSource {
            book: None,
            sheet: None,
            range: Some(CellRange::new(at("A1"), at("E8"))),
            name: None,
        };
        pivot.fields = rows[0]
            .map(|name| PivotField {
                name: name.to_owned(),
                subtotal: true,
                ..PivotField::default()
            })
            .to_vec();
        let index = state.book.add_pivot_table(pivot);
        state.book.refresh_pivot(index).unwrap();
        state.select(at("H3"), false);
        state
    }

    /// The table's cells, line by line, joined with bars.
    fn grid(state: &GridState) -> Vec<String> {
        let pivot = &state.book.pivot_tables()[0];
        let r = pivot.range;
        (r.start.row..=r.end.row)
            .map(|row| {
                (r.start.col..=r.end.col)
                    .map(|col| {
                        state
                            .book
                            .display(pivot.sheet, CellRef::new(row, col))
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    }

    /// The names in each area: filters, columns, rows, values.
    fn areas(pivot: &PivotTable) -> [Vec<String>; 4] {
        FieldArea::ALL.map(|area| {
            chips(pivot, area)
                .into_iter()
                .map(|c| chip_name(pivot, c))
                .collect()
        })
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| (*n).to_owned()).collect()
    }

    /// Changes the table's layout with `change` and applies it.
    fn change(state: &mut GridState, change: impl FnOnce(&Book, &mut PivotTable)) {
        let mut layout = state.book.pivot_tables()[0].clone();
        change(&state.book, &mut layout);
        state.set_pivot_layout(0, layout).unwrap();
    }

    // Each table below is what Excel 16.0.20625 showed after the same
    // ticks in its PivotTable Fields pane.
    #[test]
    fn ticking_fields_builds_the_table_excel_builds() {
        let mut state = state();
        assert_eq!(state.book.pivot_tables()[0].range.to_string(), "H3:J20");
        change(&mut state, |book, p| tick(book, 0, p, 0));
        assert_eq!(
            grid(&state),
            ["Row Labels", "East", "North", "South", "Grand Total"]
        );
        change(&mut state, |book, p| tick(book, 0, p, 1));
        assert_eq!(state.book.pivot_tables()[0].range.to_string(), "H3:H14");
        change(&mut state, |book, p| tick(book, 0, p, 3));
        assert_eq!(
            grid(&state),
            [
                "Row Labels|Sum of Qty",
                "East|7",
                "Apples|5",
                "Pears|2",
                "North|16",
                "Apples|3",
                "Figs|6",
                "Pears|7",
                "South|5",
                "Apples|1",
                "Figs|4",
                "Grand Total|28"
            ]
        );
        // The second value field brings the values to the columns.
        change(&mut state, |book, p| tick(book, 0, p, 4));
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                vec![],
                names(&["Values"]),
                names(&["Region", "Product"]),
                names(&["Sum of Qty", "Sum of Amount"])
            ]
        );
        assert_eq!(grid(&state)[0], "Row Labels|Sum of Qty|Sum of Amount");
        assert_eq!(grid(&state)[1], "East|7|42");
        assert_eq!(grid(&state)[11], "Grand Total|28|92");
        assert!((0..5).all(|f| ticked(pivot, f) == (f != 2)));

        // Each tick was a step of its own.
        state.undo();
        assert_eq!(grid(&state)[0], "Row Labels|Sum of Qty");
        state.redo();

        // Dates of two years are grouped by month, quarter and year.
        change(&mut state, |book, p| tick(book, 0, p, 2));
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot)[2],
            names(&[
                "Region",
                "Product",
                "Years (Date)",
                "Quarters (Date)",
                "Months (Date)"
            ])
        );
        assert!(ticked(pivot, 2), "the date is ticked by its groups");
        assert_eq!(
            grid(&state)[1..6],
            [
                "East|7|42",
                "Apples|5|30",
                "2025|5|30",
                "Qtr4|5|30",
                "Nov|5|30"
            ]
        );

        // Clearing the tick takes its groups off with it, and a value
        // field's tick its value field.
        change(&mut state, |_, p| untick(p, 2));
        change(&mut state, |_, p| untick(p, 4));
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                vec![],
                vec![],
                names(&["Region", "Product"]),
                names(&["Sum of Qty"])
            ]
        );
        assert!(!ticked(pivot, 2) && !ticked(pivot, 4));
    }

    #[test]
    fn fields_move_within_an_area_between_areas_and_off() {
        let mut state = state();
        change(&mut state, |book, p| {
            for field in [0, 1, 3, 4] {
                tick(book, 0, p, field);
            }
        });
        let pivot = state.book.pivot_tables()[0].clone();
        let can = |area, at, change| can_move(&pivot, area, at, change);
        // Region, first of the rows.
        assert!(!can(FieldArea::Rows, 0, ChipMove::Up));
        assert!(!can(FieldArea::Rows, 0, ChipMove::Beginning));
        assert!(can(FieldArea::Rows, 0, ChipMove::Down));
        assert!(can(FieldArea::Rows, 0, ChipMove::End));
        assert!(!can(FieldArea::Rows, 0, ChipMove::To(FieldArea::Rows)));
        assert!(can(FieldArea::Rows, 0, ChipMove::To(FieldArea::Values)));
        assert!(can(FieldArea::Rows, 0, ChipMove::To(FieldArea::Filters)));
        // The values, alone on the columns.
        assert!(!can(FieldArea::Columns, 0, ChipMove::Up));
        assert!(!can(FieldArea::Columns, 0, ChipMove::Down));
        assert!(!can(
            FieldArea::Columns,
            0,
            ChipMove::To(FieldArea::Filters)
        ));
        assert!(can(FieldArea::Columns, 0, ChipMove::To(FieldArea::Rows)));
        assert!(can(FieldArea::Columns, 0, ChipMove::Remove));
        // A value field.
        assert!(!can(FieldArea::Values, 0, ChipMove::To(FieldArea::Values)));
        assert!(can(FieldArea::Values, 0, ChipMove::To(FieldArea::Rows)));
        assert!(can(FieldArea::Values, 0, ChipMove::Down));

        // Product above Region.
        change(&mut state, |book, p| {
            assert!(move_chip(book, 0, p, FieldArea::Rows, 1, ChipMove::Up));
        });
        assert_eq!(grid(&state)[1..3], ["Apples|9|45", "East|5|30"]);
        // The values down the rows, then first among them.
        change(&mut state, |book, p| {
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Columns,
                0,
                ChipMove::To(FieldArea::Rows)
            ));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(areas(pivot)[1], Vec::<String>::new());
        assert_eq!(areas(pivot)[2], names(&["Product", "Region", "Values"]));
        assert!(pivot.data_on_rows && pivot.data_position.is_none());
        change(&mut state, |book, p| {
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Rows,
                2,
                ChipMove::Beginning
            ));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(areas(pivot)[2], names(&["Values", "Product", "Region"]));
        assert_eq!(pivot.data_position, Some(0));
        // Region to the filters, Product to the columns.
        change(&mut state, |book, p| {
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Rows,
                2,
                ChipMove::To(FieldArea::Filters)
            ));
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Rows,
                1,
                ChipMove::To(FieldArea::Columns)
            ));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                names(&["Region"]),
                names(&["Product"]),
                names(&["Values"]),
                names(&["Sum of Qty", "Sum of Amount"])
            ]
        );
        assert_eq!(
            grid(&state),
            [
                "|Column Labels|||",
                "Values|Apples|Figs|Pears|Grand Total",
                "Sum of Qty|9|10|9|28",
                "Sum of Amount|45|15|32|92"
            ]
        );
        // A text field moved to the values is counted, and leaves where
        // it was; a value field moved to the rows is the field again.
        change(&mut state, |book, p| {
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Columns,
                0,
                ChipMove::To(FieldArea::Values)
            ));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot)[3],
            names(&["Sum of Qty", "Sum of Amount", "Count of Product"])
        );
        assert!(pivot.cols.is_empty());
        change(&mut state, |book, p| {
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Values,
                2,
                ChipMove::To(FieldArea::Rows)
            ));
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Values,
                1,
                ChipMove::Remove
            ));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                names(&["Region"]),
                vec![],
                names(&["Product"]),
                names(&["Sum of Qty"])
            ]
        );
        assert!(!pivot.data_on_rows, "one value field is no level");
        // Removing the values takes every value field.
        change(&mut state, |book, p| {
            tick(book, 0, p, 4);
            assert!(move_chip(
                book,
                0,
                p,
                FieldArea::Columns,
                0,
                ChipMove::Remove
            ));
        });
        assert!(state.book.pivot_tables()[0].data.is_empty());
        assert_eq!(
            grid(&state),
            ["Row Labels", "Apples", "Figs", "Pears", "Grand Total"]
        );
    }

    #[test]
    fn dragging_places_a_field_where_it_is_dropped() {
        let mut state = state();
        change(&mut state, |book, p| {
            assert!(drop_on(book, 0, p, Dragged::Field(1), FieldArea::Rows, 0));
            assert!(drop_on(book, 0, p, Dragged::Field(0), FieldArea::Rows, 0));
            assert!(drop_on(book, 0, p, Dragged::Field(3), FieldArea::Values, 0));
            // The same field twice in the values, named apart.
            assert!(drop_on(book, 0, p, Dragged::Field(3), FieldArea::Values, 1));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                vec![],
                names(&["Values"]),
                names(&["Region", "Product"]),
                names(&["Sum of Qty", "Sum of Qty2"])
            ]
        );
        change(&mut state, |book, p| {
            // Within the rows: Region after Product; dropped where it is,
            // nothing.
            assert!(!drop_on(
                book,
                0,
                p,
                Dragged::Chip(FieldArea::Rows, 0),
                FieldArea::Rows,
                1
            ));
            assert!(drop_on(
                book,
                0,
                p,
                Dragged::Chip(FieldArea::Rows, 0),
                FieldArea::Rows,
                2
            ));
            // From the list onto an area it is in already: moved there.
            assert!(drop_on(book, 0, p, Dragged::Field(0), FieldArea::Rows, 0));
            // Across: Product to the columns, before the values.
            assert!(drop_on(
                book,
                0,
                p,
                Dragged::Chip(FieldArea::Rows, 1),
                FieldArea::Columns,
                0
            ));
            // A value field dragged off the pane.
            assert!(drop_off(p, FieldArea::Values, 1));
        });
        let pivot = &state.book.pivot_tables()[0];
        assert_eq!(
            areas(pivot),
            [
                vec![],
                names(&["Product"]),
                names(&["Region"]),
                names(&["Sum of Qty"])
            ]
        );
        assert_eq!(
            grid(&state),
            [
                "Sum of Qty|Column Labels|||",
                "Row Labels|Apples|Figs|Pears|Grand Total",
                "East|5||2|7",
                "North|3|6|7|16",
                "South|1|4||5",
                "Grand Total|9|10|9|28"
            ]
        );
    }

    #[test]
    fn a_layout_given_whole_is_one_step_and_reaches_tables_of_the_same_data() {
        let mut state = state();
        let mut layout = state.book.pivot_tables()[0].clone();
        for field in [0, 3, 4] {
            tick(&state.book, 0, &mut layout, field);
        }
        // Held back: the table is as it was until the layout is given.
        assert_eq!(state.book.pivot_tables()[0].range.to_string(), "H3:J20");
        state.set_pivot_layout(0, layout.clone()).unwrap();
        assert_eq!(grid(&state)[4], "Grand Total|28|92");
        // The same again is no step.
        let same = state.book.pivot_tables()[0].clone();
        state.set_pivot_layout(0, same).unwrap();
        state.undo();
        assert_eq!(state.book.pivot_tables()[0].range.to_string(), "H3:J20");
        assert!(state.book.pivot_tables()[0].rows.is_empty());
    }
}
