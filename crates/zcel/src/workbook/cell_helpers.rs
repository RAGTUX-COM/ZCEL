//! The small helpers at the cells: the button that comes up after a paste,
//! a drag of the fill handle or an insertion, whose menu does it another
//! way (`state/helpers.rs`); the menus a drag with the right button ends
//! in; the line cells dragged with Shift go in at; and what the cells'
//! menu does by the active cell. The menus are Excel's, read with
//! `tools/oracle/windows/cell-helpers.ps1`, but for Paste Options, which
//! needs the clipboard to be read.

use gpui::accesskit::{HasPopup, Role};
use gpui::{
    Action, Context, Div, Menu, MenuItem, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    Window, actions, div, prelude::*, px,
};
use zcel_core::fill::FillKind;
use zcel_core::{Axis, CellRange, CellRef};

use super::a11y_shell::{Access, Press, on_expand};
use super::document::Notice;
use super::ribbon_actions::missing_item;
use super::{Drag, Workbook, colors, sheet_look, sort};
use crate::ribbon::letters::{
    AUTOFILL_OPTIONS, DROP_MENU, FILL_MENU, INSERT_OPTIONS, PASTE_OPTIONS,
};
use crate::state::{
    CellTrait, Choice, Done, DropAs, FillChoice, FillHow, FilterKind, GridState, InsertLook,
    PasteChoice, fills_down,
};

actions!(zcel, [PasteOptionsMenu, PickFromList]);

/// Does what was done last another way.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct ChooseInstead {
    pub choice: Choice,
}

/// Fills to where the handle was dragged with the right button.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FillTo {
    pub target: CellRange,
    pub choice: FillChoice,
}

/// Opens the Series dialog on the cells dragged over.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SeriesTo {
    pub target: CellRange,
}

/// Drops the selection where it was dragged with the right button.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct DropCells {
    pub to: CellRef,
    pub how: DropAs,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct FilterByCell {
    pub by: CellTrait,
}

#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = zcel, no_json)]
pub struct SortLikeCell {
    pub by: CellTrait,
}

/// The button at 100 %, and its room off the cells' corner, past the fill
/// handle.
const BUTTON: f32 = 20.;
const BUTTON_GAP: f32 = 5.;
/// How thick the line is cells dragged with Shift go in at.
const LINE: f32 = 3.;

/// Where the cells dragged by their edge would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// On the cells there.
    On,
    /// Between them, the first of them at this cell, pushed along this
    /// axis.
    Between(CellRef, Axis),
    /// Between some of their own, which changes nothing.
    Nowhere,
}

/// What the window keeps for these.
#[derive(Debug, Clone, Copy)]
pub(super) struct HelpersUi {
    /// The buttons Options leaves on: Paste Options and AutoFill Options,
    /// and Insert Options.
    pub(super) paste: bool,
    pub(super) insert: bool,
    /// It is the right button that drags.
    pub(super) right_drag: bool,
    /// The mouse was used with Ctrl held, whose release then opens nothing.
    ctrl_used: bool,
}

impl HelpersUi {
    pub(super) fn new() -> Self {
        let (paste, insert) = super::settings::helper_buttons();
        Self {
            paste,
            insert,
            right_drag: false,
            ctrl_used: false,
        }
    }

    /// The button that has to be held for a drag to go on.
    pub(super) fn held(&self) -> MouseButton {
        match self.right_drag {
            true => MouseButton::Right,
            false => MouseButton::Left,
        }
    }

    /// Ctrl was pressed, or something else was done with it held.
    pub(super) fn ctrl(&mut self, used: bool) {
        self.ctrl_used = used;
    }
}

/// A choice of a menu, marked when it is the one in force.
fn choice(name: &str, choice: Choice, chosen: Option<Choice>) -> MenuItem {
    let mark = if chosen == Some(choice) {
        "\u{2713} "
    } else {
        ""
    };
    let name = SharedString::from(format!("{mark}{name}"));
    MenuItem::action(name, ChooseInstead { choice })
}

fn paste_items(clip: &crate::state::Clip, chosen: Option<Choice>) -> Vec<MenuItem> {
    let item = |name, paste| choice(name, Choice::Paste(paste), chosen);
    let mut items = vec![
        missing_item("Paste"),
        item("Paste", PasteChoice::All),
        item("Formulas", PasteChoice::Formulas),
        item(
            "Formulas & Number Formatting",
            PasteChoice::FormulasAndNumbers,
        ),
        item("Keep Source Formatting", PasteChoice::KeepSource),
        item("No Borders", PasteChoice::NoBorders),
        item("Keep Source Column Widths", PasteChoice::ColumnWidths),
        item("Transpose", PasteChoice::Transpose),
    ];
    if clip.has_conditional() {
        items.push(item(
            "Merge Conditional Formatting",
            PasteChoice::MergeConditional,
        ));
    }
    let pictured = clip.pictured().is_some();
    items.extend([
        missing_item("Paste Values"),
        item("Values", PasteChoice::Values),
        item("Values & Number Formatting", PasteChoice::ValuesAndNumbers),
        item("Values & Source Formatting", PasteChoice::ValuesAndSource),
        missing_item("Other Paste Options"),
        item("Formatting", PasteChoice::Formatting),
        item("Paste Link", PasteChoice::Link).disabled(!clip.links()),
        item("Picture", PasteChoice::Picture).disabled(!pictured),
        item("Linked Picture", PasteChoice::LinkedPicture).disabled(!pictured),
    ]);
    items
}

/// The choices of a fill from `source` to `target`, in Excel's order, each
/// with whether it makes a difference.
fn fill_choices(
    state: &GridState,
    source: CellRange,
    target: CellRange,
) -> Vec<(&'static str, FillChoice, bool)> {
    let offers = state.fill_offers(source, fills_down(source, target));
    let of = |kind| FillChoice::As(FillHow::of(kind));
    vec![
        ("Copy Cells", of(FillKind::Copy), true),
        ("Fill Series", of(FillKind::Series), offers.series),
        (
            "Fill Formatting Only",
            FillChoice::As(FillHow::FORMATS),
            true,
        ),
        (
            "Fill Without Formatting",
            FillChoice::As(FillHow::CONTENTS),
            true,
        ),
        ("Fill Days", of(FillKind::Days), offers.days),
        ("Fill Weekdays", of(FillKind::Weekdays), offers.days),
        ("Fill Months", of(FillKind::Months), offers.months),
        ("Fill Years", of(FillKind::Years), offers.years),
        ("Linear Trend", of(FillKind::Linear), offers.linear),
        ("Growth Trend", of(FillKind::Growth), offers.growth),
        (
            "Flash Fill",
            FillChoice::Flash,
            GridState::may_flash_fill(source, target),
        ),
    ]
}

impl Workbook {
    pub(super) fn on_helper_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &PasteOptionsMenu, window, cx| {
            // To a screen reader Ctrl is a key of its own: it stops the
            // speech. The button has Alt+Shift+F10 too.
            let used = std::mem::take(&mut this.helpers.ctrl_used) || window.is_a11y_active();
            let paste = this
                .helper_offered()
                .is_some_and(|(owner, _)| owner == PASTE_OPTIONS);
            if !used && paste && !this.menu_open() {
                this.helper_menu_by_key(cx);
            }
        }))
        .on_action(cx.listener(|this, to: &ChooseInstead, _, cx| {
            let choice = to.choice;
            match choice {
                Choice::Paste(paste @ (PasteChoice::Picture | PasteChoice::LinkedPicture)) => {
                    this.picture_instead(choice, paste == PasteChoice::LinkedPicture, cx);
                }
                _ => this.refusable_in_a_moment(cx, |s| s.choose_instead(choice)),
            }
        }))
        .on_action(cx.listener(|this, to: &FillTo, _, cx| {
            let (target, choice) = (to.target, to.choice);
            this.refusable_in_a_moment(cx, |s| s.fill_offering(target, choice));
        }))
        .on_action(cx.listener(|this, to: &SeriesTo, window, cx| {
            let target = to.target;
            this.update(cx, |s| {
                s.select(target.start, false);
                s.select(target.end, true);
            });
            window.dispatch_action(Box::new(super::series_dialog::FillSeries), cx);
        }))
        .on_action(cx.listener(|this, drop: &DropCells, _, cx| {
            let (to, how) = (drop.to, drop.how);
            match how {
                DropAs::Move => this.drop_selection(to, false, cx),
                DropAs::Copy => this.drop_selection(to, true, cx),
                _ => this.refusable_in_a_moment(cx, |s| s.drop_as(to, how)),
            }
        }))
        .on_action(cx.listener(|this, filter: &FilterByCell, _, cx| {
            let by = filter.by;
            this.refusable(cx, |s| s.filter_by_cell(by));
        }))
        .on_action(cx.listener(|this, sort: &SortLikeCell, _, cx| {
            let by = sort.by;
            this.refusable(cx, |s| s.sort_like_cell(by));
        }))
        .on_action(cx.listener(|this, _: &PickFromList, window, cx| {
            this.open_column_list(window, cx);
        }))
    }

    /// The menu of the button there is, and the cells it is at; `None`
    /// when there is none.
    fn helper_offered(&self) -> Option<(&'static str, CellRange)> {
        if self.is_modal() {
            return None;
        }
        let offer = self.state.offer()?;
        let (owner, on) = match offer.done {
            Done::Paste(_) => (PASTE_OPTIONS, self.helpers.paste),
            Done::Fill { .. } => (AUTOFILL_OPTIONS, self.helpers.paste),
            Done::Insert { .. } => (INSERT_OPTIONS, self.helpers.insert),
        };
        on.then_some((owner, offer.range))
    }

    fn open_helper_menu(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((owner, _)) = self.helper_offered() else {
            return;
        };
        let Some(offer) = self.state.offer() else {
            return;
        };
        let chosen = offer.chosen;
        let items = match &offer.done {
            Done::Paste(clip) => paste_items(clip, chosen),
            Done::Fill { source, target } => fill_choices(&self.state, *source, *target)
                .into_iter()
                .filter(|(_, fill, offered)| {
                    let trend = [FillKind::Linear, FillKind::Growth]
                        .map(|kind| FillChoice::As(FillHow::of(kind)));
                    *offered && !trend.contains(fill)
                })
                .map(|(name, fill, _)| choice(name, Choice::Fill(fill), chosen))
                .collect(),
            Done::Insert { axis, .. } => {
                let (before, after) = match axis {
                    Axis::Rows => ("Format Same As Above", "Format Same As Below"),
                    Axis::Cols => ("Format Same As Left", "Format Same As Right"),
                };
                let item = |name, look| choice(name, Choice::Insert(look), chosen);
                vec![
                    item(before, InsertLook::Before),
                    item(after, InsertLook::After),
                    item("Clear Formatting", InsertLook::Plain),
                ]
            }
        };
        self.open_menu_from(owner, items, position, cx);
    }

    /// Opens the menu under the button, its first choice lit. Returns
    /// whether there was one to open.
    pub(super) fn helper_menu_by_key(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((_, range)) = self.helper_offered() else {
            return false;
        };
        let view = self.state.pane_bounds(self.state.active_pane());
        let Some((left, top, side)) = self.helper_place(range, (view.width, view.height)) else {
            return false;
        };
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        let at = gpui::point(
            px(dx + self.grid_left() + header_w + left),
            px(dy + self.grid_top() + header_h + top + side),
        );
        self.open_helper_menu(at, cx);
        self.show_menu_cues();
        true
    }

    /// Where the button goes in a cell area `w` by `h`, and how large it
    /// is: past the far corner of `range`, or as near as is on screen.
    /// Whole rows and columns have no such corner; there it is at the
    /// active cell's.
    fn helper_place(&self, range: CellRange, (w, h): (f32, f32)) -> Option<(f32, f32, f32)> {
        let side = BUTTON * self.state.zoom();
        let (origin, frozen, active) = (
            self.state.origin(),
            self.state.frozen(),
            self.state.active(),
        );
        let mut corner = range.end;
        if range.is_whole_rows() {
            corner.col = active.col;
        }
        if range.is_whole_columns() {
            corner.row = active.row;
        }
        let scrolled_off = (corner.row >= frozen.rows && corner.row < origin.row)
            || (corner.col >= frozen.cols && corner.col < origin.col);
        let start = (
            self.state.col_near_edge(range.start.col),
            self.row_y(range.start.row),
        );
        let rtl = self.state.right_to_left();
        let past = start.1 >= h || if rtl { start.0 <= 0. } else { start.0 >= w };
        if scrolled_off || past {
            return None;
        }
        let x = self.state.col_far_edge(corner.col);
        let left = match rtl {
            true => (x - side - BUTTON_GAP).max(0.),
            false => (x + BUTTON_GAP).min(w - side),
        };
        let bottom = self.row_y(corner.row) + self.state.shown_row_height(corner.row);
        let top = (bottom + BUTTON_GAP).min(h - side);
        (left >= 0. && top >= 0.).then_some((left, top, side))
    }

    /// The button beside the cells last pasted, filled or inserted.
    pub(super) fn helper_button(&self, area: (f32, f32), cx: &mut Context<Self>) -> Option<Div> {
        let (owner, range) = self.helper_offered()?;
        let (left, top, side) = self.helper_place(range, area)?;
        let (name, icon) = match owner {
            PASTE_OPTIONS => ("Paste Options", "clipboard_paste"),
            AUTOFILL_OPTIONS => ("AutoFill Options", "flash"),
            _ => ("Insert Options", "layout_row_two"),
        };
        let open = self.menu_of(owner);
        let button = Access::new(Role::Button, name)
            .popup(HasPopup::Menu)
            .expanded(open)
            .apply(div().id("helper-button"))
            .cursor_pointer()
            .child(sheet_look::helper_button(icon, side));
        let press: Press = std::rc::Rc::new(|this, _, cx| {
            this.helper_menu_by_key(cx);
        });
        let button = on_expand(button, open, cx, press).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_helper_menu(event.position, cx);
            }),
        );
        Some(
            div()
                .absolute()
                .left(px(left))
                .top(px(top))
                .occlude()
                .child(button),
        )
    }

    /// Paste Options > Picture and Linked Picture: a picture of the cells
    /// copied in place of the paste.
    fn picture_instead(&mut self, choice: Choice, linked: bool, cx: &mut Context<Self>) {
        let source = match self.state.offer().map(|offer| &offer.done) {
            Some(Done::Paste(clip)) if self.state.has_source(clip) => clip.pictured(),
            _ => None,
        };
        let Some((sheet, range)) = source else {
            return;
        };
        let mut back = None;
        self.update(cx, |s| back = s.take_back());
        let Some(back) = back else {
            return;
        };
        let steps = self.state.steps_made();
        match linked {
            true => self.paste_linked_picture_of(sheet, range, cx),
            false => self.paste_picture_of(sheet, range, cx),
        }
        let went = self.state.steps_made() != steps;
        let notice = self.notice.take();
        self.apply(cx, |s| s.done_instead(back, choice, went));
        self.notice = self.notice.take().or(notice);
    }

    // ---- Drags ---------------------------------------------------------------

    /// Where cells dragged by their edge go with the pointer on `cell` at
    /// `position` and Shift held: in at the gridline nearest to it.
    pub(super) fn place_between(
        &self,
        cell: CellRef,
        position: Point<Pixels>,
        grab: (u32, u32),
        copy: bool,
    ) -> Place {
        let source = self.state.selection();
        let (dx, dy) = self.pane_shift();
        let (header_w, header_h) = self.header_size();
        let x = f32::from(position.x) - dx - self.grid_left() - header_w;
        let y = f32::from(position.y) - dy - self.grid_top() - header_h;
        let top = self.row_y(cell.row);
        let bottom = top + self.state.row_height(cell.row);
        let near = (x - self.state.col_near_edge(cell.col)).abs();
        let far = (x - self.state.col_far_edge(cell.col)).abs();
        let (above, below) = ((y - top).abs(), (y - bottom).abs());
        let axis = match (source.is_whole_rows(), source.is_whole_columns()) {
            (true, false) => Axis::Rows,
            (false, true) => Axis::Cols,
            _ if above.min(below) <= near.min(far) => Axis::Rows,
            _ => Axis::Cols,
        };
        let to = match axis {
            Axis::Rows => CellRef::new(
                cell.row + u32::from(below < above),
                cell.col.saturating_sub(grab.1),
            ),
            Axis::Cols => CellRef::new(
                cell.row.saturating_sub(grab.0),
                cell.col + u32::from(far < near),
            ),
        };
        match self.state.insertion_at(to, axis, copy) {
            Some(landing) => Place::Between(landing.start, axis),
            None => Place::Nowhere,
        }
    }

    /// The line the cells dragged would go in at.
    pub(super) fn insertion_line(&self) -> Option<Div> {
        let Drag::Move {
            place: Place::Between(to, axis),
            copy,
            ..
        } = self.drag
        else {
            return None;
        };
        let landing = self.state.insertion_at(to, axis, copy)?;
        let (left, width) = self.state.cols_left(landing.start.col, landing.end.col);
        let top = self.row_y(landing.start.row);
        let height = self.row_y(landing.end.row) + self.state.row_height(landing.end.row) - top;
        let line = div().absolute().bg(colors::grid_selection());
        Some(match axis {
            Axis::Rows => line
                .left(px(left))
                .top(px(top - LINE / 2.))
                .w(px(width))
                .h(px(LINE)),
            Axis::Cols => line
                .left(px(self.state.col_near_edge(landing.start.col) - LINE / 2.))
                .top(px(top))
                .w(px(LINE))
                .h(px(height)),
        })
    }

    /// Whether a press of the right button at `position` picks the
    /// selection up by its edge.
    pub(super) fn begin_right_drag(
        &mut self,
        cell: CellRef,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.is_modal()
            || self.state.editor().is_some()
            || self.drawing_at(event.position).is_some()
            || !self.state.selection().contains(cell)
            || !self.on_selection_edge(event.position)
        {
            return false;
        }
        let s = self.state.selection();
        self.helpers.right_drag = true;
        self.drag = Drag::Move {
            grab: (cell.row - s.start.row, cell.col - s.start.col),
            target: s,
            copy: false,
            place: Place::On,
            pressed: None,
        };
        cx.notify();
        true
    }

    /// The right button let go: the menu of what was dragged, or where
    /// nothing was, the cells' own.
    pub(super) fn end_right_drag(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !std::mem::take(&mut self.helpers.right_drag) {
            return;
        }
        self.scroll_repeat = None;
        let source = self.state.selection();
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Fill { target, .. } if target != source => {
                // Dragged back over the selection there is nothing to choose.
                if target.union(&source) == target {
                    self.open_menu_from(FILL_MENU, self.fill_drop_items(target), position, cx);
                }
            }
            Drag::Move { target, .. } if target != source => {
                self.open_menu_from(DROP_MENU, self.drop_items(target.start), position, cx);
            }
            Drag::Fill { .. } | Drag::Move { .. } => {
                let event = MouseDownEvent {
                    button: MouseButton::Right,
                    position,
                    modifiers: gpui::Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                };
                self.cell_context_menu(source.start, &event, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn fill_drop_items(&self, target: CellRange) -> Vec<MenuItem> {
        let mut items = Vec::new();
        for (name, choice, offered) in fill_choices(&self.state, self.state.selection(), target) {
            if matches!(name, "Fill Days" | "Linear Trend") {
                items.push(MenuItem::separator());
            }
            items.push(MenuItem::action(name, FillTo { target, choice }).disabled(!offered));
        }
        items.push(MenuItem::action("Series\u{2026}", SeriesTo { target }));
        items
    }

    fn drop_items(&self, to: CellRef) -> Vec<MenuItem> {
        let item = |name: &'static str, how| MenuItem::action(name, DropCells { to, how });
        let put = |name: &'static str, axis, copy| {
            let possible = self.state.insertion_at(to, axis, copy).is_some();
            item(name, DropAs::Insert { axis, copy }).disabled(!possible)
        };
        vec![
            item("Move Here", DropAs::Move),
            item("Copy Here", DropAs::Copy),
            item("Copy Here as Values Only", DropAs::Values),
            item("Copy Here as Formats Only", DropAs::Formats),
            item("Link Here", DropAs::Link),
            item("Create Hyperlink Here", DropAs::Hyperlink),
            MenuItem::separator(),
            put("Shift Down and Copy", Axis::Rows, true),
            put("Shift Right and Copy", Axis::Cols, true),
            put("Shift Down and Move", Axis::Rows, false),
            put("Shift Right and Move", Axis::Cols, false),
            MenuItem::separator(),
            MenuItem::action("Cancel", super::Cancel),
        ]
    }

    // ---- The cells' menu -----------------------------------------------------

    /// Filter, Sort, Pick From Drop-down List and Define Name.
    pub(super) fn by_cell_items(&self) -> [MenuItem; 4] {
        let s = &self.state;
        let look = s.book.shown_look(s.sheet(), s.active());
        let filter = |name: &'static str, by| MenuItem::action(name, FilterByCell { by });
        let sort = |name: &'static str, by| MenuItem::action(name, SortLikeCell { by });
        let (up, down) = match s.sort_scope(true) {
            Ok(scope) => match s.sort_column_kind(scope.range, s.active().col, scope.header, false)
            {
                FilterKind::Number => ("Sort Smallest to Largest", "Sort Largest to Smallest"),
                FilterKind::Date => ("Sort Oldest to Newest", "Sort Newest to Oldest"),
                FilterKind::Text => ("Sort A to Z", "Sort Z to A"),
            },
            Err(_) => ("Sort A to Z", "Sort Z to A"),
        };
        [
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Filter".into(),
                items: vec![
                    MenuItem::action("Clear Filter", super::advanced_filter::ClearFilter)
                        .disabled(!s.can_clear_filter()),
                    MenuItem::action("Reapply", super::advanced_filter::ReapplyFilter)
                        .disabled(!s.can_reapply_filter()),
                    MenuItem::separator(),
                    filter("Filter by Selected Cell's Value", CellTrait::Value),
                    filter("Filter by Selected Cell's Color", CellTrait::Color),
                    filter("Filter by Selected Cell's Font Color", CellTrait::FontColor),
                    filter("Filter by Selected Cell's Icon", CellTrait::Icon)
                        .disabled(look.icon.is_none()),
                ],
            }),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Sort".into(),
                items: vec![
                    MenuItem::action(up, super::SortAscending),
                    MenuItem::action(down, super::SortDescending),
                    sort("Put Selected Cell Color On Top", CellTrait::Color)
                        .disabled(look.fill.is_none()),
                    sort("Put Selected Font Color On Top", CellTrait::FontColor)
                        .disabled(look.font.is_none()),
                    sort("Put Selected Formatting Icon On Top", CellTrait::Icon)
                        .disabled(look.icon.is_none()),
                    MenuItem::action("Custom Sort\u{2026}", sort::SortDialog),
                ],
            }),
            MenuItem::action("Pick From Drop-down List\u{2026}", PickFromList),
            MenuItem::action("Define Name\u{2026}", super::names::DefineName),
        ]
    }

    fn open_column_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        let choices = self.state.column_choices();
        if choices.is_empty() {
            self.notice = Some(Notice::info(
                "There is no text in the cells above or below to pick from".to_owned(),
            ));
            cx.notify();
            return;
        }
        self.show_list(choices, window, cx);
    }
}

#[cfg(test)]
#[path = "cell_helpers_tests.rs"]
mod tests;
