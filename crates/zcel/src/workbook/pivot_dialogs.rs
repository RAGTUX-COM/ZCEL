//! The pivot table dialogs that work on values and fields: Value Field
//! Settings (how a value field sums up its records and how it shows
//! them, Excel's "Show Values As"), Grouping (dates by unit, numbers in
//! ranges, items by hand, and Ungroup), Insert Calculated Field and
//! Insert Calculated Item (each adding one, or changing or deleting one
//! there is).

use gpui::{
    AnyElement, Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use zcel_core::{
    Aggregate, BaseItem, CellValue, DateUnit, FieldKind, Grouping, ShowAs, TextBuffer,
};

use super::dialog_field::{column, row};
use super::text_input::{Surface, TextTarget};
use super::{Cancel, Confirm, LINE_H, Workbook, colors, dialog, widgets};
use crate::workbook::tokens;

actions!(
    zcel,
    [
        PivotValueSettings,
        PivotGroup,
        PivotUngroup,
        PivotCalculatedField,
        PivotCalculatedItem
    ]
);

const DIALOG_W: f32 = 720.;
/// Excel's Value Field Settings is 357 wide: its list of functions 222
/// wide and 88 high, Show values as 325 wide over two lists of 158.
const VALUE_W: f32 = 357.;
const FUNCTIONS_W: f32 = 222.;
const VALUE_LIST_H: f32 = 88.;
const SHOW_AS_W: f32 = 325.;
/// The page under Value Field Settings' two tabs, as high as Excel's.
const VALUE_PAGE_H: f32 = 175.;

/// What a dialog's OK button does.
type Press = fn(&mut Workbook, &mut Window, &mut Context<Workbook>);
const DIALOG_CONTEXT: &str = "PivotFields";

/// Value Field Settings: one value field's function and calculation.
pub(super) struct ValueDialog {
    index: usize,
    name: String,
    data: usize,
    function: Aggregate,
    show_as: ShowAs,
    base_field: usize,
    base_item: BaseItem,
    /// On the Show Values As tab.
    showing: bool,
    error: Option<String>,
}

/// The Grouping dialog for one field.
pub(super) struct GroupDialog {
    index: usize,
    name: String,
    field: usize,
    kind: FieldKind,
    /// Starting at, ending at (empty for the data's own), and by (a
    /// number, or for dates the number of days).
    texts: [TextBuffer; 3],
    current: usize,
    units: [bool; 7],
    /// The field's items, and whether each goes in the group.
    picked: Vec<(String, bool)>,
    error: Option<String>,
}

/// Insert Calculated Field, or Insert Calculated Item: a name and a
/// formula.
pub(super) struct CalcDialog {
    index: usize,
    name: String,
    /// The field whose items it works on (Insert Calculated Item), or
    /// none for a calculated field.
    item_of: Option<usize>,
    texts: [TextBuffer; 2],
    current: usize,
    /// What a click puts into the formula: the table's fields, or the
    /// field's items.
    fields: Vec<String>,
    /// The calculated fields or items there are, with their formulas.
    existing: Vec<(String, String)>,
    error: Option<String>,
}

impl CalcDialog {
    /// The calculated field or item of the name typed, if there is one
    /// (OK then changes it, and Delete takes it away).
    fn existing_named(&self) -> Option<&str> {
        let name = self.texts[0].text().trim();
        self.existing
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(n, _)| n.as_str())
    }
}

/// The dialogs, at most one open.
#[derive(Default)]
pub(super) struct FieldDialogs {
    pub(super) value: Option<ValueDialog>,
    pub(super) group: Option<GroupDialog>,
    pub(super) calc: Option<CalcDialog>,
}

impl FieldDialogs {
    pub(super) fn is_open(&self) -> bool {
        self.value.is_some() || self.group.is_some() || self.calc.is_some()
    }

    /// The text being typed into, if a dialog has one.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        if let Some(d) = &mut self.group {
            return Some(&mut d.texts[d.current]);
        }
        self.calc.as_mut().map(|d| &mut d.texts[d.current])
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        if let Some(d) = &self.group {
            return Some(&d.texts[d.current]);
        }
        self.calc.as_ref().map(|d| &d.texts[d.current])
    }
}

/// A number typed into the Grouping dialog: empty for the data's own, a
/// date where dates are grouped.
fn typed_number(text: &str, dates: bool) -> Result<Option<f64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match CellValue::parse_input(text) {
        Some(CellValue::Number(n)) => Ok(Some(n)),
        _ if dates => Err(format!("\u{201c}{text}\u{201d} isn\u{2019}t a date")),
        _ => Err(format!("\u{201c}{text}\u{201d} isn\u{2019}t a number")),
    }
}

/// The Grouping dialog for field `field` of pivot table `index`: what
/// it groups the field by, and for a field already grouped by dates or
/// in ranges, how, to change it, as Excel's shows it.
fn group_dialog(book: &zcel_core::Book, index: usize, field: usize) -> GroupDialog {
    let pivot = &book.pivot_tables()[index];
    let kind = book.pivot_field_kind(index, field);
    let items = pivot.fields[field].items.clone();
    let (mut by, mut units) = match kind {
        FieldKind::Dates => (
            "1".to_owned(),
            [false, false, false, false, true, true, true],
        ),
        _ => ("10".to_owned(), [false; 7]),
    };
    let (mut start, mut end) = (String::new(), String::new());
    let typed = |n: Option<f64>| {
        n.map(|n| match zcel_core::format::serial_to_datetime(n) {
            Some(d) if kind == FieldKind::Dates => format!("{}/{}/{}", d.month, d.day, d.year),
            _ => zcel_core::format_general(n),
        })
        .unwrap_or_default()
    };
    match book.pivot_field_grouping(index, field) {
        Some(Grouping::Dates {
            units: on,
            start: s,
            end: e,
            days,
        }) => {
            units = DateUnit::ALL.map(|u| on.contains(&u));
            by = zcel_core::format_general(days);
            (start, end) = (typed(s), typed(e));
        }
        Some(Grouping::Numbers {
            start: s,
            end: e,
            by: b,
        }) => {
            by = zcel_core::format_general(b);
            (start, end) = (typed(s), typed(e));
        }
        _ => {}
    }
    GroupDialog {
        index,
        name: pivot.name.clone(),
        field,
        kind,
        texts: [
            TextBuffer::new(start),
            TextBuffer::new(end),
            TextBuffer::new(by),
        ],
        current: 2,
        units,
        picked: items.into_iter().map(|i| (i, false)).collect(),
        error: None,
    }
}

/// What the Grouping dialog asks for, as the core takes it.
fn grouping_of(d: &GroupDialog) -> Result<Grouping, String> {
    let dates = d.kind == FieldKind::Dates;
    match d.kind {
        FieldKind::Items => {
            let picked: Vec<String> = d
                .picked
                .iter()
                .filter(|(_, on)| *on)
                .map(|(item, _)| item.clone())
                .collect();
            Ok(Grouping::Items(picked))
        }
        FieldKind::Numbers | FieldKind::Dates => {
            let start = typed_number(d.texts[0].text(), dates)?;
            let end = typed_number(d.texts[1].text(), dates)?;
            let by = match d.texts[2].text().trim().parse::<f64>() {
                Ok(n) if n > 0. => n,
                _ => return Err("By must be a number above 0".to_owned()),
            };
            if dates {
                let units: Vec<DateUnit> = DateUnit::ALL
                    .into_iter()
                    .zip(d.units)
                    .filter(|(_, on)| *on)
                    .map(|(u, _)| u)
                    .collect();
                if units.is_empty() {
                    return Err("Pick what to group the dates by".to_owned());
                }
                Ok(Grouping::Dates {
                    units,
                    start,
                    end,
                    days: by,
                })
            } else {
                Ok(Grouping::Numbers { start, end, by })
            }
        }
    }
}

/// A field name as a calculated field's formula writes it: quoted when
/// it is not a plain name.
/// A label with a rule to its right, heading a page of a dialog as
/// Excel's do.
fn ruled(label: Div) -> Div {
    div().flex().items_center().gap_2().child(label).child(
        div()
            .flex_1()
            .h(px(tokens::STROKE_THIN))
            .bg(colors::stroke1()),
    )
}

fn formula_name(name: &str) -> String {
    let plain = name.chars().all(|c| c.is_alphanumeric() || c == '_')
        && name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    if plain {
        name.to_owned()
    } else {
        format!("'{}'", name.replace('\'', "''"))
    }
}

impl Workbook {
    pub(super) fn on_pivot_field_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &PivotValueSettings, window, cx| {
            this.open_value_settings(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotGroup, window, cx| {
            this.group_pivot_selection(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotUngroup, _, cx| {
            this.ungroup_pivot_selection(cx);
        }))
        .on_action(cx.listener(|this, _: &PivotCalculatedField, window, cx| {
            this.open_calculated_field(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotCalculatedItem, window, cx| {
            this.open_calculated_item(window, cx);
        }))
    }

    fn field_notice(&mut self, text: &str, cx: &mut Context<Self>) {
        self.notice = Some(super::document::Notice::error(text.to_owned()));
        cx.notify();
    }

    fn open_value_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.active_pivot() else {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        };
        if self.state.book.pivot_tables()[index].data.is_empty() {
            self.field_notice("The PivotTable has no value fields", cx);
            return;
        }
        self.open_value_settings_for(index, 0, window, cx);
    }

    /// Value Field Settings for value field `data` of pivot table
    /// `index`.
    pub(super) fn open_value_settings_for(
        &mut self,
        index: usize,
        data: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(pivot) = self.state.book.pivot_tables().get(index) else {
            return;
        };
        let Some(first) = pivot.data.get(data) else {
            return;
        };
        self.pivots.fields.value = Some(ValueDialog {
            index,
            name: pivot.name.clone(),
            data,
            function: first.function,
            show_as: first.show_as,
            base_field: first.base_field,
            base_item: first.base_item,
            showing: false,
            error: None,
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    /// Group (Alt+Shift+Right), Excel's Group Selection: the items whose
    /// labels are selected go into a group. One label of a field of dates
    /// or numbers, or of a field grouping them ("Jan"), opens the Grouping
    /// dialog on them instead, showing how they are grouped, as in Excel;
    /// one of any other field opens it listing the field's items to tick,
    /// where
    /// Excel says it cannot group the selection, since zcel selects one
    /// range at a time and items apart could not be picked otherwise.
    fn group_pivot_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let mut result = Ok(None);
        self.apply(cx, |s| result = s.group_pivot_selection());
        match result {
            Ok(None) => {}
            Ok(Some((index, field))) => self.open_group_dialog(index, field, window, cx),
            Err(e) => self.field_notice(&e, cx),
        }
    }

    /// Ungroup (Alt+Shift+Left): the groups whose labels are selected
    /// come apart.
    fn ungroup_pivot_selection(&mut self, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let mut result = Ok(());
        self.apply(cx, |s| result = s.ungroup_pivot_selection());
        if let Err(e) = result {
            self.field_notice(&e, cx);
        }
    }

    fn open_group_dialog(
        &mut self,
        index: usize,
        field: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pivots.fields.group = Some(group_dialog(&self.state.book, index, field));
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn open_calculated_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some(index) = self.state.active_pivot() else {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        };
        let pivot = &self.state.book.pivot_tables()[index];
        let taken = |n: &str| pivot.fields.iter().any(|f| f.name.eq_ignore_ascii_case(n));
        let fresh = (1..)
            .map(|n| format!("Field{n}"))
            .find(|n| !taken(n))
            .unwrap_or_default();
        let mut name = TextBuffer::new(fresh);
        name.select_all();
        self.pivots.fields.calc = Some(CalcDialog {
            index,
            name: pivot.name.clone(),
            item_of: None,
            texts: [name, TextBuffer::new("= 0")],
            current: 0,
            // The data's fields, and the other calculated fields.
            fields: pivot
                .fields
                .iter()
                .filter(|f| f.database || f.formula.is_some())
                .map(|f| f.name.clone())
                .collect(),
            existing: pivot
                .fields
                .iter()
                .filter_map(|f| Some((f.name.clone(), format!("={}", f.formula.as_ref()?))))
                .collect(),
            error: None,
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    /// Insert Calculated Item, for the field at the active cell.
    fn open_calculated_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((index, field)) = self.state.active_pivot_field() else {
            self.field_notice(
                "Select an item of a field in a PivotTable to add a calculated item to it",
                cx,
            );
            return;
        };
        let book = &self.state.book;
        let pivot = &book.pivot_tables()[index];
        let f = &pivot.fields[field];
        if f.formula.is_some() || !f.database {
            self.field_notice(
                "Calculated items can\u{2019}t be added to a calculated or grouped field",
                cx,
            );
            return;
        }
        let items = book.pivot_field_items(index, field);
        let taken = |n: &str| items.iter().any(|i| i.eq_ignore_ascii_case(n));
        let fresh = (1..)
            .map(|n| format!("Formula{n}"))
            .find(|n| !taken(n))
            .unwrap_or_default();
        let mut name = TextBuffer::new(fresh);
        name.select_all();
        self.pivots.fields.calc = Some(CalcDialog {
            index,
            name: pivot.name.clone(),
            item_of: Some(field),
            texts: [name, TextBuffer::new("= 0")],
            current: 0,
            fields: items,
            existing: f
                .calculated_items
                .iter()
                .map(|c| (c.name.clone(), format!("={}", c.formula)))
                .collect(),
            error: None,
        });
        window.focus(&self.pivots.focus, cx);
        cx.notify();
    }

    fn close_field_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pivots.fields = FieldDialogs::default();
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn apply_value_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.value.take() else {
            return;
        };
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = s.set_pivot_value_field(
                d.index,
                d.data,
                d.function,
                (d.show_as, d.base_field, d.base_item),
            );
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                self.pivots.fields.value = Some(ValueDialog {
                    error: Some(e),
                    ..d
                });
                cx.notify();
            }
        }
    }

    fn apply_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.group.as_ref() else {
            return;
        };
        let (index, field) = (d.index, d.field);
        let result = grouping_of(d).and_then(|grouping| {
            let mut result = Ok(());
            self.apply(cx, |s| {
                result = s.group_pivot_field(index, field, &grouping)
            });
            result
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.group {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    /// OK in Insert Calculated Field or Item: adds the field or item, or
    /// changes the one of that name (Excel's Add and Modify).
    fn apply_calculated_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.calc.as_ref() else {
            return;
        };
        let (index, item_of, name, formula) = (
            d.index,
            d.item_of,
            d.texts[0].text().to_owned(),
            d.texts[1].text().to_owned(),
        );
        let existing = d.existing_named().map(str::to_owned);
        let field_of = |s: &crate::state::GridState, name: &str| {
            s.book.pivot_tables()[index]
                .fields
                .iter()
                .position(|f| f.formula.is_some() && f.name == name)
        };
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match (item_of, existing) {
                (Some(field), Some(name)) => {
                    s.change_pivot_calculated_item(index, field, &name, &formula)
                }
                (Some(field), None) => s.add_pivot_calculated_item(index, field, &name, &formula),
                (None, Some(name)) => match field_of(s, &name) {
                    Some(field) => s.change_pivot_calculated_field(index, field, &formula),
                    None => Err("There is no such calculated field".to_owned()),
                },
                (None, None) => s.add_pivot_calculated_field(index, &name, &formula),
            };
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.calc {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    /// Delete in Insert Calculated Field or Item: takes away the one of
    /// the name typed.
    fn delete_calculated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.pivots.fields.calc.as_ref() else {
            return;
        };
        let Some(name) = d.existing_named().map(str::to_owned) else {
            return;
        };
        let (index, item_of) = (d.index, d.item_of);
        let mut result = Ok(());
        self.apply(cx, |s| {
            result = match item_of {
                Some(field) => s.remove_pivot_calculated_item(index, field, &name),
                None => {
                    let field = s.book.pivot_tables()[index]
                        .fields
                        .iter()
                        .position(|f| f.formula.is_some() && f.name == name);
                    match field {
                        Some(field) => s.remove_pivot_calculated_field(index, field),
                        None => Err("There is no such calculated field".to_owned()),
                    }
                }
            };
        });
        match result {
            Ok(()) => self.close_field_dialogs(window, cx),
            Err(e) => {
                if let Some(d) = &mut self.pivots.fields.calc {
                    d.error = Some(e);
                }
                cx.notify();
            }
        }
    }

    fn edit_value(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut ValueDialog)) {
        if let Some(d) = &mut self.pivots.fields.value {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    fn edit_group(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut GroupDialog)) {
        if let Some(d) = &mut self.pivots.fields.group {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    fn edit_calc(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut CalcDialog)) {
        if let Some(d) = &mut self.pivots.fields.calc {
            f(d);
            d.error = None;
            cx.notify();
        }
    }

    /// A text field of a pivot dialog: typed into when `current`, else
    /// its text, a click away from being typed into.
    fn pivot_text_field(
        &self,
        label: &str,
        text: &str,
        current: bool,
        window: &Window,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let pick = std::rc::Rc::new(pick);
        let enter = pick.clone();
        let field = dialog::field(
            div(),
            label,
            text,
            false,
            current,
            cx,
            move |this, w, cx| {
                enter(this, w, cx);
            },
        )
        .flex_1()
        .h(px(LINE_H + 2.))
        .px_1()
        .flex()
        .items_center()
        .overflow_hidden()
        .bg(colors::bg1())
        .border_1()
        .cursor_text();
        if current {
            field
                .border_color(colors::stroke_focus())
                .child(self.text_view(Surface::Field(TextTarget::Pivot), LINE_H, window, cx))
        } else {
            field
                .border_color(colors::stroke1())
                .child(SharedString::from(text.to_owned()))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        pick(this, window, cx);
                    }),
                )
        }
    }

    /// The open one of these dialogs, drawn.
    pub(super) fn render_field_dialogs(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // The table may have gone (an undo in another window).
        let open = |index: usize, name: &str| {
            self.state
                .book
                .pivot_tables()
                .get(index)
                .is_some_and(|p| p.name == name)
        };
        let fields = &self.pivots.fields;
        let still_there = fields
            .value
            .as_ref()
            .map(|d| open(d.index, &d.name))
            .or_else(|| fields.group.as_ref().map(|d| open(d.index, &d.name)))
            .or_else(|| fields.calc.as_ref().map(|d| open(d.index, &d.name)))?;
        if !still_there {
            self.pivots.fields = FieldDialogs::default();
            return None;
        }
        let (title, body, ok): (SharedString, Div, Press) = if self.pivots.fields.value.is_some() {
            (
                "Value Field Settings".into(),
                self.value_body(cx)?,
                Self::apply_value_settings,
            )
        } else if self.pivots.fields.group.is_some() {
            (
                "Grouping".into(),
                self.group_body(window, cx)?,
                Self::apply_group,
            )
        } else {
            let d = self.pivots.fields.calc.as_ref()?;
            let pivot = self.state.book.pivot_tables().get(d.index)?;
            let title = match d.item_of.and_then(|f| pivot.fields.get(f)) {
                Some(f) => format!(
                    "Insert Calculated Item in \u{201c}{}\u{201d}",
                    f.shown_name()
                ),
                None => "Insert Calculated Field".to_owned(),
            };
            (
                title.into(),
                self.calc_body(window, cx)?,
                Self::apply_calculated_field,
            )
        };
        let error = self
            .pivots
            .fields
            .value
            .as_ref()
            .and_then(|d| d.error.clone())
            .or_else(|| {
                self.pivots
                    .fields
                    .group
                    .as_ref()
                    .and_then(|d| d.error.clone())
            })
            .or_else(|| {
                self.pivots
                    .fields
                    .calc
                    .as_ref()
                    .and_then(|d| d.error.clone())
            });
        // Insert Calculated Field and Item change or delete the one named.
        let named = self
            .pivots
            .fields
            .calc
            .as_ref()
            .is_some_and(|d| d.existing_named().is_some());
        let delete = named.then(|| dialog::button("Delete", cx, Self::delete_calculated));
        let buttons = dialog::buttons(delete.into_iter().chain([
            dialog::default_button(if named { "Modify" } else { "OK" }, cx, ok),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]));
        let width = if self.pivots.fields.value.is_some() {
            VALUE_W
        } else {
            DIALOG_W
        };
        let panel = dialog::panel(title.clone(), width, self.bar_height() + 24., window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.pivots.focus)
            .child(body)
            .children(error.map(|e| {
                div()
                    .mt_1()
                    .text_color(colors::danger_fg())
                    .child(SharedString::from(e))
            }))
            .child(buttons)
            .on_action(cx.listener(move |this, _: &Confirm, window, cx| ok(this, window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_field_dialogs(window, cx);
            }));
        let panel = if self.pivots.fields.value.is_some() {
            panel
        } else {
            self.text_keys(panel, TextTarget::Pivot, cx)
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(dialog::modal_backdrop(cx))
                .child(panel),
        )
    }

    /// Excel's Value Field Settings: the field's Source Name, the tabs
    /// Summarize Values By, with the list of functions, and Show Values
    /// As, with the calculation over the lists of its base field and base
    /// item. A PivotTable of several value fields has a box that says
    /// which one the dialog is on, where Excel opens on the one selected.
    fn value_body(&self, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.value.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let data = pivot.data.get(d.data)?;
        let source = pivot
            .fields
            .get(data.field)
            .map_or_else(|| data.name.clone(), |f| f.name.clone());
        let line = |label: Div, value: AnyElement| {
            row()
                .items_center()
                .child(label.w(px(80.)).flex_none())
                .child(value)
        };
        let mut head = column().gap_1().child(line(
            div().child("Source Name:"),
            div().child(SharedString::from(source)).into_any_element(),
        ));
        if pivot.data.len() > 1 {
            let names: Vec<SharedString> =
                pivot.data.iter().map(|f| f.name.clone().into()).collect();
            let picks: Vec<_> = pivot
                .data
                .iter()
                .map(|f| (f.function, f.show_as, f.base_field, f.base_item))
                .collect();
            let label = dialog::label("&Value field:");
            let which = widgets::combo(
                "Value field",
                &names,
                Some(d.data),
                &[],
                VALUE_W - 80. - 2. * tokens::SPACE_12,
                cx,
                move |this, at, _, cx| {
                    let Some(pick) = picks.get(at).copied() else {
                        return;
                    };
                    this.edit_value(cx, |d| {
                        d.data = at;
                        (d.function, d.show_as, d.base_field, d.base_item) = pick;
                    });
                },
            );
            head = head.child(line(label, which.into_any_element()));
        }
        let tabs =
            [("Summarize Values By", false), ("Show Values As", true)].map(|(name, show)| {
                widgets::tab(name, d.showing == show, cx, move |this, _, cx| {
                    this.edit_value(cx, |d| d.showing = show);
                })
            });
        let strip = widgets::tabs("Value Field Settings", tabs);
        let page = if d.showing {
            self.value_show_page(d, pivot, cx)
        } else {
            let label = dialog::label("&Summarize value field by");
            let rows = Aggregate::ALL.into_iter().enumerate().map(|(i, a)| {
                // Excel's name for it here; "Count" twice would be two
                // rows of one name.
                let name = if a == Aggregate::CountNumbers {
                    "Count Numbers"
                } else {
                    a.label()
                };
                let chosen = d.function == a;
                widgets::row(i, name, chosen, chosen, cx, move |this, _, cx| {
                    this.edit_value(cx, |d| d.function = a);
                })
            });
            let list = widgets::list_box("Summarize value field by", VALUE_LIST_H)
                .w(px(FUNCTIONS_W))
                .children(rows);
            column()
                .gap_1()
                .child(ruled(label))
                .child(
                    "Choose the type of calculation that you want to use to summarize data \
                     from the selected field",
                )
                .child(list)
        };
        Some(
            column().gap_2().child(head).child(
                column()
                    .child(strip)
                    .child(widgets::page().h(px(VALUE_PAGE_H)).p_2p5().child(page)),
            ),
        )
    }

    /// The Show Values As tab: the calculation, and the base field and
    /// base item of those that compare with one, dimmed for the rest as
    /// in Excel.
    fn value_show_page(
        &self,
        d: &ValueDialog,
        pivot: &zcel_core::PivotTable,
        cx: &mut Context<Self>,
    ) -> Div {
        let label = dialog::label("Show values &as");
        let shows: Vec<SharedString> = ShowAs::ALL.into_iter().map(|s| s.label().into()).collect();
        let show = widgets::combo(
            "Show values as",
            &shows,
            ShowAs::ALL.iter().position(|s| *s == d.show_as),
            &[],
            SHOW_AS_W,
            cx,
            |this, at, _, cx| this.edit_value(cx, |d| d.show_as = ShowAs::ALL[at]),
        );
        let half = (SHOW_AS_W - tokens::SPACE_8) / 2.;
        let (needs_field, needs_item) = (d.show_as.needs_field(), d.show_as.needs_item());
        let field_label = if needs_field {
            dialog::label("Base &field:")
        } else {
            widgets::disabled_label("Base &field:")
        };
        let mut fields = widgets::list_box("Base field", VALUE_LIST_H).w(px(half));
        if needs_field {
            let rows = pivot
                .fields
                .iter()
                .enumerate()
                .filter(|(_, f)| f.formula.is_none())
                .map(|(i, f)| {
                    let chosen = d.base_field == i;
                    widgets::row(i, f.name.clone(), chosen, chosen, cx, move |this, _, cx| {
                        this.edit_value(cx, |d| {
                            d.base_field = i;
                            d.base_item = BaseItem::Previous;
                        });
                    })
                });
            fields = fields.children(rows);
        }
        let item_label = if needs_item {
            dialog::label("Base &item:")
        } else {
            widgets::disabled_label("Base &item:")
        };
        let mut items = widgets::list_box("Base item", VALUE_LIST_H).w(px(half));
        if needs_item {
            // A base item is named by its place among the field's items
            // as the cache lists them.
            let listed = pivot.fields.get(d.base_field).map_or_else(Vec::new, |f| {
                if f.cache_items.is_empty() {
                    f.items.clone()
                } else {
                    f.cache_items.clone()
                }
            });
            let named = listed
                .into_iter()
                .enumerate()
                .map(|(n, item)| (SharedString::from(item), BaseItem::Item(n)));
            let all = [
                (SharedString::from("(previous)"), BaseItem::Previous),
                (SharedString::from("(next)"), BaseItem::Next),
            ]
            .into_iter()
            .chain(named);
            let rows = all.enumerate().map(|(i, (name, item))| {
                let chosen = d.base_item == item;
                widgets::row(i, name, chosen, chosen, cx, move |this, _, cx| {
                    this.edit_value(cx, |d| d.base_item = item);
                })
            });
            items = items.children(rows);
        }
        column().gap_1().child(ruled(label)).child(show).child(
            row()
                .gap_2()
                .child(column().gap_1().child(field_label).child(fields))
                .child(column().gap_1().child(item_label).child(items)),
        )
    }

    fn group_body(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.group.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let line = |label: &'static str| div().w(px(110.)).flex_none().child(label);
        let field_name = pivot.fields.get(d.field)?.name.clone();
        let kinds = [
            ("Dates", FieldKind::Dates),
            ("Numbers in ranges", FieldKind::Numbers),
            ("Selected items", FieldKind::Items),
        ]
        .map(|(label, kind)| {
            dialog::choice(label, d.kind == kind, cx, move |this, _, cx| {
                this.edit_group(cx, |d| d.kind = kind);
            })
        });
        let mut body = div()
            .mt_2()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_color(colors::fg3())
                    .child(SharedString::from(format!("How {field_name} is grouped"))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(line("Group"))
                    .child(dialog::group("Group", kinds)),
            );
        if d.kind == FieldKind::Items {
            let items: Vec<Stateful<Div>> = d
                .picked
                .iter()
                .enumerate()
                .take(60)
                .map(|(i, (item, on))| {
                    dialog::checkbox(item.clone(), *on, cx, move |this, _, cx| {
                        this.edit_group(cx, |d| d.picked[i].1 ^= true);
                    })
                })
                .collect();
            return Some(
                body.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(line("Items to group"))
                        .children(items),
                ),
            );
        }
        let labels = [
            "Starting at",
            "Ending at",
            if d.kind == FieldKind::Dates {
                "Number of days"
            } else {
                "By"
            },
        ];
        for (i, label) in labels.into_iter().enumerate() {
            let text = d.texts[i].text().to_owned();
            let field = self.pivot_text_field(
                label,
                &text,
                d.current == i,
                window,
                cx,
                move |this, _, cx| {
                    this.edit_group(cx, |d| d.current = i);
                },
            );
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(line(label))
                    .child(field)
                    .children((i < 2).then(|| {
                        div()
                            .text_color(colors::fg3())
                            .child("empty for the data\u{2019}s own")
                    })),
            );
        }
        if d.kind == FieldKind::Dates {
            let units: Vec<Stateful<Div>> = DateUnit::ALL
                .into_iter()
                .enumerate()
                .map(|(i, unit)| {
                    dialog::checkbox(unit.label(), d.units[i], cx, move |this, _, cx| {
                        this.edit_group(cx, |d| d.units[i] ^= true);
                    })
                })
                .collect();
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .child(line("By"))
                    .children(units),
            );
        }
        Some(body)
    }

    fn calc_body(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.calc.as_ref()?;
        let line = |label: &'static str| div().w(px(110.)).flex_none().child(label);
        let mut body = div().mt_2().flex().flex_col().gap_2();
        for (i, label) in ["Name", "Formula"].into_iter().enumerate() {
            let text = d.texts[i].text().to_owned();
            let field = self.pivot_text_field(
                label,
                &text,
                d.current == i,
                window,
                cx,
                move |this, _, cx| {
                    this.edit_calc(cx, |d| d.current = i);
                },
            );
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(line(label))
                    .child(field),
            );
        }
        // One there is, clicked, is put in to be changed or deleted.
        let existing: Vec<Stateful<Div>> = d
            .existing
            .iter()
            .map(|(name, formula)| {
                let chosen = d.existing_named() == Some(name.as_str());
                let (name, formula) = (name.clone(), formula.clone());
                dialog::choice(name.clone(), chosen, cx, move |this, _, cx| {
                    let (name, formula) = (name.clone(), formula.clone());
                    this.edit_calc(cx, |d| {
                        d.texts = [TextBuffer::new(name), TextBuffer::new(formula)];
                        d.current = 1;
                    });
                })
            })
            .collect();
        if !existing.is_empty() {
            let label = if d.item_of.is_some() {
                "Items there are"
            } else {
                "Fields there are"
            };
            body = body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(line(label))
                    .child(dialog::group(label, existing).flex_1().flex_wrap()),
            );
        }
        // A field clicked goes into the formula where it is being typed.
        let fields: Vec<Stateful<Div>> = d
            .fields
            .iter()
            .map(|name| {
                let written = formula_name(name);
                dialog::choice(name.clone(), false, cx, move |this, _, cx| {
                    let written = written.clone();
                    this.edit_calc(cx, |d| {
                        d.current = 1;
                        d.texts[1].insert(&written);
                    });
                })
            })
            .take(60)
            .collect();
        let (insert, note) = if d.item_of.is_some() {
            (
                "Insert item",
                "The item is worked out at each cell from the items it names, and the totals take it in, as in Excel.",
            )
        } else {
            (
                "Insert field",
                "The formula works on the sums of the fields it names, as in Excel.",
            )
        };
        Some(
            body.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .child(line(insert))
                    .children(fields),
            )
            .child(div().text_color(colors::fg3()).child(note)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbook::a11y_shell::seen;
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, CellRef};

    /// A workbook in a headless window, its grid with the keyboard, on a
    /// sheet of a pivot table of sales by region and product: North,
    /// Apples, Pears, South, Apples down A4:A8.
    fn open_sales(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(super::super::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let rows = [
                    ["Region", "Product", "Amount"],
                    ["North", "Apples", "10"],
                    ["North", "Pears", "20"],
                    ["South", "Apples", "5"],
                ];
                let state = &mut wb.state;
                for (r, line) in rows.iter().enumerate() {
                    for (c, text) in line.iter().enumerate() {
                        state.select(CellRef::new(r as u32, c as u32), false);
                        state.type_text(text);
                        state.commit();
                    }
                }
                state.select(CellRef::new(1, 0), false);
                state.insert_pivot_table().unwrap();
                state.arrange_pivot(0, |p| p.rows = vec![0, 1]).unwrap();
                let focus = wb.focus.clone();
                window.focus(&focus, cx);
            });
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[gpui::test]
    fn value_field_settings_is_excels_two_tabs_of_lists(cx: &mut TestAppContext) {
        let (wb, vcx) = open_sales(cx);
        wb.update_in(vcx, |wb, window, cx| wb.open_value_settings(window, cx));
        vcx.run_until_parked();
        let of = |role: Role, name: &str| {
            seen::last_frame()
                .into_iter()
                .find(|a| a.role == role && a.label == name)
                .unwrap_or_else(|| panic!("no {name}"))
        };
        of(Role::Dialog, "Value Field Settings");
        assert_eq!(of(Role::Tab, "Summarize Values By").selected, Some(true));
        let list = of(Role::ListBox, "Summarize value field by");
        assert_eq!(list.shortcut.as_deref(), None);
        let function = wb.read_with(vcx, |wb, _| {
            wb.pivots.fields.value.as_ref().unwrap().function
        });
        assert_eq!(
            of(Role::ListBoxOption, function.label()).selected,
            Some(true)
        );
        of(Role::ListBoxOption, "Count Numbers");
        // Alt+S goes to the list, where Down chooses the next function.
        vcx.simulate_keystrokes("alt-s down");
        vcx.run_until_parked();
        let next = wb.read_with(vcx, |wb, _| {
            wb.pivots.fields.value.as_ref().unwrap().function
        });
        assert_ne!(next, function);
        // Show Values As: a combo box over the two lists, which wait for
        // a calculation that compares.
        wb.update_in(vcx, |wb, _, cx| wb.edit_value(cx, |d| d.showing = true));
        vcx.run_until_parked();
        assert_eq!(of(Role::Tab, "Show Values As").selected, Some(true));
        let show = of(Role::ComboBox, "Show values as");
        assert_eq!(show.value.as_deref(), Some(ShowAs::Normal.label()));
        assert_eq!(show.shortcut.as_deref(), Some("Alt+A"));
        of(Role::ListBox, "Base field");
        of(Role::ListBox, "Base item");
        assert!(
            !seen::last_frame()
                .iter()
                .any(|a| a.role == Role::ListBoxOption),
            "no base to choose for No Calculation"
        );
        wb.update_in(vcx, |wb, _, cx| {
            wb.edit_value(cx, |d| d.show_as = ShowAs::Difference);
        });
        vcx.run_until_parked();
        of(Role::ListBoxOption, "(previous)");
        // OK sets the function chosen, in one step.
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let set = wb.read_with(vcx, |wb, _| {
            assert!(wb.pivots.fields.value.is_none());
            let data = &wb.state.book.pivot_tables()[0].data[0];
            (data.function, data.show_as)
        });
        assert_eq!(set, (next, ShowAs::Difference));
    }

    #[gpui::test]
    fn group_on_a_month_opens_the_grouping_of_the_dates(cx: &mut TestAppContext) {
        cx.update(|cx| cx.bind_keys(super::super::key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: Some(zcel_core::format::date_serial(2024, 2, 1)),
            end: None,
            days: 1.,
        };
        vcx.update(|window, cx| {
            wb.update(cx, |wb, cx| {
                let rows = [
                    ["Region", "Amount", "Date"],
                    ["North", "10", "1/15/2024"],
                    ["North", "20", "2/20/2024"],
                    ["South", "5", "1/9/2025"],
                ];
                let state = &mut wb.state;
                for (r, line) in rows.iter().enumerate() {
                    for (c, text) in line.iter().enumerate() {
                        state.select(CellRef::new(r as u32, c as u32), false);
                        state.type_text(text);
                        state.commit();
                    }
                }
                state.select(CellRef::new(1, 0), false);
                state.insert_pivot_table().unwrap();
                state.arrange_pivot(0, |p| p.rows = vec![2]).unwrap();
                state.group_pivot_field(0, 2, &by).unwrap();
                let focus = wb.focus.clone();
                window.focus(&focus, cx);
            });
        });
        vcx.run_until_parked();
        // The label "Feb" of "Months (Date)" selected.
        let feb = vcx.update(|_, cx| {
            let book = &wb.read(cx).state.book;
            (3..12)
                .map(|row| CellRef::new(row, 0))
                .find(|at| book.pivot_label_at(0, *at) == Some((3, "Feb".to_owned())))
        });
        let feb = feb.expect("a label Feb");
        wb.update(vcx, |wb, _| wb.state.select(feb, false));
        vcx.simulate_keystrokes("alt-shift-right");
        let dialog = vcx.update(|_, cx| {
            wb.read(cx).pivots.fields.group.as_ref().map(|d| {
                (
                    d.field,
                    d.kind,
                    d.texts[0].text().to_owned(),
                    grouping_of(d),
                )
            })
        });
        assert_eq!(
            dialog,
            Some((2, FieldKind::Dates, "2/1/2024".to_owned(), Ok(by)))
        );
    }

    #[gpui::test]
    fn alt_shift_arrows_group_on_the_grid_and_select_by_word_where_text_is_typed(
        cx: &mut TestAppContext,
    ) {
        let (wb, vcx) = open_sales(cx);
        let fields = |vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| wb.read(cx).state.book.pivot_tables()[0].fields.len())
        };
        // Apples and Pears under North selected: Alt+Shift+Right groups
        // them, Alt+Shift+Left takes the group apart.
        wb.update(vcx, |wb, _| {
            wb.state.select(at("A5"), false);
            wb.state.select(at("A6"), true);
        });
        let keys = vcx.update(|window, cx| window.keystroke_text_for(&PivotGroup, cx));
        assert_eq!(keys, "alt-shift-right", "the keys the menus name for Group");
        vcx.simulate_keystrokes("alt-shift-right");
        assert_eq!(fields(vcx), 4);
        wb.update(vcx, |wb, _| wb.state.select(at("A5"), false));
        vcx.simulate_keystrokes("alt-shift-left");
        assert_eq!(fields(vcx), 3);

        // In a cell's entry, on a label or not, they select by word.
        for cell in ["A5", "H2"] {
            wb.update(vcx, |wb, _| wb.state.select(at(cell), false));
            vcx.simulate_input("ab cd");
            vcx.simulate_keystrokes("f2 home alt-shift-right");
            let selected = vcx.update(|_, cx| {
                wb.read(cx)
                    .state
                    .editor()
                    .map(|e| e.buffer.selected_text().to_owned())
            });
            assert_eq!(selected.as_deref().map(str::trim), Some("ab"), "{cell}");
            vcx.simulate_keystrokes("alt-shift-left");
            let selected = vcx.update(|_, cx| {
                wb.read(cx)
                    .state
                    .editor()
                    .map(|e| e.buffer.selected_text().to_owned())
            });
            assert_eq!(selected.as_deref(), Some(""), "{cell}");
            vcx.simulate_keystrokes("escape");
            assert_eq!(fields(vcx), 3);
        }

        // In the Name Box too, the grid on a label of the table.
        wb.update(vcx, |wb, _| wb.state.select(at("A5"), false));
        wb.update_in(vcx, |wb, window, cx| wb.open_name_box(window, cx));
        vcx.simulate_input("ab cd");
        vcx.simulate_keystrokes("home");
        let open = vcx.update(|_, cx| wb.read(cx).name_box.as_ref().map(|b| b.text().to_owned()));
        assert_eq!(open.as_deref(), Some("ab cd"));
        vcx.simulate_keystrokes("alt-shift-right");
        let dialog = vcx.update(|_, cx| wb.read(cx).pivots.fields.group.is_some());
        assert!(!dialog, "the Grouping dialog opened");
        let selected = vcx.update(|_, cx| {
            wb.read(cx)
                .name_box
                .as_ref()
                .map(|b| b.selected_text().to_owned())
        });
        assert_eq!(selected.as_deref().map(str::trim), Some("ab"));
        assert_eq!(fields(vcx), 3);
        vcx.simulate_keystrokes("escape");
    }

    #[test]
    fn the_grouping_dialog_reads_its_fields_as_the_core_takes_them() {
        let dialog = |kind, texts: [&str; 3], units: [bool; 7]| GroupDialog {
            index: 0,
            name: "P".to_owned(),
            field: 0,
            kind,
            texts: texts.map(TextBuffer::new),
            current: 0,
            units,
            picked: vec![("Apples".to_owned(), true), ("Figs".to_owned(), false)],
            error: None,
        };
        let numbers = dialog(FieldKind::Numbers, ["1", "", "4"], [false; 7]);
        assert_eq!(
            grouping_of(&numbers),
            Ok(Grouping::Numbers {
                start: Some(1.),
                end: None,
                by: 4.
            })
        );
        let months = [false, false, false, false, true, false, true];
        let dates = dialog(FieldKind::Dates, ["1/15/2024", "", "1"], months);
        assert_eq!(
            grouping_of(&dates),
            Ok(Grouping::Dates {
                units: vec![DateUnit::Months, DateUnit::Years],
                start: Some(zcel_core::format::date_serial(2024, 1, 15)),
                end: None,
                days: 1.
            })
        );
        assert!(grouping_of(&dialog(FieldKind::Dates, ["", "", "1"], [false; 7])).is_err());
        assert!(grouping_of(&dialog(FieldKind::Numbers, ["x", "", "4"], [false; 7])).is_err());
        assert!(grouping_of(&dialog(FieldKind::Numbers, ["", "", "0"], [false; 7])).is_err());
        assert_eq!(
            grouping_of(&dialog(FieldKind::Items, ["", "", ""], [false; 7])),
            Ok(Grouping::Items(vec!["Apples".to_owned()]))
        );
        assert_eq!(formula_name("Amount"), "Amount");
        assert_eq!(formula_name("Unit Price"), "'Unit Price'");
    }

    #[test]
    fn the_calculated_dialogs_change_the_one_named_and_add_others() {
        let dialog = |name: &str| CalcDialog {
            index: 0,
            name: "P".to_owned(),
            item_of: Some(1),
            texts: [TextBuffer::new(name), TextBuffer::new("=Apples*2")],
            current: 1,
            fields: vec!["Apples".to_owned(), "Big Figs".to_owned()],
            existing: vec![("Orchard".to_owned(), "=Product[Apples]".to_owned())],
            error: None,
        };
        assert_eq!(dialog(" orchard ").existing_named(), Some("Orchard"));
        assert_eq!(dialog("Formula1").existing_named(), None);
        assert_eq!(formula_name("Big Figs"), "'Big Figs'");
    }
}
