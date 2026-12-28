//! The PivotTable Fields pane, as Excel has it (`docs/design.md`, 3.17):
//! a box to search the fields by, the list of fields each with a check
//! box, and the four areas (Filters, Columns, Rows, Values) with the
//! fields in them. Ticking a field adds it to the area Excel chooses; a
//! field is dragged from the list to an area, between areas and within
//! one, and each field of an area has a menu that does the same from the
//! keyboard. Every change is the table's at once, as one undo step,
//! unless Defer Layout Update holds them back for Update.
//!
//! The pane is not a dialog: the grid stays in use, and the pane shows
//! while the active cell is in a pivot table and hides when it is not,
//! until it is closed (Analyze > Field List shows it again). What a
//! change does to the layout is in `state/pivot_fields.rs`, without a
//! window.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Bounds, ClickEvent, Context, Div, ElementId, FocusHandle, KeyDownEvent, MenuItem,
    Pixels, Point, Render, ScrollHandle, SharedString, Stateful, Window, actions, canvas, div,
    point, prelude::*, px,
};
use zcel_core::{PivotTable, TextBuffer};

use super::a11y_shell::{Access, Press, on_expand, on_press};
use super::chrome::icon;
use super::controls::{self, Button, Glyph};
use super::dialog_keys::Kind;
use super::document::Notice;
use super::task_pane::PaneId;
use super::text_input::TextTarget;
use super::tokens::{self, TokenStyle};
use super::{Cancel, Confirm, Workbook, colors, dialog};
use crate::ribbon::letters::CHIP_MENU;
use crate::state::pivot_fields::{
    self as fields, ChipMove, Dragged, FieldArea, FieldChip, chip_name, chips,
};

actions!(zcel, [SortPivotFieldsAZ, SortPivotFieldsBySource]);

/// What the menu of a field in an area does: the `at`th field of `area`
/// is moved or taken off.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct MovePivotField {
    pub area: FieldArea,
    pub at: usize,
    pub change: ChipMove,
}

/// Field Settings, or Value Field Settings, for the `at`th field of
/// `area`.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PivotAreaFieldSettings {
    pub area: FieldArea,
    pub at: usize,
}

/// Lays the pane out as its Tools menu says.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct PivotPaneLayout {
    pub layout: PaneLayout,
}

/// How the pane shows its two sections, as Excel's Tools menu names
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneLayout {
    #[default]
    Stacked,
    SideBySide,
    FieldsOnly,
    AreasTwoByTwo,
    AreasOneByFour,
}

impl PaneLayout {
    const ALL: [Self; 5] = [
        Self::Stacked,
        Self::SideBySide,
        Self::FieldsOnly,
        Self::AreasTwoByTwo,
        Self::AreasOneByFour,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Stacked => "Fields Section and Areas Section Stacked",
            Self::SideBySide => "Fields Section and Areas Section Side-By-Side",
            Self::FieldsOnly => "Fields Section Only",
            Self::AreasTwoByTwo => "Areas Section Only (2 by 2)",
            Self::AreasOneByFour => "Areas Section Only (1 by 4)",
        }
    }

    const fn shows_fields(self) -> bool {
        matches!(self, Self::Stacked | Self::SideBySide | Self::FieldsOnly)
    }

    const fn shows_areas(self) -> bool {
        !matches!(self, Self::FieldsOnly)
    }
}

// Excel's pane, measured over UI Automation (Excel 16.0.20625, 100%).
/// The pane's sides to its controls.
const INSET: f32 = 8.;
/// The Tools button, its top from the title row, and the search box
/// under it.
const TOOLS_W: f32 = 46.;
const TOOLS_H: f32 = 30.;
const TOOLS_TOP: f32 = 7.;
const SEARCH_TOP: f32 = 14.;
const SEARCH_H: f32 = 24.;
/// The list of fields: its top from the search box, and a row of it.
const LIST_TOP: f32 = 18.;
const FIELD_ROW: f32 = 24.;
/// How much taller than two area boxes the list is.
const LIST_OVER: f32 = 38.;
/// "Drag fields between areas below:" from the list, an area's heading
/// and its box, and the second row of areas from the first.
const AREAS_TOP: f32 = 18.;
const AREAS_LABEL: f32 = 17.;
const HEADING_H: f32 = 23.;
const AREA_ROW_GAP: f32 = 12.;
const AREA_GAP: f32 = 8.;
/// A field in an area: its height and the room to the next.
const CHIP_H: f32 = 25.;
const CHIP_GAP: f32 = 2.;
/// Defer Layout Update's row, from the areas and from the pane's foot.
const DEFER_TOP: f32 = 19.;
const DEFER_H: f32 = 27.;
const FOOT: f32 = 3.;

/// A layout held back while Defer Layout Update is on: the table it is
/// for as it was when the first change was made, and the layout.
struct Pending {
    index: usize,
    base: PivotTable,
    layout: PivotTable,
}

/// The pane's own state.
pub(super) struct FieldsPane {
    pub(super) focus: FocusHandle,
    pub(super) search: TextBuffer,
    /// The search box is the field typed in.
    searching: bool,
    /// The field the list's selection is on.
    row: usize,
    defer: bool,
    pending: Option<Pending>,
    layout: PaneLayout,
    sort_az: bool,
    /// Closed by its Close button or by Field List: it stays hidden.
    closed: bool,
    /// Whether the pane was wanted when the window was last drawn.
    wanted: bool,
    /// The keyboard opened the menu that is open, so what it runs gives
    /// the pane the keyboard back.
    by_keys: bool,
    /// The field of an area whose menu is open.
    menu_of: Option<(FieldArea, usize)>,
    list_scroll: ScrollHandle,
    /// Where the Tools button and each field of an area were drawn, for
    /// their menus to open under.
    anchors: Rc<RefCell<HashMap<Anchor, Bounds<Pixels>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Anchor {
    Tools,
    Chip(FieldArea, usize),
}

const TOOLS_MENU: &str = "pivot-fields-tools";

impl FieldsPane {
    /// Whether the list has the fields by name rather than as the data
    /// has them.
    pub(super) const fn sorted_by_name(&self) -> bool {
        self.sort_az
    }

    pub(super) const fn sort_by_name(&mut self, by_name: bool) {
        self.sort_az = by_name;
    }

    pub(super) fn new(cx: &gpui::App) -> Self {
        Self {
            focus: cx.focus_handle(),
            search: TextBuffer::default(),
            searching: false,
            row: 0,
            defer: false,
            pending: None,
            layout: PaneLayout::default(),
            sort_az: false,
            closed: false,
            wanted: false,
            by_keys: false,
            menu_of: None,
            list_scroll: ScrollHandle::new(),
            anchors: Rc::default(),
        }
    }

    /// The text the search box holds, while it is the field typed in.
    pub(super) fn buffer(&mut self) -> Option<&mut TextBuffer> {
        self.searching.then_some(&mut self.search)
    }

    pub(super) fn buffer_ref(&self) -> Option<&TextBuffer> {
        self.searching.then_some(&self.search)
    }

    /// The pane lost the keyboard: no field of it is typed in.
    pub(super) fn left(&mut self) {
        self.searching = false;
    }
}

/// What follows the pointer while a field is dragged.
struct Ghost {
    name: SharedString,
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Drawn outside the window's root, whose text style it needs.
        chip_box(div())
            .font_family(tokens::interface_font(cx))
            .type_body()
            .w(px(150.))
            .opacity(0.9)
            .child(div().truncate().child(self.name.clone()))
    }
}

/// The look of a field in an area: a bordered box with its name.
fn chip_box<E: Styled>(el: E) -> E {
    el.h(px(CHIP_H))
        .flex()
        .flex_none()
        .items_center()
        .px(px(6.))
        .bg(colors::bg1())
        .border_1()
        .border_color(colors::stroke1())
        .text_color(colors::fg1())
}

/// An invisible layer over `el`'s box that notes where it was drawn.
fn anchored(anchors: &Rc<RefCell<HashMap<Anchor, Bounds<Pixels>>>>, anchor: Anchor) -> Div {
    let anchors = anchors.clone();
    div().absolute().inset_0().child(
        canvas(
            move |bounds, _, _| {
                anchors.borrow_mut().insert(anchor, bounds);
            },
            |_, (), _, _| {},
        )
        .size_full(),
    )
}

/// The icon Excel heads an area with.
const fn area_icon(area: FieldArea) -> &'static str {
    match area {
        FieldArea::Filters => "filter",
        FieldArea::Columns => "layout_column_two",
        FieldArea::Rows => "layout_row_two",
        FieldArea::Values => "autosum",
    }
}

/// The fields of `pivot` the list shows for `search`, in the data's
/// order or A to Z.
fn listed(pivot: &PivotTable, search: &str, sort_az: bool) -> Vec<usize> {
    let want = search.trim().to_lowercase();
    let mut list: Vec<usize> = (0..pivot.fields.len())
        .filter(|f| want.is_empty() || pivot.fields[*f].shown_name().to_lowercase().contains(&want))
        .collect();
    if sort_az {
        list.sort_by_key(|f| pivot.fields[*f].shown_name().to_lowercase());
    }
    list
}

impl Workbook {
    pub(super) fn on_pivot_pane_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, action: &MovePivotField, window, cx| {
            let (area, at, change) = (action.area, action.at, action.change);
            this.change_fields(cx, move |book, index, layout| {
                fields::move_chip(book, index, layout, area, at, change);
            });
            this.back_to_fields(window, cx);
        }))
        .on_action(
            cx.listener(|this, action: &PivotAreaFieldSettings, window, cx| {
                this.pivots.pane.by_keys = false;
                this.open_area_field_settings(action.area, action.at, window, cx);
            }),
        )
        .on_action(cx.listener(|this, action: &PivotPaneLayout, window, cx| {
            this.pivots.pane.layout = action.layout;
            this.back_to_fields(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SortPivotFieldsAZ, window, cx| {
            this.pivots.pane.sort_az = true;
            this.back_to_fields(window, cx);
        }))
        .on_action(
            cx.listener(|this, _: &SortPivotFieldsBySource, window, cx| {
                this.pivots.pane.sort_az = false;
                this.back_to_fields(window, cx);
            }),
        )
        // A field dragged out of its area, onto the sheet or anywhere
        // else in the window, leaves the table.
        .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
            this.drop_field_off(*dragged, cx);
        }))
    }

    /// A menu of the pane ran: the pane has the keyboard again when it
    /// was the keyboard that opened the menu.
    fn back_to_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.pivots.pane.by_keys) && self.fields_pane_shown() {
            let focus = self.pivots.pane.focus.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// What the pane `pane` of the dock is called now.
    pub(super) fn pane_title(&self, pane: PaneId) -> &'static str {
        match pane {
            PaneId::PivotFields if self.state.chart_pivot().is_some() => "PivotChart Fields",
            PaneId::FormatShape => self.state.format_title(),
            pane => pane.title(),
        }
    }

    /// What the pane heads `area` with: a PivotChart's by what they are in
    /// the chart.
    fn area_name(&self, area: FieldArea) -> &'static str {
        match area {
            FieldArea::Columns if self.state.chart_pivot().is_some() => "Legend (Series)",
            FieldArea::Rows if self.state.chart_pivot().is_some() => "Axis (Categories)",
            area => area.name(),
        }
    }

    /// Whether the pane is the one the dock shows.
    pub(super) fn fields_pane_shown(&self) -> bool {
        self.task_panes.dock.shown() == Some(PaneId::PivotFields)
    }

    /// Analyze > Field List: shows the pane, or hides it. With no pivot
    /// table at the active cell there are no fields to show.
    pub(super) fn toggle_field_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        if self.state.pivot_in_hand().is_none() {
            self.notice = Some(Notice::error(
                "Select a cell in a PivotTable to see its fields",
            ));
            cx.notify();
            return;
        }
        if self.fields_pane_shown() {
            self.close_task_pane(PaneId::PivotFields, window, cx);
        } else {
            self.show_field_list(cx);
        }
    }

    /// Shows the pane for the table at the active cell, where it was
    /// closed or is behind another pane. The grid keeps the keyboard.
    pub(super) fn show_field_list(&mut self, cx: &mut Context<Self>) {
        self.pivots.pane.closed = false;
        if self.state.pivot_in_hand().is_some() {
            self.task_panes.dock.open(PaneId::PivotFields);
            self.pivots.pane.wanted = true;
        }
        cx.notify();
    }

    /// The pane was closed: it stays so until Field List shows it.
    pub(super) fn field_list_closed(&mut self) {
        self.pivots.pane.closed = true;
    }

    /// Brings the pane in step with the selection before the window is
    /// drawn: it opens when the active cell comes into a pivot table and
    /// closes when it leaves, unless the pane was closed by hand.
    pub(super) fn sync_fields_pane(&mut self) {
        let wanted = !self.pivots.pane.closed && self.state.pivot_in_hand().is_some();
        let was = std::mem::replace(&mut self.pivots.pane.wanted, wanted);
        let dock = &mut self.task_panes.dock;
        if wanted && !was {
            dock.open(PaneId::PivotFields);
        } else if !wanted && dock.is_open(PaneId::PivotFields) {
            dock.close(PaneId::PivotFields);
            self.pivots.pane.left();
        }
    }

    /// The table the pane is for and the layout it shows: the table's
    /// own, or the one held back for Update. A layout held back for a
    /// table that has since changed otherwise is dropped.
    fn fields_layout(&mut self) -> Option<(usize, PivotTable)> {
        let index = self.state.pivot_in_hand()?;
        let table = self.state.book.pivot_tables().get(index)?;
        let pane = &mut self.pivots.pane;
        if pane
            .pending
            .as_ref()
            .is_some_and(|p| p.index != index || p.base != *table)
        {
            pane.pending = None;
        }
        Some((
            index,
            pane.pending
                .as_ref()
                .map_or_else(|| table.clone(), |p| p.layout.clone()),
        ))
    }

    /// Changes the layout the pane shows with `change`: the table takes
    /// it at once, as one undo step, or with Defer Layout Update on it is
    /// held back for Update.
    pub(super) fn change_fields(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&zcel_core::Book, usize, &mut PivotTable),
    ) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let Some((index, mut layout)) = self.fields_layout() else {
            return;
        };
        change(&self.state.book, index, &mut layout);
        if self.pivots.pane.defer {
            let base = self.state.book.pivot_tables()[index].clone();
            self.pivots.pane.pending = (layout != base).then_some(Pending {
                index,
                base,
                layout,
            });
            cx.notify();
        } else {
            self.give_fields(index, layout, cx);
        }
    }

    fn give_fields(&mut self, index: usize, layout: PivotTable, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| result = s.set_pivot_layout(index, layout));
        if let Err(e) = result {
            self.notice = Some(Notice::error(e));
        }
        cx.notify();
    }

    /// Ticks or clears `field` in the list.
    pub(super) fn toggle_listed_field(&mut self, field: usize, cx: &mut Context<Self>) {
        self.pivots.pane.row = field;
        self.change_fields(cx, |book, index, layout| {
            if fields::ticked(layout, field) {
                fields::untick(layout, field);
            } else {
                fields::tick(book, index, layout, field);
            }
        });
    }

    /// Drops what is dragged on `area`, before its `at`th field.
    pub(super) fn drop_field(
        &mut self,
        dragged: Dragged,
        area: FieldArea,
        at: usize,
        cx: &mut Context<Self>,
    ) {
        self.change_fields(cx, |book, index, layout| {
            fields::drop_on(book, index, layout, dragged, area, at);
        });
    }

    /// Drops what is dragged outside the areas: a field of an area leaves
    /// the table, a field of the list stays where it is.
    pub(super) fn drop_field_off(&mut self, dragged: Dragged, cx: &mut Context<Self>) {
        if let Dragged::Chip(area, at) = dragged {
            self.change_fields(cx, |_, _, layout| {
                fields::drop_off(layout, area, at);
            });
        }
    }

    /// Defer Layout Update: turned off, what was held back is the
    /// table's.
    pub(super) fn toggle_defer_layout(&mut self, cx: &mut Context<Self>) {
        self.pivots.pane.defer ^= true;
        if !self.pivots.pane.defer {
            self.update_fields(cx);
        }
        cx.notify();
    }

    /// Update: the layout held back is the table's, as one undo step.
    pub(super) fn update_fields(&mut self, cx: &mut Context<Self>) {
        if self.is_calculating() {
            return;
        }
        if let Some(pending) = self.pivots.pane.pending.take() {
            let current = self.state.book.pivot_tables().get(pending.index);
            if current == Some(&pending.base) && self.state.commit() {
                self.give_fields(pending.index, pending.layout, cx);
            }
        }
        cx.notify();
    }

    /// Whether a layout is held back for Update.
    #[cfg(test)]
    pub(super) fn fields_pending(&self) -> bool {
        self.pivots.pane.pending.is_some()
    }

    /// Field Settings for a field of the rows, columns or filters, Value
    /// Field Settings for a value field.
    fn open_area_field_settings(
        &mut self,
        area: FieldArea,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.state.pivot_in_hand() else {
            return;
        };
        let pivot = &self.state.book.pivot_tables()[index];
        match chips(pivot, area).get(at) {
            Some(FieldChip::Field(field)) => {
                self.open_field_settings_for(index, *field, window, cx);
            }
            Some(FieldChip::Value(data)) => {
                self.open_value_settings_for(index, *data, window, cx);
            }
            _ => {}
        }
    }

    /// The menu of the `at`th field of `area`, as Excel's has it.
    fn chip_menu(&mut self, area: FieldArea, at: usize) -> Vec<MenuItem> {
        let Some((_, layout)) = self.fields_layout() else {
            return Vec::new();
        };
        let held = self.pivots.pane.pending.is_some();
        let chip = chips(&layout, area).get(at).copied();
        let item = |name: &str, change: ChipMove| MenuItem::Action {
            name: name.to_owned().into(),
            action: Box::new(MovePivotField { area, at, change }),
            os_action: None,
            checked: false,
            disabled: !fields::can_move(&layout, area, at, change),
        };
        let mut items = vec![
            item("Move Up", ChipMove::Up),
            item("Move Down", ChipMove::Down),
            item("Move to Beginning", ChipMove::Beginning),
            item("Move to End", ChipMove::End),
            MenuItem::separator(),
        ];
        for to in [
            FieldArea::Filters,
            FieldArea::Rows,
            FieldArea::Columns,
            FieldArea::Values,
        ] {
            items.push(item(to.move_label(), ChipMove::To(to)));
        }
        items.push(MenuItem::separator());
        items.push(item("Remove Field", ChipMove::Remove));
        items.push(MenuItem::separator());
        items.push(MenuItem::Action {
            name: if matches!(chip, Some(FieldChip::Value(_))) {
                "Value Field Settings\u{2026}"
            } else {
                "Field Settings\u{2026}"
            }
            .into(),
            action: Box::new(PivotAreaFieldSettings { area, at }),
            os_action: None,
            checked: false,
            // The values together have no settings, and a field of a
            // layout held back is not the table's yet.
            disabled: held || matches!(chip, Some(FieldChip::Values) | None),
        });
        items
    }

    /// Opens the menu of the `at`th field of `area` under it.
    fn open_chip_menu(
        &mut self,
        area: FieldArea,
        at: usize,
        by_keys: bool,
        cx: &mut Context<Self>,
    ) {
        if self.menu_from(CHIP_MENU) && self.pivots.pane.menu_of == Some((area, at)) {
            self.close_menu(cx);
            return;
        }
        let items = self.chip_menu(area, at);
        let under = self.pane_anchor(Anchor::Chip(area, at));
        self.open_menu_from(CHIP_MENU, items, under, cx);
        self.pivots.pane.menu_of = Some((area, at));
        self.pivots.pane.by_keys = by_keys;
        if by_keys {
            self.show_menu_cues();
        }
    }

    /// The bottom left corner of what was drawn for `anchor`.
    fn pane_anchor(&self, anchor: Anchor) -> Point<Pixels> {
        self.pivots
            .pane
            .anchors
            .borrow()
            .get(&anchor)
            .map(|b| point(b.origin.x, b.origin.y + b.size.height))
            .unwrap_or_default()
    }

    /// The Tools menu: how the pane lays its sections out and how the
    /// list is ordered. Expand All, Collapse All and Group Related
    /// Tables are for fields of a data model, which zcel has none of.
    fn tools_menu(&self) -> Vec<MenuItem> {
        let pane = &self.pivots.pane;
        let mut items: Vec<MenuItem> = PaneLayout::ALL
            .into_iter()
            .map(|layout| MenuItem::Action {
                name: layout.label().into(),
                action: Box::new(PivotPaneLayout { layout }),
                os_action: None,
                checked: pane.layout == layout,
                disabled: false,
            })
            .collect();
        let greyed = |name: &'static str| MenuItem::Action {
            name: name.into(),
            action: Box::new(SortPivotFieldsBySource),
            os_action: None,
            checked: false,
            disabled: true,
        };
        items.extend([
            MenuItem::separator(),
            greyed("Expand All"),
            greyed("Collapse All"),
            MenuItem::separator(),
            MenuItem::Action {
                name: "Sort A to Z".into(),
                action: Box::new(SortPivotFieldsAZ),
                os_action: None,
                checked: pane.sort_az,
                disabled: false,
            },
            MenuItem::Action {
                name: "Sort in Data Source Order".into(),
                action: Box::new(SortPivotFieldsBySource),
                os_action: None,
                checked: !pane.sort_az,
                disabled: false,
            },
            MenuItem::separator(),
            greyed("Group Related Tables"),
        ]);
        items
    }

    fn open_tools_menu(&mut self, by_keys: bool, cx: &mut Context<Self>) {
        if self.menu_from(TOOLS_MENU) {
            self.close_menu(cx);
            return;
        }
        let items = self.tools_menu();
        let under = self.pane_anchor(Anchor::Tools);
        self.open_menu_from(TOOLS_MENU, items, under, cx);
        self.pivots.pane.by_keys = by_keys;
        if by_keys {
            self.show_menu_cues();
        }
    }

    /// The Tools button: a gear and a chevron, which opens the menu.
    fn tools_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = ElementId::from("pivot-fields-tools");
        let open = self.menu_from(TOOLS_MENU);
        let press: Press = Rc::new(|this, _, cx| this.open_tools_menu(true, cx));
        let (focused, stop) = dialog::stop(&id, Kind::Button, false, press.clone());
        let el = Access::new(Role::Button, "Tools")
            .popup(HasPopup::Menu)
            .expanded(open)
            .current(focused)
            .apply(div().id(id));
        let el = on_expand(dialog::focusable(el, &stop, cx), open, cx, press);
        controls::button(el, Button::Standard, focused, false)
            .relative()
            .w(px(TOOLS_W))
            .h(px(TOOLS_H))
            .min_w_0()
            .px_0()
            .gap_1()
            .child(icon("settings", tokens::ICON, colors::fg2()))
            .child(controls::glyph(Glyph::ChevronDown, 8.))
            .child(anchored(&self.pivots.pane.anchors, Anchor::Tools))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.open_tools_menu(false, cx);
            }))
    }

    /// The search box: what is typed narrows the list to the fields whose
    /// names hold it.
    fn fields_search(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let pane = &self.pivots.pane;
        let current = pane.searching && !self.dialog_keys.on_control();
        let text = pane.search.text().to_owned();
        let field = self
            .dialog_field(
                TextTarget::PivotSearch,
                "Type field name to search for",
                &text,
                current,
                false,
                window,
                cx,
                |this, window, cx| {
                    let focus = this.pivots.pane.focus.clone();
                    window.focus(&focus, cx);
                    this.pivots.pane.searching = true;
                    cx.notify();
                },
            )
            .h(px(SEARCH_H))
            .w_full()
            .pr(px(22.));
        let active = current && pane.focus.is_focused(window);
        div()
            .relative()
            .mt(px(SEARCH_TOP))
            .flex_none()
            .child(field)
            .children((text.is_empty() && !active).then(|| {
                div()
                    .absolute()
                    .left(px(7.))
                    .top_0()
                    .h(px(SEARCH_H))
                    .flex()
                    .items_center()
                    .text_color(colors::fg3())
                    .child("Search")
            }))
            .child(
                div()
                    .absolute()
                    .right(px(4.))
                    .top_0()
                    .h(px(SEARCH_H))
                    .flex()
                    .items_center()
                    .child(icon("search", tokens::ICON, colors::fg2())),
            )
    }

    /// The list of fields: each a check box, ticked while the field is on
    /// the table, its name bold then as Excel shows it. The list is one
    /// stop of Tab; Up and Down move in it and Space ticks.
    fn fields_list(&self, layout: &PivotTable, cx: &mut Context<Self>) -> Stateful<Div> {
        let pane = &self.pivots.pane;
        let shown = listed(layout, pane.search.text(), pane.sort_az);
        let selected = if shown.contains(&pane.row) {
            Some(pane.row)
        } else {
            shown.first().copied()
        };
        let count = shown.len();
        dialog::new_set();
        let rows: Vec<Stateful<Div>> = shown
            .into_iter()
            .enumerate()
            .map(|(n, field)| {
                let name: SharedString = layout.fields[field].shown_name().to_owned().into();
                let on = fields::ticked(layout, field);
                let id = ElementId::from(("pivot-field", field));
                let select: Press = Rc::new(move |this, _, cx| {
                    this.pivots.pane.row = field;
                    cx.notify();
                });
                let toggle: Press = Rc::new(move |this, _, cx| {
                    this.toggle_listed_field(field, cx);
                });
                let kind = Kind::Row {
                    selected: selected == Some(field),
                    list: 0,
                };
                let (focused, stop) = dialog::stop(&id, kind, false, select);
                let el = Access::new(Role::CheckBox, name.clone())
                    .toggled(on)
                    .place(n, count)
                    .current(focused)
                    .apply(div().id(id));
                let el = on_press(dialog::focusable(el, &stop, cx), cx, toggle.clone());
                let ghost = name.clone();
                dialog::revealed(controls::focus_ring(el, focused), focused)
                    .h(px(FIELD_ROW))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .px(px(4.))
                    .hover(|d| d.bg(colors::bg1_hover()))
                    .child(controls::check_mark(on, false))
                    .child(
                        div()
                            .truncate()
                            .when(on, |d| d.type_body_strong())
                            .child(name),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        toggle(this, window, cx);
                    }))
                    .on_drag(Dragged::Field(field), move |_, _, _, cx| {
                        let name = ghost.clone();
                        cx.new(|_| Ghost { name })
                    })
            })
            .collect();
        Access::new(Role::Group, "Fields")
            .apply(div().id("pivot-fields-list"))
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&pane.list_scroll)
            .flex()
            .flex_col()
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .p(px(1.))
            .children(rows)
    }

    /// The `at`th field of `area`: a button named by the field that opens
    /// its menu, and is dragged to another place.
    fn field_chip(
        &self,
        layout: &PivotTable,
        area: FieldArea,
        at: usize,
        chip: FieldChip,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name: SharedString = match chip {
            // Excel writes the values with a sigma before them.
            FieldChip::Values => "\u{03a3} Values".into(),
            _ => chip_name(layout, chip).into(),
        };
        let area_at = FieldArea::ALL.iter().position(|a| *a == area).unwrap_or(0);
        let id = ElementId::from(("pivot-chip", area_at * 10_000 + at));
        let open = self.menu_from(CHIP_MENU) && self.pivots.pane.menu_of == Some((area, at));
        let press: Press = Rc::new(move |this, _, cx| this.open_chip_menu(area, at, true, cx));
        let (focused, stop) = dialog::stop(&id, Kind::Button, false, press.clone());
        let el = Access::new(Role::Button, name.clone())
            .popup(HasPopup::Menu)
            .expanded(open)
            .description(self.area_name(area))
            .current(focused)
            .apply(div().id(id));
        let el = on_expand(dialog::focusable(el, &stop, cx), open, cx, press);
        let ghost = name.clone();
        chip_box(dialog::revealed(controls::focus_ring(el, focused), focused))
            .relative()
            .justify_between()
            .gap_1()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(div().min_w_0().truncate().child(name))
            .child(controls::glyph(Glyph::ChevronDown, 8.))
            .child(anchored(&self.pivots.pane.anchors, Anchor::Chip(area, at)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.open_chip_menu(area, at, false, cx);
            }))
            .on_drag(Dragged::Chip(area, at), move |_, _, _, cx| {
                let name = ghost.clone();
                cx.new(|_| Ghost { name })
            })
            // What is dropped on a field goes before it.
            .drag_over::<Dragged>(|style, _, _, _| {
                style.border_color(colors::stroke_focus()).border_t_2()
            })
            .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                this.drop_field(*dragged, area, at, cx);
            }))
    }

    /// One of the four areas: its heading, and the box of its fields,
    /// where what is dropped under them goes last.
    fn field_area(&self, layout: &PivotTable, area: FieldArea, cx: &mut Context<Self>) -> Div {
        let all = chips(layout, area);
        let count = all.len();
        let children: Vec<Stateful<Div>> = all
            .into_iter()
            .enumerate()
            .map(|(at, chip)| self.field_chip(layout, area, at, chip, cx))
            .collect();
        let area_at = FieldArea::ALL.iter().position(|a| *a == area).unwrap_or(0);
        let list = Access::new(Role::Group, self.area_name(area))
            .apply(div().id(("pivot-area", area_at)))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(CHIP_GAP))
            .p(px(1.))
            .bg(colors::bg1())
            .border_1()
            .border_color(colors::stroke1())
            .children(children)
            .drag_over::<Dragged>(|style, _, _, _| style.border_color(colors::stroke_focus()))
            .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| {
                this.drop_field(*dragged, area, count, cx);
            }));
        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(HEADING_H))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(5.))
                    .pl(px(2.))
                    .child(icon(area_icon(area), tokens::ICON, colors::fg2()))
                    .child(self.area_name(area)),
            )
            .child(list)
    }

    /// Defer Layout Update and Update, under the areas.
    fn defer_row(&self, cx: &mut Context<Self>) -> Div {
        let pane = &self.pivots.pane;
        let defer = dialog::checkbox("&Defer Layout Update", pane.defer, cx, |this, _, cx| {
            this.toggle_defer_layout(cx);
        });
        let update = if pane.defer {
            dialog::button("&Update", cx, |this, _, cx| this.update_fields(cx))
        } else {
            dialog::disabled_button("&Update")
        };
        div()
            .mt(px(DEFER_TOP))
            .mb(px(FOOT))
            .h(px(DEFER_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(defer)
            .child(update)
    }

    /// The pane, for the dock.
    pub(super) fn render_fields_pane(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focus = self.pivots.pane.focus.clone();
        let tools_id = ElementId::from("pivot-fields-tools");
        let Some((_, layout)) = self.fields_layout() else {
            // No table at the active cell: the pane is about to close.
            return self.task_pane(PaneId::PivotFields, &focus, None, window, cx);
        };
        let shape = self.pivots.pane.layout;
        self.pivots.pane.anchors.borrow_mut().clear();
        // Made in the order Tab takes them: Tools, the search box, the
        // list, the areas, Defer Layout Update and Update.
        let top = div()
            .mt(px(TOOLS_TOP))
            .h(px(TOOLS_H))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .child(div().truncate().child(if shape.shows_fields() {
                "Choose fields to add to report:"
            } else {
                "Drag fields between areas below:"
            }))
            .child(self.tools_button(cx));
        let fields_section = shape.shows_fields().then(|| {
            let search = self.fields_search(window, cx);
            let mut list = self.fields_list(&layout, cx).mt(px(LIST_TOP));
            // Stacked, the list is two area boxes high and a little more;
            // otherwise it takes the room there is.
            list.style().flex_grow = Some(2.);
            list.style().flex_shrink = Some(1.);
            list.style().flex_basis = Some(
                px(if shape == PaneLayout::Stacked {
                    LIST_OVER
                } else {
                    0.
                })
                .into(),
            );
            (search, list)
        });
        let areas_section = shape.shows_areas().then(|| {
            let area = |this: &Self, area: FieldArea, cx: &mut Context<Self>| {
                this.field_area(&layout, area, cx)
            };
            let row = |a: Div, b: Div| {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(AREA_GAP))
                    .child(a)
                    .child(b)
            };
            if matches!(shape, PaneLayout::Stacked | PaneLayout::AreasTwoByTwo) {
                let first = row(
                    area(self, FieldArea::Filters, cx),
                    area(self, FieldArea::Columns, cx),
                );
                let second = row(
                    area(self, FieldArea::Rows, cx),
                    area(self, FieldArea::Values, cx),
                )
                .mt(px(AREA_ROW_GAP));
                vec![first, second]
            } else {
                FieldArea::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(n, a)| area(self, a, cx).when(n > 0, |d| d.mt(px(AREA_ROW_GAP))))
                    .collect()
            }
        });
        let areas_label = (shape.shows_fields() && shape.shows_areas()).then(|| {
            div()
                .mt(px(AREAS_TOP))
                .h(px(AREAS_LABEL))
                .flex_none()
                .pl(px(2.))
                .truncate()
                .child("Drag fields between areas below:")
        });
        let defer = self.defer_row(cx);
        let column = |children: Vec<gpui::AnyElement>| {
            div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .children(children)
        };
        let mut body = div()
            .id("pivot-fields-body")
            .flex_1()
            .min_h_0()
            .px(px(INSET))
            .flex()
            .flex_col()
            .child(top);
        let (search, list) = fields_section.unzip();
        let areas: Vec<gpui::AnyElement> = areas_section
            .unwrap_or_default()
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect();
        if shape == PaneLayout::SideBySide {
            // The fields at the left, the four areas down the right.
            let left = column(
                search
                    .map(IntoElement::into_any_element)
                    .into_iter()
                    .chain(list.map(IntoElement::into_any_element))
                    .collect(),
            );
            body = body.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(AREA_GAP))
                    .child(left)
                    .child(column(areas).mt(px(SEARCH_TOP))),
            );
        } else {
            body = body
                .children(search)
                .children(list)
                .children(areas_label)
                .children(areas);
        }
        let body = body.child(defer);
        let pane = self
            .task_pane(PaneId::PivotFields, &focus, Some(tools_id), window, cx)
            .key_context("PivotFieldsPane")
            .child(body)
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if this.dialog_keys.on_control() {
                    this.dialog_space(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| {
                // Escape empties the search box before it leaves the
                // pane.
                let pane = &mut this.pivots.pane;
                if pane.searching
                    && !this.dialog_keys.on_control()
                    && !pane.search.text().is_empty()
                {
                    pane.search = TextBuffer::default();
                    cx.notify();
                } else {
                    this.pivots.pane.left();
                    this.leave_task_pane(window, cx);
                }
            }))
            // Space ticks the field the list's selection is on: a row of
            // a list is not pressed by the keys the controls share, which
            // take the key first.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let keystroke = &event.keystroke;
                if keystroke.key != "space" || keystroke.modifiers.modified() {
                    return;
                }
                if this.dialog_keys.on_control()
                    && matches!(this.focused_stop_kind(), Some(Kind::Row { .. }))
                {
                    cx.stop_propagation();
                    let field = this.pivots.pane.row;
                    this.toggle_listed_field(field, cx);
                }
            }))
            // Dropped on the pane outside the areas, a field of an area
            // leaves the table.
            .on_drop(cx.listener(|this, dragged: &Dragged, _, cx| {
                this.drop_field_off(*dragged, cx);
            }));
        self.text_keys(pane, TextTarget::PivotSearch, cx)
    }
}

#[cfg(test)]
mod tests;
