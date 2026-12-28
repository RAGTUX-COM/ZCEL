//! The pivot table dialogs that work on values and fields: Value Field
//! Settings (how a value field is named, sums up its records and shows
//! them, Excel's "Show Values As"), Grouping (dates by unit, numbers in
//! ranges, items by hand, and Ungroup), Insert Calculated Field and
//! Insert Calculated Item (each adding one, or changing or deleting one
//! there is), laid out as Excel's. What the pivot dialogs share is here:
//! at most one is open, and its text is [`TextTarget::Pivot`]'s.

use gpui::{Context, Div, SharedString, Stateful, Window, actions, div, prelude::*, px};
use zcel_core::{
    Aggregate, BaseItem, CellValue, DateUnit, FieldKind, Grouping, ShowAs, TextBuffer,
};

use super::dialog_field::{self, column, heading, labelled, row};
use super::pivot_filter::FilterDialog;
use super::pivot_manage::ManageDialog;
use super::pivot_recommend::RecommendDialog;
use super::pivot_settings::{CreateDialog, OptionsDialog, SettingsDialog, function_name};
use super::pivot_sort::HeadingDialog;
use super::pivot_styles::StylesGallery;
use super::text_input::TextTarget;
use super::{Cancel, Confirm, Workbook, colors, controls, dialog, widgets};
use crate::state::{BoxStyle, ValueSettings, value_field_name};
use crate::workbook::tokens;

actions!(
    zcel,
    [
        PivotValueSettings,
        PivotGroup,
        PivotGroupField,
        PivotUngroup,
        PivotCalculatedField,
        PivotCalculatedItem
    ]
);

/// Excel's Grouping dialog is 244 wide for dates and 209 for numbers,
/// and Insert Calculated Field 466, its lists 222 by 117.
const DATES_W: f32 = 244.;
const NUMBERS_W: f32 = 209.;
const ITEMS_W: f32 = 260.;
const CALC_W: f32 = 466.;
const CALC_LIST_W: f32 = 212.;
const CALC_LIST_H: f32 = 114.;
/// How far a group's controls are set in from its heading.
const INSET: f32 = 10.;
/// The most items the Grouping dialog lists to tick.
const MOST_ITEMS: usize = 500;
/// Excel's Value Field Settings is 357 wide: its list of functions 222
/// wide; Show values as is as wide as the page, over two lists.
const VALUE_W: f32 = 357.;
const FUNCTIONS_W: f32 = 222.;
const VALUE_LIST_H: f32 = 98.;
const SHOW_AS_W: f32 = 309.;
/// The page under Value Field Settings' two tabs, as high as Excel's.
const VALUE_PAGE_H: f32 = 188.;

/// What a dialog's OK button does.
type Press = fn(&mut Workbook, &mut Window, &mut Context<Workbook>);

/// What the panel of a pivot dialog is besides its body and buttons.
pub(super) struct PivotPanel {
    pub(super) title: SharedString,
    pub(super) width: f32,
    /// Why OK was refused, shown under the body.
    pub(super) error: Option<String>,
    pub(super) ok: Press,
}
pub(super) const DIALOG_CONTEXT: &str = "PivotFields";

/// Value Field Settings: one value field's name, function, calculation
/// and number format.
pub(super) struct ValueDialog {
    index: usize,
    name: String,
    data: usize,
    /// The source field's name, which the value field is named after.
    source: String,
    /// Custom Name.
    text: TextBuffer,
    function: Aggregate,
    show_as: ShowAs,
    base_field: usize,
    base_item: BaseItem,
    /// The number format it has, and the one chosen in Number Format.
    format: String,
    chosen: Option<String>,
    /// On the Show Values As tab.
    showing: bool,
    error: Option<String>,
}

impl ValueDialog {
    /// Chooses `function`. A name made of the old one follows it.
    fn summarize_by(&mut self, function: Aggregate) {
        if self.text.text() == value_field_name(self.function, &self.source) {
            self.text = TextBuffer::new(value_field_name(function, &self.source));
        }
        self.function = function;
    }
}

/// The Grouping dialog for one field.
pub(super) struct GroupDialog {
    index: usize,
    name: String,
    field: usize,
    kind: FieldKind,
    /// Starting at, ending at, and by (a number, or for dates the number
    /// of days).
    texts: [TextBuffer; 3],
    current: usize,
    /// Starting at and ending at are the data's own ("Auto"), which are
    /// `own`.
    auto: [bool; 2],
    own: [String; 2],
    units: [bool; 7],
    /// The field's items, and whether each goes in the group.
    picked: Vec<(String, bool)>,
    error: Option<String>,
}

impl GroupDialog {
    /// A start or end typed over is no longer the data's own.
    fn settle_auto(&mut self) {
        for i in 0..2 {
            if self.texts[i].text() != self.own[i] {
                self.auto[i] = false;
            }
        }
    }

    /// Ticks or clears an Auto box; ticked, the data's own comes back.
    fn toggle_auto(&mut self, i: usize) {
        self.auto[i] ^= true;
        if self.auto[i] {
            self.texts[i] = TextBuffer::new(self.own[i].clone());
        }
    }

    /// Whether "Number of days" counts: with Days alone chosen.
    fn by_days(&self) -> bool {
        DateUnit::ALL
            .into_iter()
            .zip(self.units)
            .all(|(unit, on)| on == (unit == DateUnit::Days))
    }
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
    /// What Insert Field or Insert Item puts into the formula: the
    /// table's fields, or the field's items; and the one picked.
    fields: Vec<String>,
    picked: usize,
    /// The calculated fields or items there are, with their formulas.
    existing: Vec<(String, String)>,
    /// What Add or Modify last put in, which OK does not put in again.
    added: Option<[String; 2]>,
    error: Option<String>,
}

impl CalcDialog {
    /// The calculated field or item of the name typed, if there is one
    /// (Add is then Modify, and Delete takes it away).
    fn existing_named(&self) -> Option<&str> {
        let name = self.texts[0].text().trim();
        self.existing
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(n, _)| n.as_str())
    }

    fn typed(&self) -> [String; 2] {
        [0, 1].map(|i| self.texts[i].text().to_owned())
    }
}

/// The pivot dialogs, at most one open.
#[derive(Default)]
pub(super) struct FieldDialogs {
    pub(super) value: Option<ValueDialog>,
    pub(super) group: Option<GroupDialog>,
    pub(super) calc: Option<CalcDialog>,
    pub(super) create: Option<CreateDialog>,
    pub(super) recommend: Option<RecommendDialog>,
    pub(super) settings: Option<SettingsDialog>,
    pub(super) options: Option<OptionsDialog>,
    pub(super) filter: Option<FilterDialog>,
    pub(super) heading: Option<HeadingDialog>,
    pub(super) manage: Option<ManageDialog>,
    pub(super) styles: Option<StylesGallery>,
}

impl FieldDialogs {
    pub(super) fn is_open(&self) -> bool {
        self.create.is_some() || self.recommend.is_some() || self.table().is_some()
    }

    /// The table the open dialog is on, by index and name; none for
    /// Create PivotTable and Recommended PivotTables.
    fn table(&self) -> Option<(usize, &str)> {
        let value = self.value.as_ref().map(|d| (d.index, &d.name));
        value
            .or_else(|| self.group.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.calc.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.settings.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.options.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.filter.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.heading.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.manage.as_ref().map(|d| (d.index, &d.name)))
            .or_else(|| self.styles.as_ref().map(|d| (d.index, &d.name)))
            .map(|(index, name)| (index, name.as_str()))
    }

    /// The place among the open dialog's fields of the one typed in.
    fn current(&self) -> usize {
        let group = self.group.as_ref().map(|d| d.current);
        group
            .or_else(|| self.calc.as_ref().map(|d| d.current))
            .or_else(|| self.create.as_ref().map(|d| d.current))
            .or_else(|| self.heading.as_ref().map(|d| d.current))
            .or_else(|| self.options.as_ref().map(|d| d.current))
            .unwrap_or(0)
    }

    fn set_current(&mut self, place: usize) {
        if let Some(d) = &mut self.group {
            d.current = place;
        }
        if let Some(d) = &mut self.calc {
            d.current = place;
        }
        if let Some(d) = &mut self.create {
            d.current = place;
        }
        if let Some(d) = &mut self.heading {
            d.current = place;
        }
        if let Some(d) = &mut self.options {
            d.current = place;
        }
    }

    /// The text being typed into, if a dialog has one.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        let group = self.group.as_mut().map(|d| &mut d.texts[d.current]);
        group
            .or_else(|| self.calc.as_mut().map(|d| &mut d.texts[d.current]))
            .or_else(|| self.create.as_mut().map(|d| &mut d.texts[d.current]))
            .or_else(|| self.value.as_mut().map(|d| &mut d.text))
            .or_else(|| self.settings.as_mut().map(|d| &mut d.text))
            .or_else(|| self.options.as_mut().map(|d| &mut d.texts[d.current]))
            .or_else(|| self.filter.as_mut().map(|d| &mut d.search))
            .or_else(|| self.heading.as_mut().map(HeadingDialog::buffer))
            .or_else(|| self.manage.as_mut().map(|d| &mut d.text))
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        let group = self.group.as_ref().map(|d| &d.texts[d.current]);
        group
            .or_else(|| self.calc.as_ref().map(|d| &d.texts[d.current]))
            .or_else(|| self.create.as_ref().map(|d| &d.texts[d.current]))
            .or_else(|| self.value.as_ref().map(|d| &d.text))
            .or_else(|| self.settings.as_ref().map(|d| &d.text))
            .or_else(|| self.options.as_ref().map(|d| &d.texts[d.current]))
            .or_else(|| self.filter.as_ref().map(|d| &d.search))
            .or_else(|| self.heading.as_ref().map(HeadingDialog::buffer_ref))
            .or_else(|| self.manage.as_ref().map(|d| &d.text))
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
    let dates = kind == FieldKind::Dates;
    let shown = |n: f64| match zcel_core::format::serial_to_datetime(n) {
        Some(d) if dates => format!("{}/{}/{}", d.month, d.day, d.year),
        _ => zcel_core::format_general(n),
    };
    let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
    for value in book.pivot_field_values(index, field) {
        if let CellValue::Number(n) = value {
            (least, most) = (least.min(n), most.max(n));
        }
    }
    // Dates end at the day after the last, as Excel has it.
    let own = if least > most {
        [String::new(), String::new()]
    } else if dates {
        [shown(least.floor()), shown(most.floor() + 1.)]
    } else {
        [shown(least), shown(most)]
    };
    // Months for dates; for numbers the power of ten under their spread.
    let (mut by, mut units) = if dates {
        (1., DateUnit::ALL.map(|u| u == DateUnit::Months))
    } else if most - least >= 1. {
        (10f64.powf((most - least).log10().floor()), [false; 7])
    } else {
        (1., [false; 7])
    };
    let (mut start, mut end) = (None, None);
    match book.pivot_field_grouping(index, field) {
        Some(Grouping::Dates {
            units: on,
            start: s,
            end: e,
            days,
        }) => {
            units = DateUnit::ALL.map(|u| on.contains(&u));
            (start, end, by) = (s, e, days);
        }
        Some(Grouping::Numbers {
            start: s,
            end: e,
            by: b,
        }) => (start, end, by) = (s, e, b),
        _ => {}
    }
    let text = |typed: Option<f64>, own: &str| {
        TextBuffer::new(typed.map_or_else(|| own.to_owned(), shown))
    };
    GroupDialog {
        index,
        name: pivot.name.clone(),
        field,
        kind,
        texts: [
            text(start, &own[0]),
            text(end, &own[1]),
            TextBuffer::new(zcel_core::format_general(by)),
        ],
        current: 0,
        auto: [start.is_none(), end.is_none()],
        own,
        units,
        picked: pivot.fields[field]
            .items
            .iter()
            .map(|i| (i.clone(), false))
            .collect(),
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
            let typed = |i: usize| {
                if d.auto[i] && d.texts[i].text() == d.own[i] {
                    Ok(None)
                } else {
                    typed_number(d.texts[i].text(), dates)
                }
            };
            let (start, end) = (typed(0)?, typed(1)?);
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

/// Insert Calculated Field for pivot table `index`, or Insert Calculated
/// Item for its field `item_of`, with a name no other has.
fn calc_dialog(book: &zcel_core::Book, index: usize, item_of: Option<usize>) -> Option<CalcDialog> {
    let pivot = book.pivot_tables().get(index)?;
    let (stem, names, fields, existing): (_, Vec<String>, Vec<String>, Vec<_>) = match item_of {
        Some(field) => {
            let items = book.pivot_field_items(index, field);
            let existing = pivot.fields.get(field)?.calculated_items.iter();
            let existing = existing
                .map(|c| (c.name.clone(), format!("={}", c.formula)))
                .collect();
            ("Formula", items.clone(), items, existing)
        }
        None => (
            "Field",
            pivot.fields.iter().map(|f| f.name.clone()).collect(),
            // The data's fields, and the other calculated fields.
            pivot
                .fields
                .iter()
                .filter(|f| f.database || f.formula.is_some())
                .map(|f| f.name.clone())
                .collect(),
            pivot
                .fields
                .iter()
                .filter_map(|f| Some((f.name.clone(), format!("={}", f.formula.as_ref()?))))
                .collect(),
        ),
    };
    let taken = |n: &str| names.iter().any(|i| i.eq_ignore_ascii_case(n));
    let mut name = TextBuffer::new(
        (1..)
            .map(|n| format!("{stem}{n}"))
            .find(|n| !taken(n))
            .unwrap_or_default(),
    );
    name.select_all();
    Some(CalcDialog {
        index,
        name: pivot.name.clone(),
        item_of,
        texts: [name, TextBuffer::new("= 0")],
        current: 0,
        fields,
        picked: 0,
        existing,
        added: None,
        error: None,
    })
}

/// A field name as a calculated field's formula writes it: quoted when
/// it is not a plain name.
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
        // Outside a PivotTable the keys group rows and columns
        // (`outline.rs`).
        .on_action(cx.listener(|this, _: &PivotGroup, window, cx| {
            this.group_command(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotGroupField, window, cx| {
            this.group_pivot_field(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotUngroup, window, cx| {
            this.group_command(true, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotCalculatedField, window, cx| {
            this.open_calculated_field(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PivotCalculatedItem, window, cx| {
            this.open_calculated_item(window, cx);
        }))
    }

    pub(super) fn field_notice(&mut self, text: &str, cx: &mut Context<Self>) {
        self.notice = Some(super::document::Notice::error(text.to_owned()));
        cx.notify();
    }

    fn open_value_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        if self.state.active_pivot().is_none() {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        }
        // The value field the active cell shows, as Excel opens on.
        let Some((index, data)) = self.state.active_pivot_value() else {
            self.field_notice("The PivotTable has no value fields", cx);
            return;
        };
        self.open_value_settings_for(index, data, window, cx);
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
        let source = pivot
            .fields
            .get(first.field)
            .map_or_else(|| first.name.clone(), |f| f.name.clone());
        let mut text = TextBuffer::new(first.name.clone());
        text.select_all();
        self.pivots.fields.value = Some(ValueDialog {
            index,
            name: pivot.name.clone(),
            data,
            source,
            text,
            function: first.function,
            show_as: first.show_as,
            base_field: first.base_field,
            base_item: first.base_item,
            format: first
                .num_fmt
                .as_ref()
                .and_then(|f| f.code.clone())
                .unwrap_or_default(),
            chosen: None,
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
    pub(super) fn group_pivot_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Group Field: the Grouping dialog on the active cell's field of
    /// dates or numbers, however many of its labels are selected.
    fn group_pivot_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((index, field)) = self.state.active_pivot_field() else {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        };
        let base = self.state.book.pivot_grouped_field(index, field);
        if self.state.book.pivot_field_kind(index, base) == FieldKind::Items {
            self.field_notice("Only a field of dates or numbers can be grouped as one", cx);
            return;
        }
        self.open_group_dialog(index, field, window, cx);
    }

    /// Ungroup (Alt+Shift+Left): the groups whose labels are selected
    /// come apart.
    pub(super) fn ungroup_pivot_selection(&mut self, cx: &mut Context<Self>) {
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
        let Some(index) = self.state.pivot_in_hand() else {
            self.field_notice("Select a cell in a PivotTable first", cx);
            return;
        };
        self.show_calculated(index, None, window, cx);
    }

    /// Puts up Insert Calculated Field, or with `item_of` Insert
    /// Calculated Item.
    fn show_calculated(
        &mut self,
        index: usize,
        item_of: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pivots.fields.calc = calc_dialog(&self.state.book, index, item_of);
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
        self.show_calculated(index, Some(field), window, cx);
    }

    pub(super) fn close_field_dialogs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            let set = ValueSettings {
                name: d.text.text().to_owned(),
                function: d.function,
                show_as: (d.show_as, d.base_field, d.base_item),
                format: d.chosen.clone(),
            };
            result = s.set_pivot_value(d.index, d.data, set);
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

    /// OK in Insert Calculated Field or Item: what Add does, unless Add
    /// did it already, and the dialog closes.
    fn apply_calculated_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let calc = self.pivots.fields.calc.as_ref();
        let done = calc.is_some_and(|d| d.added.as_ref() == Some(&d.typed()));
        if done || self.put_calculated(cx) {
            self.close_field_dialogs(window, cx);
        }
    }

    /// Adds the calculated field or item typed, or changes the one of
    /// that name (Excel's Add and Modify), the dialog staying open. Says
    /// whether it could.
    fn put_calculated(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pivots.fields.calc.as_ref() else {
            return false;
        };
        let typed = d.typed();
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
        self.calculated_done(result, Some(typed), cx)
    }

    /// After Add, Modify or Delete: the lists have the table's fields or
    /// items as they are now, and `kept` (or a fresh name) is typed. Why
    /// it could not be done is shown instead. Says whether it was.
    fn calculated_done(
        &mut self,
        result: Result<(), String>,
        kept: Option<[String; 2]>,
        cx: &mut Context<Self>,
    ) -> bool {
        cx.notify();
        let Some(d) = &mut self.pivots.fields.calc else {
            return false;
        };
        if let Err(e) = result {
            d.error = Some(e);
            return false;
        }
        if let Some(mut now) = calc_dialog(&self.state.book, d.index, d.item_of) {
            if let Some([name, formula]) = kept {
                now.added = Some([name.clone(), formula.clone()]);
                now.texts = [TextBuffer::new(name), TextBuffer::new(formula)];
            }
            *d = now;
        }
        true
    }

    /// Delete in Insert Calculated Field or Item: takes away the one of
    /// the name typed.
    fn delete_calculated(&mut self, _: &mut Window, cx: &mut Context<Self>) {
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
        self.calculated_done(result, None, cx);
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

    /// A text field of a pivot dialog, named `name`, at `place` among the
    /// dialog's fields.
    #[track_caller]
    pub(super) fn pivot_text(
        &self,
        name: &str,
        text: &TextBuffer,
        place: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.pivot_box(name, text, place, None, window, cx)
    }

    /// The same for a box that takes a reference, written in `style`.
    #[track_caller]
    pub(super) fn pivot_box(
        &self,
        name: &str,
        text: &TextBuffer,
        place: usize,
        style: impl Into<Option<BoxStyle>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        self.dialog_ref_field(
            TextTarget::Pivot,
            name,
            text.text(),
            self.pivots.fields.current() == place,
            style,
            window,
            cx,
            move |this, _, cx| {
                this.pivots.fields.set_current(place);
                cx.notify();
            },
        )
    }

    /// A pivot dialog's panel over the window: `body` over `buttons`.
    pub(super) fn pivot_panel(
        &self,
        panel: PivotPanel,
        body: Div,
        buttons: Div,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ok = panel.ok;
        let top = self.bar_height() + 24.;
        let el = dialog::panel(panel.title, panel.width, top, window, cx)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.pivots.focus)
            .child(body)
            .children(dialog_field::error_line(panel.error.as_deref()))
            .child(buttons)
            .on_action(cx.listener(move |this, _: &Confirm, window, cx| ok(this, window, cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                this.close_field_dialogs(window, cx);
            }));
        let el = self.text_keys(el, TextTarget::Pivot, cx);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(dialog::modal_backdrop(cx))
            .child(el)
    }

    /// The open pivot dialog, drawn.
    pub(super) fn render_field_dialogs(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        // The table may have gone (an undo in another window).
        let gone = self.pivots.fields.table().is_some_and(|(index, name)| {
            let tables = self.state.book.pivot_tables();
            tables.get(index).is_none_or(|p| p.name != name)
        });
        if gone {
            self.pivots.fields = FieldDialogs::default();
            return None;
        }
        if let Some(d) = &mut self.pivots.fields.group {
            d.settle_auto();
        }
        let d = &self.pivots.fields;
        if d.create.is_some() {
            self.create_panel(window, cx)
        } else if d.recommend.is_some() {
            self.recommend_panel(window, cx)
        } else if d.settings.is_some() {
            self.settings_panel(window, cx)
        } else if d.options.is_some() {
            self.options_panel(window, cx)
        } else if d.filter.is_some() {
            self.filter_panel(window, cx)
        } else if d.heading.is_some() {
            self.heading_panel(window, cx)
        } else if d.manage.is_some() {
            self.manage_panel(window, cx)
        } else if d.styles.is_some() {
            self.pivot_styles_panel(window, cx)
        } else if d.value.is_some() {
            self.value_panel(window, cx)
        } else if d.group.is_some() {
            self.group_panel(window, cx)
        } else {
            self.calc_panel(window, cx)
        }
    }

    /// Number Format, which opens Format Cells on its Number page.
    fn choose_value_format(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &self.pivots.fields.value {
            let code = d.chosen.clone().unwrap_or_else(|| d.format.clone());
            self.open_format_for_value(&code, window, cx);
        }
    }

    /// The number format chosen there, which OK gives the value field.
    pub(super) fn take_value_format(&mut self, code: String, cx: &mut Context<Self>) {
        self.edit_value(cx, |d| {
            if code != d.format {
                d.chosen = Some(code);
            }
        });
    }

    /// Excel's Value Field Settings: the field's Source Name and Custom
    /// Name, the tabs Summarize Values By, with the list of functions,
    /// and Show Values As, with the calculation over the lists of its
    /// base field and base item, and Number Format.
    fn value_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.value.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let label = dialog::label("&Custom Name:");
        let text = self.pivot_text("Custom Name", &d.text, 0, window, cx);
        let head = column()
            .gap_1()
            .child(
                row()
                    .child(labelled(div().child("Source Name:"), 78.))
                    .child(SharedString::from(d.source.clone())),
            )
            .child(row().child(labelled(label, 78.)).child(text.flex_1()));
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
                let chosen = d.function == a;
                widgets::row(
                    i,
                    function_name(a),
                    chosen,
                    false,
                    cx,
                    move |this, _, cx| {
                        this.edit_value(cx, |d| d.summarize_by(a));
                    },
                )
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
        let body = column().gap_2().child(head).child(
            column()
                .child(strip)
                .child(widgets::page().h(px(VALUE_PAGE_H)).p_2p5().child(page)),
        );
        let format = dialog::button("&Number Format", cx, Self::choose_value_format);
        let buttons = div()
            .flex()
            .items_end()
            .justify_between()
            .child(format)
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_value_settings),
                dialog::button("Cancel", cx, Self::close_field_dialogs),
            ]));
        let frame = PivotPanel {
            title: "Value Field Settings".into(),
            width: VALUE_W,
            error: d.error.clone(),
            ok: Self::apply_value_settings,
        };
        Some(self.pivot_panel(frame, body, buttons, window, cx))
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
                    widgets::row(i, f.name.clone(), chosen, false, cx, move |this, _, cx| {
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
                widgets::row(i, name, chosen, false, cx, move |this, _, cx| {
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

    /// Excel's Grouping dialog for dates or numbers; for a field of
    /// anything else, zcel's list of its items to tick.
    fn group_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.group.as_ref()?;
        let (width, body) = match d.kind {
            FieldKind::Items => (ITEMS_W, group_items(d, cx)),
            FieldKind::Dates => (DATES_W, self.group_dates(d, window, cx)),
            FieldKind::Numbers => {
                let ends = self.group_ends(d, window, cx);
                let label = dialog::label("&By:");
                let by = self.pivot_text("By", &d.texts[2], 2, window, cx);
                let by = row()
                    .pl(px(INSET))
                    .child(labelled(label.pl(px(17.)), 88.))
                    .child(by.flex_1());
                (NUMBERS_W, ends.child(by))
            }
        };
        let frame = PivotPanel {
            title: "Grouping".into(),
            width,
            error: d.error.clone(),
            ok: Self::apply_group,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_group),
            dialog::button("Cancel", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    /// Where the groups start and end, each the data's own while ticked.
    fn group_ends(&self, d: &GroupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let ends = [
            ("&Starting at:", "Starting at"),
            ("&Ending at:", "Ending at"),
        ];
        let mut lines = Vec::new();
        for (i, (label, name)) in ends.into_iter().enumerate() {
            let auto = dialog::checkbox(label, d.auto[i], cx, move |this, _, cx| {
                this.edit_group(cx, |d| d.toggle_auto(i));
            });
            let text = self.pivot_text(name, &d.texts[i], i, window, cx);
            lines.push(
                row()
                    .pl(px(INSET))
                    .child(div().w(px(88.)).flex_none().child(auto))
                    .child(text.flex_1()),
            );
        }
        column().gap_1().child(heading("Auto")).children(lines)
    }

    fn group_dates(&self, d: &GroupDialog, window: &Window, cx: &mut Context<Self>) -> Div {
        let ends = self.group_ends(d, window, cx);
        let units: Vec<_> = DateUnit::ALL
            .into_iter()
            .enumerate()
            .map(|(i, unit)| {
                dialog::checkbox(unit.label(), d.units[i], cx, move |this, _, cx| {
                    this.edit_group(cx, |d| d.units[i] ^= true);
                })
            })
            .collect();
        let units = controls::list_box(dialog::list("By"))
            .px_1()
            .children(units);
        let text = d.texts[2].text();
        let (label, days) = if d.by_days() {
            let label = dialog::label("&Number of days:");
            let days = self.dialog_spin(
                TextTarget::Pivot,
                "Number of days",
                text,
                d.current == 2,
                dialog_field::SPIN_W,
                window,
                cx,
                |this, _, cx| this.edit_group(cx, |d| d.current = 2),
                |this, up, _, cx| {
                    this.edit_group(cx, |d| {
                        let days = d.texts[2].text().trim().parse::<f64>().unwrap_or(1.);
                        let days = if up { days + 1. } else { days - 1. };
                        d.texts[2] = TextBuffer::new(days.clamp(1., 32_767.).to_string());
                    });
                },
            );
            (label, days)
        } else {
            let label = widgets::disabled_label("&Number of days:");
            let days = widgets::disabled_spin("Number of days", text, dialog_field::SPIN_W);
            (label, days)
        };
        ends.child(heading("By"))
            .child(div().pl(px(INSET)).child(units))
            .child(row().justify_end().child(label).child(days))
    }

    /// Excel's Insert Calculated Field and Item: the name and formula,
    /// with Add (Modify on one there is) and Delete beside them, over the
    /// fields and items to put into the formula.
    fn calc_panel(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let d = self.pivots.fields.calc.as_ref()?;
        let pivot = self.state.book.pivot_tables().get(d.index)?;
        let of = match d.item_of {
            Some(field) => Some(pivot.fields.get(field)?.shown_name().to_owned()),
            None => None,
        };
        let named = d.existing_named().is_some();
        let name_label = dialog::label("&Name:");
        let name = self.pivot_text("Name", &d.texts[0], 0, window, cx);
        let add = if named { "Modif&y" } else { "&Add" };
        let add = dialog::button(add, cx, |this, _, cx| {
            this.put_calculated(cx);
        });
        let formula_label = dialog::label("For&mula:");
        let formula = self.pivot_text("Formula", &d.texts[1], 1, window, cx);
        let delete = if named {
            dialog::button("&Delete", cx, Self::delete_calculated)
        } else {
            dialog::disabled_button("&Delete")
        };
        let line = |label: Div, field: Stateful<Div>, button: Stateful<Div>| {
            row()
                .child(labelled(label, 44.))
                .child(field.flex_1())
                .child(button.w(px(controls::BUTTON_W)).flex_none())
        };
        let mut body = column()
            .gap_2()
            .child(line(name_label, name, add))
            .child(line(formula_label, formula, delete));
        // Excel drops these from the name's field.
        if !d.existing.is_empty() {
            let names: Vec<SharedString> =
                d.existing.iter().map(|(n, _)| n.clone().into()).collect();
            let at = d
                .existing_named()
                .and_then(|n| d.existing.iter().position(|(e, _)| e == n));
            let label = dialog::label("E&xisting:");
            let list = widgets::combo(
                "Existing",
                &names,
                at,
                &[],
                CALC_LIST_W,
                cx,
                |this, at, _, cx| {
                    this.edit_calc(cx, |d| {
                        if let Some((name, formula)) = d.existing.get(at).cloned() {
                            d.texts = [TextBuffer::new(name), TextBuffer::new(formula)];
                            d.current = 1;
                        }
                    });
                },
            );
            body = body.child(row().child(labelled(label, 44.)).child(list));
        }
        let list = |label: Div, list: Stateful<Div>, button: Stateful<Div>| {
            column()
                .gap_1()
                .w(px(CALC_LIST_W))
                .child(label)
                .child(list)
                .child(div().flex().justify_end().child(button))
        };
        let lists = if let Some(of) = &of {
            // A calculated item takes the items of its own field alone.
            let field = div()
                .px_1()
                .text_color(colors::fg_disabled())
                .child(SharedString::from(of.clone()));
            let own = list(
                widgets::disabled_label("&Fields:"),
                widgets::list_box("Fields", CALC_LIST_H).child(field),
                dialog::disabled_button("Ins&ert Field"),
            );
            let label = dialog::label("&Items:");
            let items = calc_names("Items", d, cx);
            let button = dialog::button("Inser&t Item", cx, Self::insert_calculated_name);
            row()
                .justify_between()
                .child(own)
                .child(list(label, items, button))
        } else {
            let label = dialog::label("&Fields:");
            let fields = calc_names("Fields", d, cx);
            let button = dialog::button("Ins&ert Field", cx, Self::insert_calculated_name);
            row().child(list(label, fields, button))
        };
        let body = body
            .child(div().h(px(tokens::STROKE_THIN)).bg(colors::stroke1()))
            .child(lists);
        let frame = PivotPanel {
            title: match &of {
                Some(of) => format!("Insert Calculated Item in \"{of}\"").into(),
                None => "Insert Calculated Field".into(),
            },
            width: CALC_W,
            error: d.error.clone(),
            ok: Self::apply_calculated_field,
        };
        let buttons = dialog::buttons([
            dialog::default_button("OK", cx, Self::apply_calculated_field),
            dialog::button("Close", cx, Self::close_field_dialogs),
        ]);
        Some(self.pivot_panel(frame, body, buttons, window, cx))
    }

    /// Insert Field or Insert Item: the one picked goes into the formula
    /// where it is being typed.
    fn insert_calculated_name(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit_calc(cx, |d| {
            if let Some(name) = d.fields.get(d.picked) {
                let written = formula_name(name);
                d.current = 1;
                // The formula a new one starts with gives way to a name.
                if d.texts[1].text() == "= 0" {
                    d.texts[1] = TextBuffer::new("= ");
                }
                d.texts[1].insert(&written);
            }
        });
    }
}

/// The list named `label` of what can go into a calculated field's or
/// item's formula.
fn calc_names(label: &'static str, d: &CalcDialog, cx: &mut Context<Workbook>) -> Stateful<Div> {
    let list = widgets::list_box(label, CALC_LIST_H);
    let rows: Vec<_> = d
        .fields
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let on = i == d.picked;
            widgets::row(i, name.clone(), on, false, cx, move |this, _, cx| {
                this.edit_calc(cx, |d| d.picked = i);
            })
        })
        .collect();
    list.children(rows)
}

/// A field's items to tick, which go in one group: where Excel says
/// "Cannot group that selection."
fn group_items(d: &GroupDialog, cx: &mut Context<Workbook>) -> Div {
    let label = dialog::label("&Items to group:");
    let items: Vec<_> = d
        .picked
        .iter()
        .take(MOST_ITEMS)
        .enumerate()
        .map(|(i, (item, on))| {
            dialog::checkbox(item.clone(), *on, cx, move |this, _, cx| {
                this.edit_group(cx, |d| d.picked[i].1 ^= true);
            })
        })
        .collect();
    let list = controls::list_box(dialog::list("Items to group"))
        .max_h(px(220.))
        .px_1()
        .overflow_y_scroll()
        .children(items);
    column().gap_1().child(label).child(list)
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

    /// The control last drawn as `role` under `name`.
    fn drawn(role: Role, name: &str) -> super::super::a11y_shell::Access {
        seen::last_frame()
            .into_iter()
            .find(|a| a.role == role && a.label == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    #[gpui::test]
    fn field_settings_gives_a_field_its_own_functions(cx: &mut TestAppContext) {
        let (wb, vcx) = open_sales(cx);
        // North's label: Active Field names its field, and Field Settings
        // is about it.
        let open = |wb: &mut Workbook, window: &mut Window, cx: &mut Context<Workbook>| {
            wb.state.select(at("A4"), false);
            assert_eq!(
                wb.state.active_pivot_field_name().as_deref(),
                Some("Region")
            );
            wb.open_field_settings_for(0, 0, window, cx);
        };
        wb.update_in(vcx, open);
        vcx.run_until_parked();
        for (key, name, role) in [
            ("alt-c", "Custom", Role::RadioButton),
            (
                "alt-i",
                "Include new items in manual filter",
                Role::CheckBox,
            ),
        ] {
            vcx.simulate_keystrokes(key);
            vcx.run_until_parked();
            drawn(role, name);
        }
        for function in ["Average", "Max"] {
            drawn(Role::CheckBox, function);
        }
        wb.update_in(vcx, |wb, _, cx| {
            wb.edit_settings(cx, |d| {
                assert!(d.custom && d.layout.new_items);
                d.layout.functions[2] = true;
                d.layout.functions[3] = true;
                d.layout.page_break = true;
            });
        });
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        let field = wb.read_with(vcx, |wb, _| {
            let pivot = &wb.state.book.pivot_tables()[0];
            let shown = |a: &str| wb.state.book.display(wb.state.sheet(), at(a));
            assert_eq!(shown("A7").as_deref(), Some("North Average"));
            assert_eq!(shown("B7").as_deref(), Some("15"));
            assert_eq!(shown("A8").as_deref(), Some("North Max"));
            pivot.fields[0].clone()
        });
        assert!(field.page_break && field.new_items);
        // Automatic drops the functions, whatever was ticked.
        wb.update_in(vcx, open);
        vcx.run_until_parked();
        assert!(wb.read_with(vcx, |wb, _| {
            wb.pivots.fields.settings.as_ref().unwrap().custom
        }));
        vcx.simulate_keystrokes("alt-a enter");
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            let field = &wb.state.book.pivot_tables()[0].fields[0];
            assert_eq!(field.functions, [false; 11]);
            assert!(field.subtotal && field.page_break);
        });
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
            !seen::last_frame_but_previews()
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
        // GPUI spells the keys as the platform does: symbols on macOS.
        let wanted = if cfg!(target_os = "macos") {
            "\u{2325}\u{21e7}\u{2192}"
        } else {
            "alt-shift-right"
        };
        assert_eq!(keys, wanted, "the keys the menus name for Group");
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
            auto: texts.map(str::is_empty)[..2].try_into().unwrap(),
            texts: texts.map(TextBuffer::new),
            current: 0,
            own: [String::new(), String::new()],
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
            picked: 0,
            added: None,
            existing: vec![("Orchard".to_owned(), "=Product[Apples]".to_owned())],
            error: None,
        };
        assert_eq!(dialog(" orchard ").existing_named(), Some("Orchard"));
        assert_eq!(dialog("Formula1").existing_named(), None);
        assert_eq!(formula_name("Big Figs"), "'Big Figs'");
    }
}
