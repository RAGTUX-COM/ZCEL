//! The workbook window: formula bar, grid and status bar.

use gpui::{
    AnyElement, App, Context, CursorStyle, Div, ExternalPaths, FocusHandle, Focusable, Menu,
    MenuItem, MouseButton, MouseDownEvent, MouseMoveEvent, PromptLevel, ScrollDelta, ScrollEvent,
    SharedString, Stateful, Window, actions, div, prelude::*, px,
};
use std::borrow::Cow;
use std::ops::Range;
use std::path::PathBuf;

use zcel_core::{
    Axis, Book, CellRange, CellRef, CellStyle, CellValue, ColWidth, DateSystem, Direction, HAlign,
    LookPart, MAX_COLS, MAX_ROWS, NumberFormat, RowHeight, format_general,
};

use crate::state::{FillChoice, FillHow, GridState, Picked, Reach, ScrollBar};

/// What a held-down mouse button is doing.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drag {
    None,
    /// Extending the selection (or pointed-at reference) over cells.
    Cells,
    /// Extending a whole-row or whole-column selection over headers.
    Lines,
    /// Dragging the fill handle; `target` is where releasing would fill,
    /// and `copy` (Ctrl held) copies the cells instead of continuing
    /// their series.
    Fill {
        target: CellRange,
        copy: bool,
    },
    /// Dragging the resize handle of the table with id `table`; `target`
    /// is the range releasing would resize it to.
    TableResize {
        table: u32,
        target: CellRange,
    },
    /// Dragging the selection by its edge to move it (or with Alt, copy
    /// it): `grab` is the dragged cell's offset within the selection and
    /// `target` where releasing would drop it.
    Move {
        grab: (u32, u32),
        target: CellRange,
        copy: bool,
        /// Where they go: with Shift between other cells.
        place: cell_helpers::Place,
        /// The cell pressed with Shift, to which the selection reaches
        /// when nothing is dragged.
        pressed: Option<CellRef>,
    },
    /// Dragging a scrollbar's thumb: `bar` as it was when the drag began
    /// (so the thumb keeps still under the pointer while the sheet's extent
    /// changes), in `pane`, `track` where the track starts on screen and
    /// how long it is, and `grab` how far into the thumb the pointer took
    /// hold.
    Scroll {
        axis: Axis,
        pane: zcel_core::PaneId,
        bar: ScrollBar,
        track: (f32, f32),
        grab: f32,
    },
    /// Dragging over a slicer's items, or by its scroll bar.
    Slicer(slicers::SlicerRun),
    SlicerScroll(slicers::SlicerScroll),
    /// Dragging over a timeline's periods, or by its scroll bar.
    Timeline(timelines::TimelineRun),
    TimelineScroll(timelines::TimelineScroll),
    /// Dragging over the text of an entry or a field to select it.
    Text(text_input::Surface),
    /// Dragging a sheet tab; `target` is the tab position it would land
    /// before (the tab count for the end).
    Tab {
        sheet: zcel_core::SheetId,
        target: usize,
    },
    /// Dragging a part of the selected chart, or one of its handles.
    ChartPart(chart_part_drag::PartDrag),
    /// Dragging a drawing, or one of a selected drawing's handles: the
    /// pointer where the drag began, the drawing's place on the sheet
    /// then, and its place now.
    Drawing {
        id: zcel_core::DrawingId,
        handle: Option<crate::state::Handle>,
        grab: (f32, f32),
        from: crate::state::Rect,
        now: crate::state::Rect,
    },
    /// Drawing a new shape, from one place of the sheet to another;
    /// `even` (Shift held) makes it as wide as it is high.
    NewShape {
        shape: zcel_core::shape::gallery::GalleryShape,
        from: (f32, f32),
        to: (f32, f32),
        even: bool,
    },
    /// Dragging the rectangle of Select Objects from one place of the
    /// sheet to another; `add` keeps what is selected.
    Objects {
        from: (f32, f32),
        to: (f32, f32),
        add: bool,
    },
    /// Turning a shape by the handle over it, which was taken hold of
    /// `from` degrees round its middle.
    Turn {
        id: zcel_core::DrawingId,
        from: f64,
    },
    /// Cropping a picture by one of its handles, or moving it under them.
    Crop(crate::state::pictures::CropGrab),
    /// Changing a shape's form by the `index`th of its yellow handles.
    Grip {
        id: zcel_core::DrawingId,
        index: usize,
    },
    /// Selecting in the text of a shape.
    ShapeText,
    /// Holding a form control down.
    Control(form_controls::Held),
    /// Dragging the box of a note that is shown, or one of its handles,
    /// as a drawing is dragged.
    Note {
        cell: CellRef,
        handle: Option<crate::state::Handle>,
        grab: (f32, f32),
        from: crate::state::Rect,
        now: crate::state::Rect,
    },
    /// Dragging a split bar: the one between left and right panes when
    /// `down`, else the one between top and bottom.
    Split {
        down: bool,
    },
    /// Dragging a page break or a side of the print area in Page Break
    /// Preview; `to` is the line it would be let go before, and
    /// `u32::MAX` until the pointer has moved.
    PageBreak {
        grip: crate::state::BreakGrip,
        to: u32,
    },
    /// Dragging a margin on a ruler of Page Layout view; `to` is where
    /// the pointer is along the ruler, in pixels of the cell area.
    Margin {
        grip: crate::state::MarginGrip,
        to: f32,
    },
    /// Dragging the grip between the sheet tabs and the horizontal
    /// scroll bar.
    TabSplit,
    /// Dragging the edge of the task pane docked at the right.
    Dock,
    /// Dragging the zoom slider in the status bar.
    Zoom,
    /// Holding a scroll bar's arrow button down, or its lane: scrolling
    /// `by` lines along `axis` again and again. For the lane, `lane` is
    /// where it starts and how long it is, and where the pointer is in
    /// the window, so paging stops once the thumb reaches the pointer.
    Repeat {
        axis: Axis,
        by: i64,
        lane: Option<(f32, f32, f32)>,
    },
    /// Dragging a column's right edge or a row's bottom edge.
    Resize {
        line: Line,
        /// Where the drag started, along the axis being resized.
        start: f32,
        /// The line's size in pixels when the drag started.
        start_size: f32,
        /// The line's size setting when the drag started, for undo.
        before: SizeBefore,
    },
}

/// A row's or column's size as the book stored it before a drag.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SizeBefore {
    Col(Option<ColWidth>),
    Row(Option<RowHeight>),
}

/// Per-cell drawing decisions made for a whole row.
#[derive(Debug, Clone, Copy, Default)]
struct CellLayout {
    /// This cell's text is longer than the cell and runs over its empty
    /// neighbours; the row draws it instead of the cell.
    spill: Option<Spill>,
    /// Spilled-over text continues past this cell's right edge.
    covered: bool,
}

/// Where a cell's text is drawn when it runs over neighbouring cells.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Spill {
    /// The first column the text may cover.
    from: u32,
    /// The width of the columns it may cover, from `from`, in pixels.
    width: f32,
    /// The width of the text itself, in pixels.
    text_width: f32,
    /// The cells the text is placed in as its alignment says: how far
    /// they start from `from` and how wide they are, in pixels. The cell
    /// itself, or for Center Across Selection the cells it is centred
    /// over.
    home: (f32, f32),
}

/// The columns long text in the columns `home` of a run of columns
/// `widths` wide runs over, as an inclusive range of indexes, given the
/// width it `needs` and which columns are `free` to be covered. Its home
/// is its own column (`at..=at`), or the columns Center Across Selection
/// centres it over. Left-aligned text runs right, right-aligned text
/// runs left, and centred text stays centred on its home and runs both
/// ways by the same amount, so a blocked side clips it there, as in
/// Excel. The range is the home when the text fits or no neighbour is
/// free.
fn spill_span(
    home: (usize, usize),
    widths: &[f32],
    needed: f32,
    align: HAlign,
    free: impl Fn(usize) -> bool,
) -> (usize, usize) {
    let (mut start, mut end) = home;
    let (mut left, mut right) = (0., 0.);
    let short = needed - widths[start..=end].iter().sum::<f32>();
    let (wants_left, wants_right) = match align {
        // (Text with the Fill alignment does not run on at all; see
        // `styling::spills`.)
        HAlign::General | HAlign::Left | HAlign::Justify | HAlign::Fill => (0., short),
        HAlign::Right => (short, 0.),
        HAlign::Center | HAlign::Distributed | HAlign::CenterAcross => (short / 2., short / 2.),
    };
    while left < wants_left && start > 0 && free(start - 1) {
        start -= 1;
        left += widths[start];
    }
    while right < wants_right && end + 1 < widths.len() && free(end + 1) {
        end += 1;
        right += widths[end];
    }
    (start, end)
}

/// The last of the columns a cell at index `at` with the Center Across
/// Selection alignment is centred over: the cell and the cells after it
/// that `follow` (empty ones with the same alignment), as in Excel, where
/// `ab` in the first of three such cells sits in the middle of the three.
fn across_end(at: usize, len: usize, follow: impl Fn(usize) -> bool) -> usize {
    let mut end = at;
    while end + 1 < len && follow(end + 1) {
        end += 1;
    }
    end
}

/// A row or column, as named by its header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Row(u32),
    Column(u32),
}

impl From<Line> for Picked {
    fn from(line: Line) -> Self {
        match line {
            Line::Row(row) => Self::Row(row),
            Line::Column(col) => Self::Column(col),
        }
    }
}

/// How a press with `keys` held picks cells for a dialog's box.
fn pick_reach(keys: &gpui::Modifiers) -> Reach {
    if keys.shift {
        Reach::Extend
    } else if keys.control || keys.platform {
        Reach::Add
    } else {
        Reach::New
    }
}

/// A number as shown in a cell `room` pixels wide. General numbers drop
/// decimal places (then switch to scientific notation) to fit; numbers in
/// any other format that do not fit show as `###`, as in other spreadsheets.
fn fit_number(
    n: f64,
    format: Option<&NumberFormat>,
    system: DateSystem,
    style: &CellStyle,
    room: f32,
    window: &Window,
) -> String {
    let fits = |text: &str| styling::styled_text_width(window, text, style) <= room;
    let text = match format {
        Some(format) => format.format_in(n, system),
        None => format_general(n),
    };
    if fits(&text) {
        return text;
    }
    if format.is_none()
        && let Some(shorter) = shorter_general(n, &text).find(|t| fits(t))
    {
        return shorter;
    }
    let hash = styling::styled_text_width(window, "#", style).max(1.);
    "#".repeat((room / hash).floor().max(1.) as usize)
}

/// The shorter ways to write the General number `n`, shown in full as
/// `text`: with fewer and fewer decimals, then in scientific notation.
/// Below a ten-thousandth it goes to scientific notation at once, as in
/// Excel, rather than lose its digits.
fn shorter_general(n: f64, text: &str) -> impl Iterator<Item = String> + use<> {
    let decimals = match text.split_once('.') {
        Some((_, f)) if n.abs() >= SMALLEST_GENERAL => f.len(),
        _ => 0,
    };
    let places = |d: usize| match d {
        0 => "0".to_owned(),
        _ => format!("0.{}", "0".repeat(d)),
    };
    // By way of a number format, which rounds halves away from zero as
    // Excel does; Rust's own formatting takes them to the even digit.
    let rounded = (0..decimals).rev().map(move |d| {
        let text = NumberFormat::new(places(d)).format(n);
        format_general(text.parse().unwrap_or(n))
    });
    let scientific = (0..=5)
        .rev()
        .map(move |d| NumberFormat::new(format!("{}E+00", places(d))).format(n));
    rounded.chain(scientific)
}

/// The least number General shows with fewer decimals to make it fit.
const SMALLEST_GENERAL: f64 = 1e-4;

/// The most characters a General number widens its column for, as in Excel.
const GENERAL_CHARS: usize = 11;

/// The width a number just entered needs beyond the `room` its cell has,
/// or `None` when it can stay: a General number does while it fits with
/// fewer decimals, and any other format while all of it fits.
fn entry_width(
    n: f64,
    format: Option<&NumberFormat>,
    system: DateSystem,
    style: &CellStyle,
    room: f32,
    window: &Window,
) -> Option<f32> {
    let indent = styling::indent_px(style);
    let width = |text: &str| styling::styled_text_width(window, text, style) + indent;
    let text = match format {
        Some(format) => format.format_in(n, system),
        None => {
            let full = format_general(n);
            if n.abs() >= SMALLEST_GENERAL && width(&format_general(n.round())) <= room {
                return None;
            }
            match full.chars().count() {
                0..=GENERAL_CHARS => full,
                _ => shorter_general(n, &full)
                    .find(|t| t.chars().count() <= GENERAL_CHARS)
                    .unwrap_or(full),
            }
        }
    };
    Some(width(&text)).filter(|needed| *needed > room)
}

mod a11y;
mod a11y_shell;
mod access_pane;
mod advanced_filter;
mod apply_names;
mod arrange;
mod autocorrect;
mod autosum;
mod background;
mod backstage;
mod book_themes;
mod border_lines;
mod break_preview;
mod breaks;
mod calc;
mod calculating;
mod cell_helpers;
mod cell_pictures;
mod cell_styles;
mod chart_design;
mod chart_part_drag;
mod chart_parts;
mod chart_sheets;
mod chart_styles;
mod charts;
mod checkboxes;
mod chrome;
mod clipboard;
mod clipboard_text;
mod col_fit;
mod command_search;
mod commands;
mod comments_pane;
mod compatibility;
mod conditional;
mod consolidate;
mod controls;
mod copy_drawings;
mod copy_picture;
mod create_names;
mod custom_lists;
mod custom_views;
mod data_tools;
mod diagrams;
mod dialog;
mod dialog_field;
mod dialog_keys;
mod dictionaries;
mod direction;
mod document;
mod drawings;
mod duplicates;
mod edit_ranges;
mod elsewhere;
mod encryption;
mod equation;
mod error_checking;
mod evaluate;
mod excel_keys;
mod filter;
mod filter_dates;
mod final_mark;
mod find;
mod flyout;
mod focus_cell;
mod forecast_sheet;
mod form_controls;
mod format_cells;
mod format_control;
mod format_painter;
mod format_pane;
mod forms;
mod formula_aids;
mod formula_bar;
mod frames;
mod function_dialogs;
mod go_to;
mod h_scroll;
mod header_picture;
mod insert_chart;
mod inspect;
mod keyboard;
mod keyboard_layout;
mod line_sizes;
mod link_sources;
mod links;
mod menu;
mod merges;
mod more_colors;
mod motion;
mod move_copy;
mod name_box;
mod names;
mod navigation;
mod notes;
mod office_clipboard;
mod options;
mod outline;
mod outline_bar;
mod page_layout;
mod panes;
mod performance_pane;
mod picture_images;
mod picture_tools;
mod pivot_charts;
mod pivot_dialogs;
mod pivot_drill;
mod pivot_fields;
mod pivot_filter;
mod pivot_manage;
mod pivot_pages;
mod pivot_recommend;
mod pivot_settings;
mod pivot_sort;
mod pivot_styles;
mod pivots;
mod plain;
mod preview;
mod print;
// Elsewhere the system's own print dialog does it.
#[cfg_attr(not(any(test, all(windows, not(feature = "shots")))), allow(dead_code))]
mod printers;
mod printing;
mod prompt;
mod protection;
mod quick_analysis;
mod range_pick;
mod recent;
mod recovery;
mod repeat;
pub(crate) mod ribbon_actions;
mod ribbon_view;
mod rich;
mod rulers;
mod run_on;
mod scenarios;
mod screen;
mod screenshot;
mod select_objects;
mod selection_pane;
mod series_dialog;
mod settings;
mod shape_text;
mod shape_tools;
mod shapes;
mod sheet_group;
mod sheet_look;
mod shell_keys;
#[cfg(test)]
mod shortcut_docs;
#[cfg(all(windows, any(test, feature = "shots")))]
#[cfg_attr(not(feature = "shots"), allow(dead_code))]
pub mod shots;
mod signature_line;
mod sizes;
mod slicer_dialogs;
mod slicers;
mod smartart_design;
mod solver;
mod sort;
mod sort_warning;
mod sparkline_dialog;
mod sparkline_edit;
mod special_dialog;
mod spelling;
mod split;
mod statistics;
mod status;
mod styling;
mod subtotal;
mod svgs;
mod symbol;
mod system;
#[cfg(target_os = "windows")]
mod system_menu;
mod table_styles;
mod tables;
mod tabs;
mod task_pane;
mod templates;
mod text_import;
mod text_input;
mod text_to_columns;
mod theme;
mod timeline_dialogs;
mod timelines;
mod title_bar;
mod tokens;
mod toolpak;
mod tracing;
mod turned;
mod validation;
mod views;
mod watch_window;
mod what_if;
mod widgets;
#[cfg(windows)]
mod window_place;
mod windows;
mod workbook_links;
mod working;
mod zoom_dialog;

use formula_aids::ToggleAbsolute;
use keyboard::Part;
use text_input::Surface;
use theme::colors;
use tokens::TokenStyle;

pub use arrange::window_closed;
#[cfg(windows)]
pub use document::open_handed_off;
pub use document::{Notice, open_path_in_new_window, open_window, quit};
pub use keyboard_layout::bind_keys;
pub use print::clear_printed;
pub use prompt::install as draw_prompts;
pub use recovery::{guard_against_crashes, restore_all};

pub const CONTEXT: &str = "Workbook";

/// What the workbook's key context also says while the grid itself (or a
/// menu over it) has the keyboard, with no entry open and no dialog: the
/// keys of commands on cells (Excel's Group, Alt+Shift+Right) that
/// elsewhere move a caret are bound to it.
pub const GRID: &str = "grid";

/// The grid has the keyboard (see [`GRID`]).
pub const GRID_CONTEXT: &str = "Workbook && grid";

/// Text is typed, in a cell, a field or a dialog: anything but
/// [`GRID_CONTEXT`].
pub const TEXT_CONTEXT: &str = "Workbook && !grid";

/// The key most commands are bound with: Cmd on macOS, Ctrl elsewhere.
/// Ctrl is not bound on macOS, where Ctrl+arrows belong to Mission
/// Control and Ctrl+click is a right click.
pub const PRIMARY: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

/// `keys` with the primary modifier in front: `primary("s")` is `cmd-s`
/// on macOS and `ctrl-s` elsewhere.
pub fn primary(keys: &str) -> &'static str {
    leak(format!("{PRIMARY}-{keys}"))
}

/// A key binding's keys, which GPUI wants for the life of the program
/// (`KeyBinding::new` takes `&'static str`). The bindings are made once
/// when the app starts, so the few strings kept are a fixed cost.
pub fn leak(keys: String) -> &'static str {
    keys.leak()
}

/// Padding between a cell's text and its left edge, and between the
/// text and the gridline on its right: Excel's two pixels.
const CELL_PAD: f32 = 2.;
/// Width of the grab area for resizing a column or row, centred on its
/// right or bottom edge.
const RESIZE_HANDLE_W: f32 = 6.;
/// Side of the fill handle at the selection's bottom-right corner, in
/// device pixels, as Excel draws it.
const FILL_HANDLE: f32 = 7.;
/// Side of the square around the selection's corner in which a press
/// takes hold of the fill handle, in pixels. The handle itself is too
/// small a target on a dense screen, where seven device pixels are four.
const FILL_HANDLE_HIT: f32 = 9.;
/// Width of the selection's border, in device pixels.
const SELECTION_BORDER: f32 = 2.;
/// Side of the triangle in the select-all corner, in pixels.
const CORNER_MARK: f32 = 7.;
/// Thickness of the bar drawn on a header beside hidden rows or columns.
const HIDDEN_MARK_W: f32 = 3.;
/// How far inside the selection's border a press picks it up to move.
const MOVE_EDGE: f32 = 5.;
/// Height of a line of text in the window's own font (`text_sm`), which
/// the formula bar and the fields of dialogs are in.
const LINE_H: f32 = 20.;
/// Thickness of a scroll bar, and the side of the arrow button at each
/// of its ends (`docs/design.md`, 3.9).
pub(crate) const SCROLL_BAR: f32 = 17.;
/// Thickness of a scroll bar's track and of the thumb in it.
const SCROLL_THUMB: f32 = 8.;
/// Side of the triangle in a scroll bar's arrow button.
const SCROLL_ARROW: f32 = 6.;
/// The shortest a thumb gets.
const THUMB_MIN: f32 = 24.;
/// Where the lane the thumb moves in starts and how long it is, for a
/// scroll bar that starts at `track.0` and is `track.1` long: what is
/// left between the arrow buttons at its ends.
fn scroll_lane(track: (f32, f32)) -> (f32, f32) {
    (track.0 + SCROLL_BAR, (track.1 - 2. * SCROLL_BAR).max(0.))
}

/// While a drag lasts, takes every move of the pointer in the window,
/// whatever is under it, to `moved`, and ends the drag when the button is
/// let go: for a thumb or a slider, thin things the pointer soon strays
/// off, and must not then work whatever it strays onto.
pub(crate) fn pointer_capture<F>(cx: &mut Context<Workbook>, moved: F) -> impl IntoElement + use<F>
where
    F: Fn(&mut Workbook, gpui::Point<gpui::Pixels>, &mut Context<Workbook>) + 'static,
{
    let workbook = cx.entity().downgrade();
    gpui::canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            let moving = workbook.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase != gpui::DispatchPhase::Capture {
                    return;
                }
                moving
                    .update(cx, |wb, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            moved(wb, event.position, cx);
                        } else {
                            // Let go outside the window.
                            wb.end_drag((false, false), cx);
                            cx.notify();
                        }
                    })
                    .ok();
            });
            let ending = workbook.clone();
            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture && event.button == MouseButton::Left {
                    ending
                        .update(cx, |wb, cx| {
                            wb.end_drag((false, false), cx);
                            cx.notify();
                        })
                        .ok();
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(1.))
}

/// How long a scroll bar's button or lane is held before it scrolls
/// again, and how often it scrolls after that: as Excel 365 does,
/// measured on Windows 11.
const REPEAT_DELAY: std::time::Duration = std::time::Duration::from_millis(500);
const REPEAT_EVERY: std::time::Duration = std::time::Duration::from_millis(62);

/// How far along its lane (which starts `lane.0` across the window and
/// is `lane.1` long) a pointer at `pointer` is, counted the way the bar
/// scrolls: from the lane's right end when it is `turned` for a
/// right-to-left sheet.
fn lane_along(turned: bool, lane: (f32, f32), pointer: f32) -> f32 {
    crate::state::direction::mirrored(turned, lane.1, pointer - lane.0, 0.)
}

/// The lines a press `at` pixels into a lane `len` long pages by, back
/// (negative) when before the thumb and on when after it; none on the
/// thumb, which is where paging stops while the lane is held.
fn lane_page(bar: ScrollBar, len: f32, at: f32) -> Option<i64> {
    let (offset, thumb) = bar.thumb(len, THUMB_MIN);
    let lines = i64::from(bar.visible.max(1));
    if at < offset {
        Some(-lines)
    } else if at >= offset + thumb {
        Some(lines)
    } else {
        None
    }
}
/// The most lines the formula bar grows to for a multi-line entry.
const MAX_BAR_LINES: usize = 5;
use status::STATUS_H;
/// Rows per wheel "line", matching common spreadsheet defaults.
const ROWS_PER_LINE: f32 = 3.;

actions!(
    zcel,
    [
        MoveUp,
        MoveDown,
        MoveLeft,
        MoveRight,
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        JumpUp,
        JumpDown,
        JumpLeft,
        JumpRight,
        JumpSelectUp,
        JumpSelectDown,
        JumpSelectLeft,
        JumpSelectRight,
        Confirm,
        ConfirmUp,
        ConfirmArray,
        TabNext,
        TabPrev,
        Cancel,
        EditCell,
        AddToSelection,
        ExtendSelection,
        Backspace,
        Delete,
        PageUp,
        PageDown,
        Home,
        SelectHome,
        End,
        GoToStart,
        SelectAll,
        NewWindow,
        Open,
        Save,
        SaveAs,
        CloseWindow,
        InsertSheet,
        RenameSheet,
        DeleteSheet,
        NextSheet,
        PreviousSheet,
        InsertRows,
        InsertColumns,
        DeleteRows,
        DeleteColumns,
        InsertLines,
        DeleteLines,
        ContextMenu,
        InsertCellsDown,
        InsertCellsRight,
        DeleteCellsUp,
        DeleteCellsLeft,
        HideRows,
        UnhideRows,
        HideColumns,
        UnhideColumns,
        FreezePanes,
        FreezeTopRow,
        FreezeFirstColumn,
        UnfreezePanes,
        ToggleGridlines,
        ToggleFormulas,
        FormatGeneral,
        FormatNumber,
        FormatCurrency,
        FormatPercent,
        FormatComma,
        FormatAccounting,
        ClearNotes,
        FormatScientific,
        FormatShortDate,
        FormatTime,
        IncreaseDecimal,
        DecreaseDecimal,
        SortAscending,
        SortDescending,
        PutCellColorOnTop,
        PutFontColorOnTop,
        PutIconOnTop,
        ToggleFilter,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
        Find,
        Replace,
        FindNext,
        FindPrevious,
        FillDown,
        FillRight,
        FillSelection,
        SelectEnd,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        DeleteWordBack,
        NewLine,
        InsertDate,
        InsertTime,
        SelectRow,
        SelectColumn,
        GoToEnd,
        SelectToStart,
        SelectToEnd,
        SelectPageUp,
        SelectPageDown,
        ClearAll,
        ClearContents,
        GoTo,
        FocusNameBox,
        Quit,
    ]
);

pub struct Workbook {
    state: GridState,
    focus: FocusHandle,
    drag: Drag,
    helpers: cell_helpers::HelpersUi,
    quick: quick_analysis::QuickUi,
    /// What a dragged drawing's edges go to.
    snaps: crate::state::Snaps,
    /// Select Objects is on.
    select_objects: bool,
    /// Pixel scroll not yet turned into whole rows/columns (trackpads).
    scroll_remainder: (f32, f32),
    /// A drop of dragged cells that waits for Excel's question, where
    /// it lands and whether it copies (see `clipboard.rs`).
    asking_drop: Option<(CellRef, bool)>,
    /// When the Format Painter's button was last pressed, to tell a
    /// double-click (see `format_painter.rs`).
    painter_pressed: Option<std::time::Instant>,
    /// The file this workbook was opened from or last saved to.
    path: Option<PathBuf>,
    /// The template it was made from, until it has a file (see
    /// `templates.rs`).
    template: Option<templates::Template>,
    /// The file being read is a template to make a workbook from.
    from_template: bool,
    /// `state.revision()` when last saved or loaded.
    saved_revision: u64,
    /// The file being read into this window, while it loads.
    loading: Option<PathBuf>,
    /// Its calculation, which Esc ends.
    loading_run: Option<zcel_core::CalcRun>,
    /// A calculation of the book on another thread (`calculating.rs`).
    calculating: Option<calculating::Calculating>,
    /// A save waits for the calculation.
    save_waits: bool,
    /// The book is being written to its file.
    saving: bool,
    /// The file as this window read or saved it last, to notice changes
    /// made elsewhere.
    file_seen: Option<zcel_io::Stamp>,
    /// Whether that file is this window's to write.
    access: elsewhere::Access,
    /// The file the person opens read-only though somebody else has it.
    read_only_anyway: Option<elsewhere::ReadOnlyAnyway>,
    /// The task that watches the file for such changes.
    watcher: Option<gpui::Task<()>>,
    /// The reload question is on screen.
    reload_prompt_open: bool,
    /// Whether the window last showed itself as edited.
    shown_edited: bool,
    /// Names this window's recovery copy.
    recovery_id: u64,
    /// The revision the recovery copy holds.
    autosaved_revision: u64,
    /// The task that writes the recovery copy.
    autosave: Option<gpui::Task<()>>,
    /// A recovery copy being read: the file its changes belong to, and
    /// the copy to remove once read.
    restoring: Option<(Option<PathBuf>, PathBuf)>,
    /// The passwords that open the workbook, and what one is being asked
    /// for (see `encryption.rs`).
    keys: encryption::Keys,
    asked: Option<encryption::Asked>,
    notice: Option<Notice>,
    /// A save-changes prompt is open.
    closing: bool,
    /// The new name while a sheet tab is being renamed.
    renaming: Option<zcel_core::TextBuffer>,
    rename_focus: FocusHandle,
    /// The name box while it is being typed in.
    name_box: Option<zcel_core::TextBuffer>,
    name_box_focus: FocusHandle,
    /// Where each piece of text was drawn in the last frame.
    text_layouts: text_input::TextLayouts,
    /// Text an input method is composing in the focused entry or field,
    /// as bytes of its text.
    marked: Option<Range<usize>>,
    /// The function names offered while a formula is typed.
    completion: formula_aids::CompletionUi,
    /// The Paste Special dialog.
    paste_special: clipboard::PasteSpecialUi,
    /// The Format Cells dialog.
    format_cells: format_cells::FormatCellsUi,
    more_colors: more_colors::MoreColorsUi,
    /// The Cell Styles gallery and the Style and Merge Styles dialogs.
    cell_styles: cell_styles::CellStylesUi,
    /// The Name Manager and the name box's dropdown.
    names: names::NamesUi,
    /// The Sort dialog.
    sort_ui: sort::SortUi,
    /// The PivotTable Fields dialog.
    pivots: pivots::PivotUi,
    calc_ui: calc::CalcUi,
    /// Page Setup, the print preview and printing.
    print_ui: print::PrintUi,
    /// The backstage view File opens, and the Options dialog.
    backstage: backstage::BackstageUi,
    options: options::OptionsUi,
    /// The task panes docked at the right of the grid.
    task_panes: task_pane::DockUi,
    /// What keeps the keyboard where it belongs (see `keyboard.rs`).
    keyboard: keyboard::Keeper,
    /// View > Page Breaks, and the breaks it shows (see `breaks.rs`).
    page_breaks: breaks::PageBreaks,
    break_preview: break_preview::Preview,
    page_layout: page_layout::Ui,
    /// The other windows on this book, when there are any (see
    /// `windows.rs`), and what this window last handed them.
    siblings: Option<std::rc::Rc<windows::Siblings>>,
    /// Tells them when a dialog opens here and closes.
    dialogs_watched: Option<gpui::Subscription>,
    synced: crate::state::DocStamp,
    synced_saved: Option<windows::Saved>,
    entity_id: gpui::EntityId,
    /// A popup menu that is open (a context menu or one of the bar's),
    /// and the menu bar's hold on the keyboard.
    menu: menu::Menus,
    /// The ribbon: its selected tab, display mode and keyboard.
    ribbon: ribbon_view::RibbonUi,
    /// The menus, for the in-window menu bar.
    menu_bar: Vec<gpui::OwnedMenu>,
    find: find::FindDialog,
    /// The link bar.
    links: links::LinkDialog,
    /// The note bar.
    notes: notes::NoteBar,
    /// The cell the pointer is over, for the note it shows.
    hover: Option<CellRef>,
    /// The value menu of a filter column, while open.
    filter_menu: Option<filter::FilterMenu>,
    filter_focus: FocusHandle,
    /// The Data Validation dialog and list dropdown.
    validation: validation::ValidationUi,
    /// The conditional formatting rule bar and rules panel.
    conditional: conditional::ConditionalUi,
    /// The table dialogs and style gallery.
    tables: tables::TablesUi,
    table_styles: table_styles::TableStylesUi,
    themes: book_themes::ThemesUi,
    symbols: symbol::SymbolUi,
    shape_tools: shape_tools::ShapeTools,
    equation: equation::EquationTools,
    pictures: picture_tools::PictureTools,
    charts: charts::ChartsUi,
    range_pick: range_pick::PickUi,
    /// The Sparkline Options dialog.
    sparkline_ui: sparkline_dialog::SparklineUi,
    /// The protection dialogs.
    protection: protection::ProtectionUi,
    /// The text import prompt, and how the window's text file was read.
    text_files: text_import::TextFiles,
    /// The Row Height and Column Width dialogs.
    size_ui: sizes::SizeUi,
    statistics_ui: statistics::StatisticsUi,
    inspect_ui: inspect::InspectUi,
    compatibility_ui: compatibility::CompatibilityUi,
    /// The bar of a workbook marked as final was closed.
    final_bar_closed: bool,
    /// How many files were opened in this window in the place of another
    /// workbook.
    books_opened: u32,
    /// The Workbook Links pane and what became of reading each link.
    links_ui: workbook_links::LinksUi,
    data_ui: data_tools::DataUi,
    /// Where the slicer last drawn is in the window.
    #[cfg(test)]
    slicer_corner: std::rc::Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
    go_to_ui: go_to::GoToUi,
    /// The cell active before the last press on the cells, which a
    /// double-click on a trace arrow follows the arrow from.
    traced_from: Option<CellRef>,
    /// The user's custom lists (`custom_lists.rs`).
    user_lists: Vec<Vec<String>>,
    /// How words are checked, and the check that waits for Options.
    spelling: spelling::SpellingChoices,
    waiting_spelling: Option<Box<spelling::SpellingDialog>>,
    /// The editing dialog open, if any (`forms.rs`).
    forms: forms::FormsUi,
    focus_cell: focus_cell::FocusCell,
    /// What the ribbon shows of the other windows (`arrange.rs`).
    window_facts: arrange::WindowFacts,
    /// Where the last frame was scrolled and zoomed to.
    scroll_seen: Option<(CellRef, f32)>,
    insert_chart_ui: insert_chart::InsertChartUi,
    chart_styles: chart_styles::ChartStylesUi,
    smartart_samples: smartart_design::SmartArtSamples,
    /// The keyboard's place among the controls of the open dialog.
    dialog_keys: dialog::Keys,
    /// The Allow Edit Ranges dialog.
    edit_ranges: edit_ranges::EditRangesUi,
    /// The window title last set, to avoid resetting it every frame.
    title: String,
    /// The pointer rests on the selection's edge, where a drag moves it.
    on_move_edge: bool,
    /// The first sheet tab shown when the tabs outgrow the bar.
    tab_scroll: usize,
    /// Scrolls again while a scroll bar's button or lane is held.
    scroll_repeat: Option<gpui::Task<()>>,
    control_ui: form_controls::ControlUi,
    /// The share of the sheet-tab bar the tabs have, the rest being the
    /// horizontal scroll bar's (Excel's `TabRatio`).
    tab_ratio: f32,
    /// The statistics the status bar shows for the selection.
    stats_shown: Vec<status::Stat>,
    /// Statistics of a large selection waiting for it to settle.
    stats_due: Option<status::StatsDue>,
    /// Frame timing, when asked for (see `frames.rs`).
    frame_stats: frames::FrameStats,
    /// Where the zoom slider's track starts, from the last frame.
    zoom_track_left: Option<f32>,
    /// The title bar zcel draws (see `title_bar.rs`).
    title_bar: title_bar::TitleBarUi,
    /// The search box of the title bar (see `command_search.rs`).
    search: command_search::SearchUi,
    /// The keyboard among the bars, after F6 (see `shell_keys.rs`).
    shell: shell_keys::ShellKeys,
    /// The formula bar's name box width and height (see `formula_bar.rs`).
    formula_bar: formula_bar::FormulaBarUi,
    /// The pictures drawn over the cells.
    drawings: drawings::DrawingUi,
}

impl Focusable for Workbook {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The number formats Excel's Comma Style and Accounting Number Format
/// buttons give a cell in a book that has deleted its `Comma` and
/// `Currency` styles, which the buttons otherwise apply.
const COMMA_STYLE: &str = r#"_(* #,##0.00_);_(* (#,##0.00);_(* "-"??_);_(@_)"#;
const ACCOUNTING_STYLE: &str = r#"_($* #,##0.00_);_($* (#,##0.00);_($* "-"??_);_(@_)"#;

impl Workbook {
    pub fn new(
        book: Book,
        path: Option<PathBuf>,
        notice: Option<Notice>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            state: {
                let mut state = GridState::new(book);
                state.set_formula_locale(settings::formula_locale());
                state.set_custom_lists(Self::all_custom_lists(&settings::custom_lists()));
                state.set_autocorrect(settings::autocorrect());
                if let Some(name) = settings::user_name() {
                    crate::state::set_user_name(Some(name));
                }
                state.set_error_options(settings::error_checks());
                state.set_pivot_formulas(settings::pivot_formulas());
                state
            },
            user_lists: settings::custom_lists(),
            spelling: settings::spelling(),
            waiting_spelling: None,
            focus: cx.focus_handle(),
            drag: Drag::None,
            helpers: cell_helpers::HelpersUi::new(),
            quick: quick_analysis::QuickUi::new(cx),
            snaps: shape_tools::shared_snaps(cx),
            select_objects: false,
            asking_drop: None,
            scroll_remainder: (0., 0.),
            painter_pressed: None,
            path,
            template: None,
            from_template: false,
            saved_revision: 0,
            loading: None,
            loading_run: None,
            calculating: None,
            save_waits: false,
            saving: false,
            file_seen: None,
            access: elsewhere::Access::default(),
            read_only_anyway: None,
            watcher: None,
            reload_prompt_open: false,
            shown_edited: false,
            recovery_id: recovery::new_recovery_id(),
            autosaved_revision: 0,
            autosave: None,
            restoring: None,
            keys: Default::default(),
            asked: None,
            notice,
            closing: false,
            title: String::new(),
            on_move_edge: false,
            tab_scroll: 0,
            scroll_repeat: None,
            control_ui: form_controls::ControlUi::default(),
            tab_ratio: h_scroll::TAB_RATIO,
            stats_shown: settings::status_stats(),
            stats_due: None,
            frame_stats: Default::default(),
            zoom_track_left: None,
            title_bar: Default::default(),
            search: command_search::SearchUi::new(cx),
            shell: Default::default(),
            formula_bar: Default::default(),
            drawings: drawings::DrawingUi::default(),
            renaming: None,
            rename_focus: cx.focus_handle(),
            name_box: None,
            name_box_focus: cx.focus_handle(),
            text_layouts: text_input::TextLayouts::default(),
            marked: None,
            completion: formula_aids::CompletionUi::default(),
            paste_special: clipboard::PasteSpecialUi::new(cx),
            format_cells: format_cells::FormatCellsUi::new(cx),
            more_colors: more_colors::MoreColorsUi::new(cx),
            cell_styles: cell_styles::CellStylesUi::new(cx),
            names: names::NamesUi::new(cx),
            sort_ui: sort::SortUi::new(cx),
            pivots: pivots::PivotUi::new(cx),
            calc_ui: calc::CalcUi::new(cx),
            print_ui: print::PrintUi::new(cx),
            backstage: backstage::BackstageUi::new(cx),
            options: options::OptionsUi::new(cx),
            task_panes: task_pane::DockUi::new(cx),
            keyboard: Default::default(),
            page_breaks: Default::default(),
            break_preview: Default::default(),
            page_layout: page_layout::Ui::new(cx),
            siblings: None,
            dialogs_watched: None,
            synced: Default::default(),
            synced_saved: None,
            entity_id: cx.entity_id(),
            menu: Default::default(),
            ribbon: ribbon_view::RibbonUi::new(cx),
            menu_bar: menu::owned_menus(menus()),
            find: find::FindDialog::new(cx),
            links: links::LinkDialog::new(cx),
            notes: notes::NoteBar::new(cx),
            hover: None,
            filter_menu: None,
            filter_focus: cx.focus_handle(),
            validation: validation::ValidationUi::new(cx),
            conditional: conditional::ConditionalUi::new(cx),
            tables: tables::TablesUi::new(cx),
            table_styles: table_styles::TableStylesUi::new(cx),
            themes: book_themes::ThemesUi::new(cx),
            symbols: symbol::SymbolUi::new(cx),
            shape_tools: shape_tools::ShapeTools::new(cx),
            equation: equation::EquationTools::new(cx),
            pictures: picture_tools::PictureTools::new(cx),
            charts: charts::ChartsUi::new(cx),
            range_pick: range_pick::PickUi::default(),
            sparkline_ui: sparkline_dialog::SparklineUi::new(cx),
            protection: protection::ProtectionUi::new(cx),
            text_files: text_import::TextFiles::new(cx),
            size_ui: sizes::SizeUi::new(cx),
            statistics_ui: statistics::StatisticsUi::new(cx),
            inspect_ui: inspect::InspectUi::new(cx),
            compatibility_ui: compatibility::CompatibilityUi::new(cx),
            final_bar_closed: false,
            books_opened: 0,
            links_ui: workbook_links::LinksUi::default(),
            data_ui: data_tools::DataUi::new(cx),
            #[cfg(test)]
            slicer_corner: std::rc::Rc::default(),
            go_to_ui: go_to::GoToUi::new(cx),
            traced_from: None,
            forms: forms::FormsUi::new(cx),
            focus_cell: focus_cell::FocusCell::shared(cx),
            window_facts: arrange::WindowFacts::default(),
            scroll_seen: None,
            insert_chart_ui: insert_chart::InsertChartUi::new(cx),
            chart_styles: chart_styles::ChartStylesUi::default(),
            smartart_samples: Default::default(),
            dialog_keys: dialog::Keys::default(),
            edit_ranges: edit_ranges::EditRangesUi::new(cx),
        }
    }

    /// The status bar's word on a cell showing a value zcel did not compute.
    fn kept_hint(&self) -> Option<String> {
        if self.state.editor().is_some() {
            return None;
        }
        self.state.kept_formula(self.state.active()).map(|_| {
            "Shows the value saved in the file, or #N/A for a copy made since: zcel can't              calculate this formula yet"
                .to_owned()
        })
    }

    /// Whether a dialog is open over the grid, which then waits, or in
    /// another window of the workbook.
    fn is_held(&self) -> bool {
        self.loading.is_some()
            || self.backstage_open()
            || self.modal_dialog_open()
            || self.waits_for_sibling()
    }

    /// Whether commands wait, for that or for a calculation
    /// (`calculating.rs`). None opens a dialog then.
    fn is_modal(&self) -> bool {
        self.is_held() || self.is_calculating()
    }

    /// Whether a dialog that floats over the window is open: the modal
    /// ones but the backstage view.
    /// `keyboard.rs` keeps the keyboard in it.
    fn modal_dialog_open(&self) -> bool {
        self.validation.is_modal()
            || self.paste_special.dialog.is_some()
            || self.format_cells.dialog.is_some()
            || self.more_colors.is_open()
            || self.cell_styles.is_modal()
            || self.names.dialog.is_some()
            || self.sort_ui.dialog.is_some()
            || self.pivot_dialog_open()
            || self.calc_ui.dialog.is_some()
            // The Print page of the backstage view shows the preview too.
            || (self.print_ui.is_modal()
                && (self.print_ui.dialog.is_some()
                    || self.print_ui.is_exporting()
                    || !self.backstage_open()))
            || self.tables.is_modal()
            || self.table_styles.is_modal()
            || self.themes.is_modal()
            || self.quick.is_open()
            || self.symbols.is_open()
            || self.shape_tools.is_modal()
            || self.equation.is_modal()
            || self.pictures.is_modal()
            || self.charts.is_modal()
            || self.sparkline_ui.is_modal()
            || self.protection.dialog.is_some()
            || self.text_files.dialog.is_some()
            || self.size_ui.dialog.is_some()
            || self.statistics_ui.dialog.is_some()
            || self.inspect_ui.dialog.is_some()
            || self.compatibility_ui.dialog.is_some()
            || self.data_ui.dialog.is_some()
            || self.go_to_ui.dialog.is_some()
            || self.forms.dialog.is_some()
            || self.insert_chart_ui.dialog.is_some()
            || self.edit_ranges.dialog.is_some()
            || self.options.dialog.is_some()
            || self.conditional.is_modal()
            || self.links.is_modal()
    }

    /// Whether a dialog that leaves the grid in reach has the keyboard:
    /// Find and Replace, or the AutoFilter's menu and dialogs. Alt and a
    /// letter is then an access key of the dialog, not a ribbon KeyTip.
    fn dialog_has_keyboard(&self, window: &Window) -> bool {
        self.find
            .focus_handle(find::Field::Query)
            .is_focused(window)
            || self.filter_focus.is_focused(window)
    }

    /// Runs `f` on the grid state and re-renders, unless a dialog is open
    /// over the grid or a calculation is under way: the grid's own commands
    /// wait then. Dialogs apply their work with [`Workbook::apply`].
    fn update(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut GridState)) {
        if self.is_modal() {
            return;
        }
        // Whatever is done next, a picture being cropped is cropped first.
        self.finish_crop(cx);
        self.apply(cx, f);
    }

    /// Runs `f`, which changes only what of the sheet is seen, unless a
    /// dialog is open: what is under way on the sheet goes on.
    fn look(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut GridState)) {
        if !self.is_held() {
            self.apply(cx, f);
        }
    }

    /// Runs `f` on the grid state and re-renders, dialog or no dialog.
    fn apply(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut GridState)) {
        let (revision, calculations) = (self.state.revision(), self.state.book.calculations());
        self.state.begin_command();
        f(&mut self.state);
        self.state.end_command();
        if self.state.revision() != revision {
            self.notice = None;
        }
        // What was stopped with Esc goes on with the next change.
        if self.state.book.calculations() != calculations {
            self.state.take_up_calculation();
        }
        // What protection refused is said, not done.
        if let Some(refusal) = self.state.take_refusal() {
            self.notice = Some(Notice::error(refusal));
        }
        self.sync_siblings(cx);
        self.settle_calculation(cx);
        cx.notify();
    }

    /// Runs `f` on the grid when the grid itself has focus. Keys that type
    /// a character in a text field, such as Shift+Space, pass through to
    /// the field otherwise.
    fn grid_only(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut GridState),
    ) {
        if self.focus.is_focused(window) {
            self.update_at_once(cx, f);
        } else {
            cx.propagate();
        }
    }

    /// Runs `edit`, which starts editing the active cell, asking first when
    /// the cell holds a formula zcel cannot calculate: it shows the value the
    /// file saved, and editing replaces the formula. While an edit is in
    /// progress `edit` only continues it, so nothing is asked.
    fn edit_active(
        &mut self,
        edit: impl FnOnce(&mut GridState) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.state.active();
        let kept = self.state.editor().is_none() && self.state.kept_formula(active).is_some();
        if !kept {
            self.update_at_once(cx, edit);
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Replace the formula in {active}?"),
            Some(
                "zcel can't calculate this formula yet, so the cell shows the value saved \
                 in the file. Editing the cell replaces the formula; Undo brings it back.",
            ),
            &["Replace", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |wb, cx| wb.update_at_once(cx, edit));
            }
        })
        .detach();
    }

    fn on_scroll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Cmd/Ctrl and the wheel zoom, as in other spreadsheets.
        if event.modifiers.platform || event.modifiers.control {
            self.helpers.ctrl(true);
            let dy = match event.delta {
                ScrollDelta::Lines(p) => p.y,
                ScrollDelta::Pixels(p) => f32::from(p.y) / 20.,
            };
            // With Shift they scroll across, the wheel turned up to the
            // left.
            if event.modifiers.shift && !cfg!(target_os = "macos") {
                // Windows gives a wheel turned with Shift as sideways.
                let dx = match event.delta {
                    ScrollDelta::Lines(p) => p.x,
                    ScrollDelta::Pixels(p) => f32::from(p.x) / 20.,
                };
                let turned = if dy == 0. { dx } else { dy };
                let cols = self.state.across(-(turned * ROWS_PER_LINE).round() as i64);
                self.look(cx, |s| s.scroll_by(0, cols));
                return;
            }
            if dy.abs() >= 0.2 {
                self.look(cx, |s| s.zoom_by(if dy > 0. { 1 } else { -1 }));
            }
            return;
        }
        let (col_w, row_h) = (
            self.state.default_col_width(),
            self.state.default_row_height(),
        );
        let (dx, dy) = match event.delta {
            ScrollDelta::Lines(p) => (p.x * ROWS_PER_LINE * col_w, p.y * ROWS_PER_LINE * row_h),
            ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y)),
        };
        // Positive deltas reveal content above/left, so scroll the origin back.
        let (rx, ry) = (self.scroll_remainder.0 - dx, self.scroll_remainder.1 - dy);
        let (cols, rows) = ((rx / col_w).trunc(), (ry / row_h).trunc());
        self.scroll_remainder = (rx - cols * col_w, ry - rows * row_h);
        if rows != 0. || cols != 0. {
            // Across the window, which on a right-to-left sheet is back
            // along its columns.
            let cols = self.state.across(cols as i64);
            let scroll = |s: &mut GridState| s.scroll_by(rows as i64, cols);
            // The cells a dialog's box asks for may lie further on.
            if self.range_pick.takes_cells() {
                self.apply(cx, scroll);
            } else {
                self.look(cx, scroll);
            }
        }
    }

    fn cell_mouse_down(
        &mut self,
        cell: CellRef,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.helpers.right_drag = false;
        // The box of a dialog that asks for cells takes them.
        let reach = pick_reach(&event.modifiers);
        if self.pick_on_sheet(Picked::Cell(cell), reach, window, cx) {
            self.drag = Drag::Cells;
            return;
        }
        if self.begin_shape(event, cx) {
            window.focus(&self.focus, cx);
            return;
        }
        if self.press_clear_color(event.position, cx) {
            return;
        }
        self.finish_crop(cx);
        // A shape lets a press through where it draws nothing.
        if let Some(id) = self
            .drawing_at(event.position)
            .filter(|id| !self.lets_press_through(*id, event))
        {
            self.drawing_mouse_down(id, None, event, window, cx);
            return;
        }
        window.focus(&self.focus, cx);
        // Cells are selected and pointed at, and nothing else, while a
        // calculation is under way.
        if self.is_calculating() {
            let in_entry = self.state.editor().is_some()
                && cell == self.state.active()
                && !self.state.editing_points();
            if in_entry {
                self.text_mouse_down(Surface::Cell, event, window, cx);
            } else if event.modifiers.control
                && !event.modifiers.shift
                && event.click_count == 1
                && self.state.editor().is_none()
            {
                self.update_at_once(cx, |s| s.add_area(cell));
                self.drag = Drag::Cells;
            } else {
                self.update_at_once(cx, |s| s.click(cell, event.modifiers.shift));
                self.drag = Drag::Cells;
            }
            return;
        }
        if self.begin_objects(event, cx) {
            return;
        }
        // Cmd+click (Ctrl elsewhere) follows a link, as in other editors.
        if event.modifiers.platform
            && event.click_count == 1
            && self.state.editor().is_none()
            && self.follow_link(cell, cx)
        {
            return;
        }
        let extend = event.modifiers.shift;
        let was_editing = self.state.editor().is_some();
        // Picking the selection up by its edge drags it to a new place.
        // With Shift they go in between others, or, not dragged, the
        // selection reaches to the cell; a protected sheet takes none in.
        let free = self
            .state
            .book
            .active_protection(self.state.sheet())
            .is_none();
        let on_edge = !was_editing
            && (!extend || free)
            && event.click_count == 1
            && !self.state.adding_to_selection()
            && self.on_selection_edge(event.position);
        // Ctrl+click starts another area of the selection, or on a cell
        // already selected starts taking cells out of it; a drag from
        // there carries either on. On the selection's edge Ctrl copies
        // what is dragged, as in Excel.
        if event.modifiers.control && !extend && !was_editing && event.click_count == 1 && !on_edge
        {
            self.update(cx, |s| s.add_area(cell));
            self.drag = Drag::Cells;
            return;
        }
        // A click in the entry itself places the caret, unless a formula
        // is taking a reference.
        if was_editing && cell == self.state.active() && !self.state.editing_points() {
            self.text_mouse_down(Surface::Cell, event, window, cx);
            return;
        }
        // A click on a checkbox cell's box ticks it.
        if !was_editing && !extend && self.checkbox_mouse_down(cell, event, cx) {
            return;
        }
        // A double-click on a trace arrow follows it.
        if !was_editing && !extend && self.arrow_mouse_down(event, window, cx) {
            return;
        }
        if on_edge {
            // Moving empties the cells: on a protected sheet, locked ones
            // refuse the drag before it starts. Ctrl or Alt copies instead.
            let copy = event.modifiers.control || event.modifiers.alt;
            if !copy && !self.state.may_move_selection() {
                self.apply(cx, |_| {});
                return;
            }
            let s = self.state.selection();
            self.drag = Drag::Move {
                grab: (cell.row - s.start.row, cell.col - s.start.col),
                target: s,
                copy,
                place: cell_helpers::Place::On,
                pressed: extend.then_some(cell),
            };
            cx.notify();
            return;
        }
        self.update(cx, |s| s.click(cell, extend));
        if event.click_count >= 2 && !extend && !was_editing && !self.double_click_pivot(cx) {
            self.edit_active(GridState::begin_edit, window, cx);
        }
        if !extend && event.click_count < 2 {
            self.drag = Drag::Cells;
        }
    }

    fn cell_mouse_move(
        &mut self,
        cell: CellRef,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button.is_none() {
            self.hover_cell(cell, cx);
        }
        if event.pressed_button != Some(self.helpers.held()) {
            return;
        }
        if let Drag::Fill { copy, .. } = self.drag {
            // Re-render even for the same target: the view may have scrolled.
            self.drag = Drag::Fill {
                target: self.state.fill_preview(cell),
                copy: copy || event.modifiers.control,
            };
            cx.notify();
            return;
        }
        if let Drag::TableResize { table, .. } = self.drag {
            if let Some(target) = self.state.table_resize_target(table, cell) {
                self.drag = Drag::TableResize { table, target };
                cx.notify();
            }
            return;
        }
        if let Drag::PageBreak { grip, .. } = self.drag {
            self.drag_break_to(grip, cell, event.position, cx);
            return;
        }
        if let Drag::Move {
            grab,
            copy,
            pressed,
            ..
        } = self.drag
        {
            let s = self.state.selection();
            let start = CellRef::new(
                cell.row.saturating_sub(grab.0).min(MAX_ROWS - s.rows()),
                cell.col.saturating_sub(grab.1).min(MAX_COLS - s.cols()),
            );
            let target = CellRange::new(
                start,
                start.offset(i64::from(s.rows()) - 1, i64::from(s.cols()) - 1),
            );
            self.state.fill_preview(cell);
            let copy = copy || event.modifiers.alt;
            let between = event.modifiers.shift && !self.helpers.right_drag;
            let place = match between {
                true => {
                    self.place_between(cell, event.position, grab, copy || event.modifiers.control)
                }
                false => cell_helpers::Place::On,
            };
            self.drag = Drag::Move {
                grab,
                target,
                copy,
                place,
                // Off the cell it is a drag.
                pressed: pressed.filter(|at| *at == cell),
            };
            cx.notify();
            return;
        }
        if self.drag != Drag::Cells {
            return;
        }
        if self.pick_on_sheet(Picked::Cell(cell), Reach::Extend, window, cx) {
            return;
        }
        if self.state.drag_to(cell) {
            cx.notify();
        }
    }

    fn fill_handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if self.state.editor().is_some() || self.is_modal() {
            return;
        }
        // A double-click fills down as far as the data beside the selection.
        if event.click_count >= 2 && event.button == MouseButton::Left {
            self.drag = Drag::None;
            if let Some(target) = self.state.fill_to_adjacent() {
                self.fill_dragged(target, event.modifiers.control, cx);
            }
            return;
        }
        self.drag = Drag::Fill {
            target: self.state.selection(),
            copy: event.modifiers.control,
        };
        cx.notify();
    }

    /// Fills to where the handle was let go, or with `ctrl` the other way.
    fn fill_dragged(&mut self, target: CellRange, ctrl: bool, cx: &mut Context<Self>) {
        self.refusable_in_a_moment(cx, |s| {
            let how = match ctrl {
                true => s.fill_with_ctrl(target),
                false => FillHow::AUTO,
            };
            s.fill_offering(target, FillChoice::As(how))
        });
    }

    /// Whether `position` (in the window) lies on the edge of the
    /// selection as drawn, where a press picks it up to move.
    fn on_selection_edge(&self, position: gpui::Point<gpui::Pixels>) -> bool {
        let s = self.state.selection();
        // Several areas are not dragged anywhere, as in Excel.
        if self.state.editor().is_some()
            || self.state.several_areas()
            || !self.cell_on_screen(s.start)
            || !self.cell_on_screen(s.end)
        {
            return false;
        }
        let (dx, dy) = self.pane_shift();
        let x = f32::from(position.x) - dx - self.grid_left();
        let y = f32::from(position.y) - dy;
        let (header_w, header_h) = self.header_size();
        let (left, width) = self.state.cols_left(s.start.col, s.end.col);
        let (left, right) = (header_w + left, header_w + left + width);
        let top = self.grid_top() + header_h + self.row_y(s.start.row);
        let bottom =
            self.grid_top() + header_h + self.row_y(s.end.row) + self.state.row_height(s.end.row);
        let inside =
            (left - 1.0..=right + 1.0).contains(&x) && (top - 1.0..=bottom + 1.0).contains(&y);
        let near_edge = x - left < MOVE_EDGE
            || right - x < MOVE_EDGE
            || y - top < MOVE_EDGE
            || bottom - y < MOVE_EDGE;
        inside && near_edge
    }

    /// Escape while cells, the fill handle or a line of the page is
    /// dragged: nothing is dropped when the button is let go.
    fn cancel_drag(&mut self, cx: &mut Context<Self>) -> bool {
        let drops = matches!(
            self.drag,
            Drag::Fill { .. }
                | Drag::Move { .. }
                | Drag::TableResize { .. }
                | Drag::PageBreak { .. }
                | Drag::Margin { .. }
        );
        if drops {
            self.drag = Drag::None;
            self.helpers.right_drag = false;
            self.scroll_repeat = None;
            cx.notify();
        }
        drops
    }

    /// Mouse release: a fill-handle drag fills, a move drag moves, a
    /// resize becomes one undo step; other drags just end. `control` and
    /// `alt` are the modifiers held at release, which decide copying.
    fn end_drag(&mut self, (control, alt): (bool, bool), cx: &mut Context<Self>) {
        self.scroll_repeat = None;
        match std::mem::replace(&mut self.drag, Drag::None) {
            // Cells selected while the Format Painter holds formats are
            // painted.
            Drag::Cells | Drag::Lines => {
                // Cells a Ctrl+drag marked leave the selection now.
                if self.state.removing_range().is_some() {
                    self.update_at_once(cx, GridState::end_selecting);
                }
                self.paint_selection(cx);
            }
            Drag::Fill { target, copy } => {
                self.fill_dragged(target, copy || control, cx);
            }
            Drag::Move {
                pressed: Some(cell),
                ..
            } => self.update(cx, |s| s.click(cell, true)),
            Drag::Move {
                place: cell_helpers::Place::Nowhere,
                ..
            } => cx.notify(),
            Drag::Move {
                place: cell_helpers::Place::Between(to, axis),
                copy,
                ..
            } => {
                let copy = copy || control || alt;
                self.refusable_in_a_moment(cx, |s| s.insert_dragged(to, axis, copy));
            }
            // Let go where it was picked up, a press with Ctrl was a
            // Ctrl+click on a selected cell.
            Drag::Move { grab, target, .. }
                if control && target.start == self.state.selection().start =>
            {
                let cell = target.start.offset(i64::from(grab.0), i64::from(grab.1));
                self.update(cx, |s| {
                    s.add_area(cell);
                    s.end_selecting();
                });
            }
            Drag::Move { target, copy, .. } => {
                self.drop_selection(target.start, copy || control || alt, cx);
            }
            Drag::TableResize { table, target } => {
                self.table_command(cx, |s| s.drop_table_handle(table, target));
            }
            Drag::PageBreak { grip, to } => self.drop_break(grip, to, cx),
            Drag::Margin { grip, to } => self.drop_margin(grip, to, cx),
            Drag::Tab { sheet, target } => self.drop_tab(sheet, target, cx),
            // Ctrl held at the end of a move leaves the drawing where it
            // was and drops a copy, as in Excel.
            Drag::Drawing {
                id,
                handle: None,
                from,
                now,
                ..
            } if now != from && control && self.state.copies_drawing() => {
                self.drop_drawing_copy(id, now, cx);
            }
            Drag::Drawing {
                handle: None,
                from,
                now,
                ..
            } if now != from && self.state.selected_drawings().len() > 1 => {
                self.update(cx, |s| {
                    s.move_drawings(now.x - from.x, now.y - from.y);
                });
            }
            Drag::Drawing { id, from, now, .. } if now != from => self.drop_drawing(id, now, cx),
            drag @ (Drag::NewShape { .. } | Drag::Turn { .. } | Drag::Grip { .. }) => {
                self.drop_shape(drag, cx);
            }
            Drag::Note {
                cell, from, now, ..
            } if now != from => self.update(cx, |s| s.place_note(cell, now)),
            Drag::Objects { from, to, add } => self.drop_objects(from, to, add, cx),
            // The whole image is drawn as large as it is now.
            Drag::Crop(_) => cx.notify(),
            Drag::ChartPart(drag) => self.drop_chart_part(drag, cx),
            Drag::Slicer(run) => self.drop_slicer_run(run, cx),
            Drag::Timeline(run) => self.drop_timeline_run(run, cx),
            // Pressed and let go: what a drag hides beside it comes back.
            Drag::Drawing { .. } => self.released_drawing(cx),
            // The line has its new size already.
            Drag::Resize { line, before, .. } => self.apply(cx, |s| match (line, before) {
                (Line::Column(col), SizeBefore::Col(before)) => s.end_col_resize(col, before),
                (Line::Row(row), SizeBefore::Row(before)) => s.end_row_resize(row, before),
                _ => {}
            }),
            _ => {}
        }
    }

    fn header_mouse_down(
        &mut self,
        line: Line,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let extend = event.modifiers.shift;
        let reach = pick_reach(&event.modifiers);
        if self.pick_on_sheet(line.into(), reach, window, cx) {
            self.drag = Drag::Lines;
            return;
        }
        window.focus(&self.focus, cx);
        // Ctrl+click adds the line to the selection as another area.
        let add = event.modifiers.control && !extend;
        self.update_at_once(cx, |s| match line {
            Line::Column(col) if add => s.add_columns(col),
            Line::Row(row) if add => s.add_rows(row),
            Line::Column(col) => s.select_columns(col, extend),
            Line::Row(row) => s.select_rows(row, extend),
        });
        self.drag = Drag::Lines;
    }

    fn header_mouse_move(
        &mut self,
        line: Line,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.drag != Drag::Lines || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        if self.pick_on_sheet(line.into(), Reach::Extend, window, cx) {
            return;
        }
        self.update_at_once(cx, |s| match line {
            Line::Column(col) => s.select_columns(col, true),
            Line::Row(row) => s.select_rows(row, true),
        });
    }

    /// Mouse down on a column's right edge or a row's bottom edge: a
    /// double-click fits the line to its contents, otherwise a drag
    /// resizes it.
    fn resize_mouse_down(
        &mut self,
        line: Line,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        // Dragging changes the size as it goes.
        if self.is_modal() {
            return;
        }
        let (axis, number) = match line {
            Line::Column(col) => (Axis::Cols, col),
            Line::Row(row) => (Axis::Rows, row),
        };
        if event.click_count >= 2 {
            // One of several selected: all of them are fitted.
            if let Some(areas) = self.state.sized_with(axis, number) {
                self.update(cx, |s| {
                    s.as_part(|s| {
                        s.over_lines(areas, |s| match axis {
                            Axis::Cols => commands::fit_columns(s, window),
                            Axis::Rows => s.fit_selected_rows(),
                        });
                    });
                });
                return;
            }
            match line {
                Line::Column(col) => {
                    if let Some(width) = self.fitted_width(col, window) {
                        self.update(cx, |s| s.fit_col_width(col, width));
                    }
                }
                Line::Row(row) => {
                    let height = self.fitted_height(row, window);
                    self.update(cx, |s| s.fit_row_height(row, height));
                }
            }
            return;
        }
        if !self.state.may_resize(axis) {
            self.apply(cx, |_| {});
            return;
        }
        self.drag = match line {
            Line::Column(col) => Drag::Resize {
                line,
                start: f32::from(event.position.x),
                start_size: self.state.col_width(col),
                before: SizeBefore::Col(self.state.col_width_setting(col)),
            },
            Line::Row(row) => Drag::Resize {
                line,
                start: f32::from(event.position.y),
                start_size: self.state.row_height(row),
                before: SizeBefore::Row(self.state.row_height_setting(row)),
            },
        };
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button != Some(self.helpers.held()) {
            if matches!(
                self.drag,
                Drag::Fill { .. }
                    | Drag::Move { .. }
                    | Drag::TableResize { .. }
                    | Drag::PageBreak { .. }
                    | Drag::NewShape { .. }
                    | Drag::Objects { .. }
                    | Drag::Turn { .. }
                    | Drag::Grip { .. }
                    | Drag::Crop(_)
                    | Drag::Margin { .. }
            ) {
                cx.notify();
            }
            // The button was let go where the window did not hear of it:
            // the size there is is what was asked for.
            if matches!(self.drag, Drag::Resize { .. }) {
                self.end_drag((false, false), cx);
            }
            self.drag = Drag::None;
            self.helpers.right_drag = false;
            self.shape_tools.let_go();
            let on_edge =
                self.on_selection_edge(event.position) || self.drawing_at(event.position).is_some();
            if on_edge != self.on_move_edge {
                self.on_move_edge = on_edge;
                cx.notify();
            }
            return;
        }
        if let Drag::Text(surface) = self.drag {
            self.text_drag_to(surface, event.position, window, cx);
            return;
        }
        if self.drag_split(event, window, cx) || self.drag_margin(event, cx) {
            return;
        }
        if self.drag_tab_split(event, window, cx) {
            return;
        }
        if self.drag_dock(event, window, cx) {
            return;
        }
        if self.drag_control(event.position, cx) {
            return;
        }
        let keys = (event.modifiers.shift, event.modifiers.alt);
        if self.drag_shape(event.position, keys, cx)
            || self.drag_drawing(event.position, keys, cx)
            || self.drag_chart_part(event.position, event.modifiers.shift, cx)
            || self.drag_slicer(event.position, cx)
            || self.drag_timeline(event.position, cx)
            || self.drag_note(event.position, cx)
        {
            return;
        }
        if let Drag::Resize {
            line,
            start,
            start_size,
            ..
        } = self.drag
        {
            match line {
                Line::Column(col) => {
                    let dx = f32::from(event.position.x) - start;
                    let width = start_size + self.state.sheet_dx(dx);
                    self.state.set_col_width(col, width);
                }
                Line::Row(row) => {
                    let height = start_size + f32::from(event.position.y) - start;
                    self.state.set_row_height(row, height);
                }
            }
            cx.notify();
        }
    }

    /// Scrolls so the dragged thumb sits under the pointer at `position`,
    /// wherever in the window that is.
    fn drag_scroll(&mut self, position: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let Drag::Scroll {
            axis,
            bar,
            track,
            grab,
            ..
        } = self.drag
        else {
            return;
        };
        let pointer = match axis {
            Axis::Rows => f32::from(position.y),
            Axis::Cols => f32::from(position.x),
        };
        let turned = axis == Axis::Cols && self.state.right_to_left();
        let line = bar.line_at(
            track.1,
            THUMB_MIN,
            lane_along(turned, track, pointer) - grab,
        );
        if line != self.state.scroll_bar(axis).origin {
            self.look(cx, |s| s.scroll_to(axis, line));
        }
    }

    /// Height that the wrapped text and larger fonts in `row` need
    /// (auto-fit), or `None` when nothing in it needs more than a line.
    fn fitted_height(&self, row: u32, window: &Window) -> Option<f32> {
        let line = CellRange::new(CellRef::new(row, 0), CellRef::new(row, MAX_COLS - 1));
        self.state
            .values_in(line)
            .filter(|(at, _)| self.state.merge_at(*at).is_none())
            .filter_map(|(at, value)| {
                let style = self.shown_style(at);
                if crate::state::fits_turned(value, &style) {
                    let text = match self.shown_value(at)?.as_ref() {
                        CellValue::Text(text) => text.clone(),
                        _ => self.state.display(at)?,
                    };
                    let runs = self.state.book.rich_text(self.state.sheet(), at);
                    let runs = runs.filter(|_| !self.state.show_formulas());
                    let col = self.state.col_width(at.col);
                    let points = turned::fitted_points(window, &text, runs, &style, col);
                    return Some(crate::state::metrics::height_px(points) * self.state.zoom());
                }
                let col_width = self.state.col_width(at.col) - crate::state::CELL_CHROME;
                // Runs of their own sizes are measured run by run.
                if let Some(runs) = self.shown_rich(at)
                    && (style.wraps() || runs.has_tall_runs())
                {
                    let width = style.wraps().then_some(col_width);
                    let m = &mut rich::WindowMeasure(window);
                    return Some(rich::rich_height(&runs, &style, width, m));
                }
                GridState::content_height(value, &style, |text, width| {
                    let width = width.unwrap_or(col_width);
                    styling::wrapped_height(window, text, &style, width)
                })
            })
            .fold(None, |max: Option<f32>, h| {
                Some(max.map_or(h, |m| m.max(h)))
            })
    }

    /// How wide a column the contents of `col` need (auto-fit), or `None`
    /// when it holds nothing to go by; see [`GridState::fit_col_width`].
    fn fitted_width(&self, col: u32, window: &Window) -> Option<f32> {
        let column = CellRange::new(CellRef::new(0, col), CellRef::new(MAX_ROWS - 1, col));
        self.state
            .values_in(column)
            .filter_map(|(at, _)| col_fit::needed(&self.state, at, window))
            .reduce(f32::max)
    }

    /// Hides or shows the rows or columns the selection spans.
    fn hide_lines(&mut self, axis: Axis, hide: bool, cx: &mut Context<Self>) {
        let mut result = Ok(());
        self.update(cx, |s| {
            if hide {
                result = s.hide_lines(axis);
            } else {
                s.unhide_lines(axis);
            }
        });
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    /// Inserts or deletes the rows or columns the selection spans. With no
    /// axis given, columns when whole columns are selected, otherwise rows.
    fn edit_lines(&mut self, insert: bool, axis: Option<Axis>, cx: &mut Context<Self>) {
        if axis.is_none() && self.state.refuse_mixed_lines() {
            self.apply(cx, |_| {});
            return;
        }
        let axis = match (axis, self.state.whole_lines()) {
            (Some(axis), _) => axis,
            (None, (false, false)) => Axis::Rows,
            // Whole lines selected.
            (None, _) => {
                self.refusable_in_a_moment(cx, |s| match (insert, s.whole_lines()) {
                    (true, whole) => {
                        let axis = if whole == (true, false) {
                            Axis::Cols
                        } else {
                            Axis::Rows
                        };
                        s.insert_offering(axis, true, |s| s.edit_whole_lines(true))
                    }
                    (false, _) => s.edit_whole_lines(false),
                });
                return;
            }
        };
        let mut result = Ok(());
        self.update_in_a_moment(cx, |s| {
            result = if insert {
                s.insert_offering(axis, true, |s| s.insert_lines(axis))
            } else {
                s.delete_lines(axis)
            };
        });
        if let Err(e) = result {
            self.notice = Some(Notice::error(e.to_string()));
        }
    }

    // ---- Rendering -------------------------------------------------------

    /// Height of the in-window menu bar, where one is drawn.
    fn menu_bar_height(&self) -> f32 {
        if menu::wants_menu_bar() {
            menu::MENU_BAR_H
        } else {
            0.
        }
    }

    /// The row headers' width and the column headers' height, in pixels.
    pub(crate) fn header_size(&self) -> (f32, f32) {
        (self.state.header_width(), self.state.header_height())
    }

    /// Where the column headers start, from the top of the window: below
    /// the formula bar and whichever bars are open.
    fn grid_top(&self) -> f32 {
        self.formula_bar_top()
            + self.bar_height()
            + self.notes.height()
            + self.conditional.height()
            + self.outline_gutter().1
    }

    /// A header of the grid, `width` by `height`: its label in the
    /// middle, a line one device pixel thick between it and the next
    /// header, and one along its edge towards the cells, which is two
    /// device pixels of the selection's colour when the header's row or
    /// column has selected cells (`docs/design.md`, 3.6). `across` says
    /// the header is a column's, whose cells lie below it.
    fn header(
        label: impl Into<SharedString>,
        (width, height): (f32, f32),
        active: bool,
        across: bool,
        right_to_left: bool,
    ) -> Div {
        let hairline = styling::hairline();
        // Between column headers the line fades in from the top; beside
        // a selected header it is a plain one.
        let between = div().absolute();
        let between = match (across, active) {
            (_, true) => between.bg(colors::grid_header_sep_selected()),
            (false, false) => between.bg(colors::grid_header_sep()),
            (true, false) => {
                let end = colors::grid_header_sep();
                between.bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(gpui::Rgba { a: 0., ..end }, 0.),
                    gpui::linear_color_stop(end, 1.),
                ))
            }
        };
        // On a right-to-left sheet the next column is at the left, and
        // so are the cells of a row.
        let far = |d: Div| {
            if right_to_left {
                d.left_0()
            } else {
                d.right_0()
            }
        };
        let between = if across {
            far(between.top_0()).w(px(hairline)).h_full()
        } else {
            between.left_0().bottom_0().h(px(hairline)).w_full()
        };
        let edge = div().absolute().bg(if active {
            colors::grid_selection()
        } else {
            colors::grid_header_line()
        });
        let thickness = if active {
            SELECTION_BORDER * hairline
        } else {
            hairline
        };
        let edge = if across {
            edge.left_0().bottom_0().h(px(thickness)).w_full()
        } else {
            far(edge.top_0()).w(px(thickness)).h_full()
        };
        div()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .relative()
            // A label longer than a narrow column is cut at its edges.
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_center()
            .bg(if active {
                colors::grid_header_selected_bg()
            } else {
                colors::bg4()
            })
            .text_color(if active {
                colors::grid_header_selected_text()
            } else {
                colors::grid_header_text()
            })
            .child(label.into())
            .child(between)
            .child(edge)
    }

    /// The corner where the headers meet, which selects the whole sheet:
    /// a right triangle in its bottom-right corner, as in Excel.
    fn corner_header(&self) -> Div {
        let (width, height) = self.header_size();
        let hairline = styling::hairline();
        let side = (CORNER_MARK * self.state.zoom())
            .min(width - 4.)
            .min(height - 4.);
        let color = colors::grid_corner();
        // The triangle's upright side is towards the cells.
        let rtl = self.state.right_to_left();
        let mark = gpui::canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let (right, bottom) = (b.origin.x + b.size.width, b.origin.y + b.size.height);
                let (near, far) = if rtl {
                    (right, b.origin.x)
                } else {
                    (b.origin.x, right)
                };
                let mut path = gpui::PathBuilder::fill();
                path.move_to(gpui::point(far, b.origin.y));
                path.line_to(gpui::point(far, bottom));
                path.line_to(gpui::point(near, bottom));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .absolute()
        .bottom(px(3.))
        .size(px(side.max(0.)));
        let mark = if rtl {
            mark.left(px(3.))
        } else {
            mark.right(px(3.))
        };
        // It ends the row headers' line to the cells as well as the
        // column headers'.
        let line = || div().absolute().bg(colors::grid_header_line());
        div()
            .w(px(width))
            .h(px(height))
            .flex_none()
            .relative()
            .bg(colors::bg4())
            .child(if rtl {
                line().top_0().left_0().w(px(hairline)).h_full()
            } else {
                line().top_0().right_0().w(px(hairline)).h_full()
            })
            .child(line().left_0().bottom_0().h(px(hairline)).w_full())
            .child(mark)
    }

    /// A row or column header that selects its line when clicked, with a
    /// grab area on its far edge for resizing the line and a bar on the
    /// edges beside hidden lines.
    fn line_header(&self, line: Line, active: bool, cx: &mut Context<Self>) -> Div {
        let (header_w, header_h) = self.header_size();
        let (label, size, axis, index) = match line {
            Line::Column(col) => (
                self.state.column_heading(col),
                (self.state.col_width(col), header_h),
                Axis::Cols,
                col,
            ),
            Line::Row(row) => (
                (row + 1).to_string(),
                (header_w, self.state.row_height(row)),
                Axis::Rows,
                row,
            ),
        };
        let (hidden_before, hidden_after) = self.state.hidden_beside(axis, index);
        // A column's edge towards the one before it is its right one on
        // a right-to-left sheet.
        let rtl = self.state.right_to_left();
        let mark = |before: bool| {
            let mark = div().absolute().bg(colors::fg4());
            let near = match line {
                Line::Column(_) => before != rtl,
                Line::Row(_) => before,
            };
            match (line, near) {
                (Line::Column(_), true) => mark.top_0().left_0().w(px(HIDDEN_MARK_W)).h_full(),
                (Line::Column(_), false) => mark.top_0().right_0().w(px(HIDDEN_MARK_W)).h_full(),
                (Line::Row(_), true) => mark.left_0().top_0().h(px(HIDDEN_MARK_W)).w_full(),
                (Line::Row(_), false) => mark.left_0().bottom_0().h(px(HIDDEN_MARK_W)).w_full(),
            }
        };
        let header = Self::header(label, size, active, matches!(line, Line::Column(_)), rtl)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.header_mouse_down(line, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.header_context_menu(line, event, window, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |this, event, window, cx| {
                this.header_mouse_move(line, event, window, cx);
            }));
        // The handle on an edge is half in each header: the half over
        // this header's far edge, and over its near edge the half that
        // resizes the line drawn before it. Each is this header's child,
        // so it takes the press before the header under it does.
        let handle = |line: Line, leading: bool| {
            let handle = div().absolute().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.resize_mouse_down(line, event, window, cx)
                }),
            );
            let half = px(RESIZE_HANDLE_W / 2.);
            match line {
                Line::Column(_) => {
                    let handle = if leading != rtl {
                        handle.left_0()
                    } else {
                        handle.right_0()
                    };
                    handle
                        .top_0()
                        .w(half)
                        .h_full()
                        .cursor(CursorStyle::ResizeColumn)
                }
                Line::Row(_) => {
                    let handle = if leading {
                        handle.top_0()
                    } else {
                        handle.bottom_0()
                    };
                    handle
                        .left_0()
                        .h(half)
                        .w_full()
                        .cursor(CursorStyle::ResizeRow)
                }
            }
        };
        let before = self.state.drawn_before(axis, index).map(|l| match line {
            Line::Column(_) => Line::Column(l),
            Line::Row(_) => Line::Row(l),
        });
        header
            .children(hidden_before.then(|| mark(true)))
            .children(hidden_after.then(|| mark(false)))
            .child(handle(line, false))
            .children(before.map(|before| handle(before, true)))
    }

    fn render_cell(
        &self,
        cell: CellRef,
        layout: CellLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let at = cell;
        let is_active = cell == self.state.active();
        let linked = self.state.link_target(cell).is_some();
        let style = self.sided(cell, links::link_look(self.state.style_at(cell), linked));
        // A merged cell is drawn over its cells (see `merge_layer`); they
        // pass clicks on to it. Data bars and icons are not drawn under it.
        let merge = self.state.merge_at(cell);
        let target = merge.map_or(cell, |m| m.start);
        let editing = is_active && self.state.editor().is_some() && !self.state.editing_away();
        let (extras, hide_value) = match editing || merge.is_some() {
            false => self.conditional_extras(cell),
            true => (Vec::new(), false),
        };

        let row_h = self.state.row_height(cell.row);
        // The cell's fill, gridlines and shading are painted under it by
        // the canvas (see `plain.rs`), so its text is placed in the whole
        // cell, as the canvas places a plain cell's.
        let base = div()
            .w(px(self.state.col_width(cell.col)))
            .h(px(row_h))
            .flex_none()
            .flex()
            .when(linked, |d| d.cursor_pointer())
            .relative()
            .children(extras)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| {
                    this.cell_mouse_down(target, event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.cell_right_mouse_down(target, event, window, cx)
                }),
            )
            .on_mouse_move(cx.listener(move |this, event, window, cx| {
                this.cell_mouse_move(target, event, window, cx)
            }));
        if merge.is_some() {
            return base;
        }

        // The entry itself is drawn over the cell (see `editor_overlay`),
        // so it can grow past the cell's edges. Turned text is painted
        // with the row's (see `turned.rs`).
        if editing || style.turn() != zcel_core::Rotation::None {
            return base;
        }

        let Some(value) = self.shown_value(cell).filter(|_| !hide_value) else {
            return base;
        };
        let value = &*value;
        if layout.spill.is_some() {
            // Drawn by the row on top of its neighbours; see `render_grid`.
            return base;
        }
        let room = self.state.col_width(cell.col) - crate::state::CELL_CHROME;
        let system = self.state.book.date_system();
        let format = self.state.shown_format(cell);
        let rendered = self.rendered(cell, value, format.as_ref());
        let text = match value {
            // A number that does not fit shows as `###`, unless the cell
            // shrinks its text to fit instead.
            CellValue::Number(n) if !style.shrink => {
                fit_number(*n, format.as_ref(), system, &style, room, window)
            }
            CellValue::Number(n) => match &format {
                Some(format) => format.format_in(*n, system),
                None => format_general(*n),
            },
            other => self.state.value_text(other),
        };
        let fill = rendered
            .as_ref()
            .filter(|r| r.text == text)
            .and_then(|r| r.fill);
        let style = self.inked(cell, style, rendered.as_ref());
        let wraps = style.wraps() && matches!(value, CellValue::Text(_));
        let shrunk = (style.shrink && !wraps)
            .then(|| styling::shrunk_font_size(window, &text, &style, room))
            .flatten();
        let cell = styling::styled_text(styling::aligned(base, &style, value), &style)
            .overflow_hidden()
            .when_some(shrunk, |d, size| d.text_size(px(size)));
        if let Some((at, fill_char)) = fill
            && !wraps
        {
            // The fill repeats across whatever width the two ends leave.
            let (left, right) = text.split_at(at);
            let filler: String = std::iter::repeat_n(fill_char, 64).collect();
            return cell.whitespace_nowrap().child(
                div()
                    .flex()
                    .w_full()
                    .child(SharedString::from(left.to_owned()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(SharedString::from(filler)),
                    )
                    .child(SharedString::from(right.to_owned())),
            );
        }
        // Text in runs draws each run in its own font.
        if let Some(rich) = self.shown_rich(at) {
            return if wraps {
                // Wrapped as the row's height was measured: at the width
                // of the cell, or of the cells merged with it.
                let width = match self.state.merge_at(at) {
                    Some(m) => self.state.col_span(m.start.col, m.end.col + 1),
                    None => self.state.col_width(at.col),
                } - crate::state::CELL_CHROME;
                cell.child(
                    styling::wrapped_block(&style, value)
                        .child(rich::rich_block(&rich, &style, width, window)),
                )
            } else {
                cell.child(rich::rich_line(&rich, &style))
            };
        }
        let text = SharedString::from(text);
        if wraps {
            cell.child(styling::wrapped_block(&style, value).child(text))
        } else {
            cell.whitespace_nowrap().child(text)
        }
    }

    /// A cell's value as the sheet shows it: in Show Formulas mode, what
    /// was typed into the cell, as text (so General alignment puts it on
    /// the left and no number format applies, as in Excel). A number in
    /// a cell with the Text format is text too, shown as typed.
    pub(crate) fn shown_value(&self, cell: CellRef) -> Option<Cow<'_, CellValue>> {
        if self.state.show_formulas() {
            let input = self.state.formula_in_cell(cell)?;
            return Some(Cow::Owned(CellValue::Text(input)));
        }
        let value = self.state.value(cell)?;
        if matches!(value, CellValue::Bool(_)) && self.state.checkbox(cell).is_some() {
            // The box is painted over the cell (see `checkboxes.rs`).
            return Some(Cow::Owned(CellValue::Text(String::new())));
        }
        if self.state.book.hides_zero(self.state.sheet(), cell) {
            // Shown empty, though not an empty cell to its neighbours.
            return Some(Cow::Owned(CellValue::Text(String::new())));
        }
        Some(match (value, self.state.shown_format(cell)) {
            (CellValue::Number(n), Some(f)) if f.is_text() => {
                Cow::Owned(CellValue::Text(format_general(*n)))
            }
            // Text shows inside its format's text section.
            (CellValue::Text(t), Some(f)) => match f.render_text(t) {
                Some(rendered) => Cow::Owned(CellValue::Text(rendered.text)),
                None => Cow::Borrowed(value),
            },
            _ => Cow::Borrowed(value),
        })
    }

    /// What the number format a cell shows in makes of its value, for what
    /// it adds beyond the text: a `*x` fill and a `[Red]`-style colour.
    /// `shown` is the value as [`Self::shown_value`] gives it.
    pub(crate) fn rendered(
        &self,
        cell: CellRef,
        shown: &CellValue,
        format: Option<&NumberFormat>,
    ) -> Option<zcel_core::Rendered> {
        match (shown, self.state.value(cell)?) {
            (CellValue::Number(n), _) => Some(format?.render(*n, self.state.book.date_system())),
            (CellValue::Text(_), CellValue::Text(t)) if !self.state.show_formulas() => {
                format?.render_text(t)
            }
            _ => None,
        }
    }

    /// `style` with the text in the colour of its number format's section,
    /// where that shows.
    pub(crate) fn inked(
        &self,
        cell: CellRef,
        mut style: CellStyle,
        rendered: Option<&zcel_core::Rendered>,
    ) -> CellStyle {
        let section = rendered.and_then(|r| r.color);
        style.font_color = self.state.text_color(cell, style.font_color, section);
        style
    }

    /// What a cell drawn over its neighbours shows, its home `home_width`
    /// pixels wide: a number as its format and that room say.
    fn spilled_text(
        &self,
        cell: CellRef,
        value: &CellValue,
        style: &CellStyle,
        home_width: f32,
        window: &Window,
    ) -> String {
        match value {
            CellValue::Number(n) => fit_number(
                *n,
                self.state.shown_format(cell).as_ref(),
                self.state.book.date_system(),
                style,
                home_width - crate::state::CELL_CHROME,
                window,
            ),
            other => self.state.value_text(other),
        }
    }

    /// The columns on screen in runs: the frozen ones and the scrolling
    /// ones, together while no column is scrolled away. Hidden columns
    /// take no space, and headers keep the real letters. Text spills over
    /// empty cells within its own run (see `run_on.rs`).
    fn column_runs(&self, grid_w: f32) -> Vec<Vec<u32>> {
        let frozen = self.state.frozen().cols;
        let mut runs = [
            (0..frozen)
                .filter(|col| !self.state.is_col_hidden(*col))
                .take_while(|col| self.state.col_offset(*col) < grid_w)
                .collect::<Vec<u32>>(),
            self.state
                .cols_on_screen(grid_w - self.state.frozen_width()),
        ];
        if self.state.origin().col <= frozen {
            let [first, rest] = &mut runs;
            first.append(rest);
        }
        // In Page Layout view a page's columns are a run of their own.
        runs.into_iter()
            .flat_map(|run| self.state.page_runs(Axis::Cols, run))
            .collect()
    }

    fn render_grid(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Columns are counted in the widest digit of the book's default
        // font and rows are as tall as a line of it, as it is drawn here.
        self.state
            .set_font_metrics(styling::book_font_metrics(), window.scale_factor());
        if self.state.on_chart_sheet() {
            let height = f32::from(window.viewport_size().height)
                - self.grid_top()
                - STATUS_H
                - tabs::TAB_BAR_H;
            let room = (self.sheet_width(window), height);
            return self.render_chart_sheet(room, window, cx);
        }
        let viewport = window.viewport_size();
        let grid_h = f32::from(viewport.height)
            - self.formula_bar_top()
            - self.bar_height()
            - STATUS_H
            - self.state.header_height()
            - tabs::TAB_BAR_H
            - self.notes.height()
            - self.conditional.height();
        // Pivot tables just worked out have their columns fitted.
        if self
            .state
            .fit_pivots(|text, style| styling::styled_text_width(window, text, style))
        {
            self.sync_siblings(cx);
        }
        // So do columns too narrow for a number just entered in them.
        if self
            .state
            .widen_for_entries(|n, format, system, style, room| {
                entry_width(n, format, system, style, room, window)
            })
        {
            self.sync_siblings(cx);
        }
        // Linked pictures show what their cells do now.
        if self.state.redraw_linked_pictures() {
            cx.notify();
        }
        // The outline bars, where the sheet has groups, lie outside the
        // grid: left of the row headers and above the column headers.
        let (bar_w, bar_h) = self.outline_gutter();
        let grid_h = grid_h - bar_h;
        // The row headers are as wide as the last row on screen needs,
        // which the cell area's height decides, and take their width off
        // the cells'.
        // The sheet has the window's width less the task pane's.
        let sheet_w = self.sheet_width(window) - bar_w;
        let grid_w = sheet_w - self.state.header_width() - SCROLL_BAR;
        self.state.set_viewport(grid_h, grid_w);
        self.state.fit_row_header();
        let grid_w = sheet_w - self.state.header_width() - SCROLL_BAR;
        self.state.set_viewport(grid_h, grid_w);
        // Rows whose text wraps take the height that text needs.
        let formulas = self.state.show_formulas();
        self.state.fit_rows(
            |text, style, width| styling::wrapped_height(window, text, style, width),
            |runs, style, width| {
                (!formulas).then(|| {
                    rich::rich_height(runs, style, width, &mut rich::WindowMeasure(window))
                })
            },
            |text, runs, style, col| turned::fitted_points(window, text, runs, style, col),
        );
        self.refresh_break_preview();
        self.refresh_page_layout(window, cx);
        let grid = match self.state.split() {
            None => self
                .render_grid_area(None, window, cx)
                .flex_1()
                .into_any_element(),
            Some(split) => self.render_split(split, window, cx).into_any_element(),
        };
        let grid = self.with_rulers(grid, cx);
        self.with_outline_bars(grid, cx)
    }

    /// The stretch of the cell area, `grid_w` wide, that what is in the
    /// columns `run` may draw in, and whether it scrolls: the frozen
    /// columns' or the scrolling ones' when some are scrolled away between
    /// them, and a page's in Page Layout view.
    fn run_clip(&self, run: &[u32], grid_w: f32) -> ((f32, f32), bool) {
        let (Some(&first), Some(&last)) = (run.first(), run.last()) else {
            return ((0., 0.), true);
        };
        let frozen = self.state.frozen().cols;
        let line = self.state.frozen_width().min(grid_w);
        let (from, to, scrolls) = if self.state.in_page_layout() {
            let end = self.state.col_offset(last) + self.state.col_width(last);
            (self.state.col_offset(first), end, true)
        } else if self.state.origin().col <= frozen {
            (0., grid_w, true)
        } else if first < frozen {
            (0., line, false)
        } else {
            (line, grid_w, true)
        };
        let left = self.state.view_x(from, to - from);
        ((left, left + to - from), scrolls)
    }

    /// The headers, cells and everything over them for the pane entered
    /// (`pane`), or for the whole view when it is not split.
    fn render_grid_area(
        &mut self,
        pane: Option<zcel_core::PaneId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let bounds = self.state.pane_bounds(self.state.entered_pane());
        let (grid_w, grid_h) = (self.state.viewport_width(), self.state.viewport_height());
        // Where the cell area starts, from the top of the window.
        let top = self.grid_top() + bounds.top;
        let active = pane.is_none_or(|p| p == self.state.active_pane());
        let frozen = self.state.frozen();
        // Frozen rows first, as many as fit, then the scrolling ones from
        // the origin, the last one partly. Hidden rows take no space;
        // headers keep the real row numbers.
        let mut rows: Vec<u32> = (0..frozen.rows)
            .filter(|row| !self.state.is_row_hidden(*row))
            .take_while(|row| self.state.row_offset(*row) < grid_h)
            .collect();
        rows.extend(
            self.state
                .rows_on_screen(grid_h - self.state.frozen_height()),
        );
        let col_runs = self.column_runs(grid_w);
        let cols: Vec<u32> = col_runs.iter().flatten().copied().collect();
        let paper_layer = self.paper_layer((grid_w, grid_h));
        let page_overlay = self.page_overlay(window, cx);
        let on_paper = paper_layer.is_some();
        let break_lines = self.page_break_lines(&rows, &cols, (grid_w, grid_h));
        let page_numbers = self.page_numbers(&rows, &cols);
        let preview_layer = self.break_preview_layer((grid_w, grid_h), cx);
        let cell_nodes = self.grid_nodes(&rows, &cols, window);
        let focus_layer = self.focus_layer(&rows, &cols);
        // The cells' node ids, known once the tree is built, for the
        // actions a reader asks of them.
        let a11y_ids = a11y::CellIds::default();
        let a11y_actions = self.a11y_actions(a11y_ids.clone(), pane, cx);
        let selection = self.state.selection();
        let (header_w, header_h) = self.header_size();
        let shading = self.shading();
        // On a right-to-left sheet the headers of the rows are past the
        // cells, and the scroll bar before them.
        let rtl = self.state.right_to_left();
        let headers_x = if rtl { header_w + grid_w } else { 0. };

        let corner = self.corner_header().on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, window, cx| {
                window.focus(&this.focus, cx);
                this.update_at_once(cx, GridState::select_all);
            }),
        );
        let column_headers: Vec<_> = cols
            .iter()
            .map(|&col| {
                // Placed one by one, as the rows are.
                self.line_header(Line::Column(col), self.state.col_in_selection(col), cx)
                    .absolute()
                    .top_0()
                    .left(px(header_w + self.state.col_left(col)))
            })
            .collect();
        // The headers' text is Excel's 10 points, in the window's font.
        let header_font = px(tokens::TYPE_TAB.size * self.state.zoom());
        let headings = self.state.show_headings();
        let column_headers = headings.then(|| {
            div()
                .flex()
                .relative()
                .text_size(header_font)
                .when(rtl, |d| d.h(px(header_h)))
                .child(corner.when(rtl, |d| d.absolute().top_0().left(px(headers_x))))
                .children(column_headers)
        });

        let mut body = Vec::with_capacity(rows.len());
        let mut painted: Vec<plain::PlainCell> = Vec::with_capacity(rows.len() * cols.len());
        let mut turned_cells: Vec<turned::TurnedOnGrid> = Vec::new();
        let clips: Vec<((f32, f32), bool)> = col_runs
            .iter()
            .map(|run| self.run_clip(run, grid_w))
            .collect();
        for &row in &rows {
            let header = headings.then(|| {
                self.line_header(Line::Row(row), self.state.row_in_selection(row), cx)
                    .text_size(header_font)
                    .when(rtl, |d| d.absolute().top_0().left(px(headers_x)))
            });
            let mut layout = Vec::with_capacity(cols.len());
            let mut texts = Vec::new();
            for (run, clip) in col_runs.iter().zip(&clips) {
                let (cells, run_on) = self.row_layout(row, run, *clip, window);
                layout.extend(cells);
                texts.extend(run_on);
            }
            // Turned text runs on over the cells beside it, whatever they
            // hold, and hides the gridlines between them.
            let runs: Vec<_> = col_runs
                .iter()
                .zip(&clips)
                .map(|(run, (clip, scrolls))| (run.as_slice(), *clip, *scrolls))
                .collect();
            let turned = self.turned_row(row, &runs, window);
            // A level row, as nearly all are, pays nothing for them.
            let hiding = layout.iter_mut().zip(&cols);
            for (l, col) in hiding.filter(|_| !turned.hides.is_empty()) {
                let left = self.state.col_left(*col);
                let edge = if rtl {
                    left
                } else {
                    left + self.state.col_width(*col)
                };
                l.covered |= turned.hides(edge);
            }
            for (col, left, lean) in &turned.leans_in {
                let of = CellRef::new(row, *col);
                let mut ground = self.cell_ground(of, &CellLayout::default(), &shading);
                (ground.left, ground.lean, ground.shade) = (*left, Some(*lean), None);
                painted.push(ground);
            }
            // Long text runs on into the empty cells beside it, drawn
            // after the cells so selection shading does not hide it. The
            // text sits where it would in its own cell, clipped to the
            // cells it may cover and to its pane.
            let spills: Vec<_> = texts
                .into_iter()
                .map(
                    |run_on::RunOn {
                         col,
                         left,
                         spill,
                         clip,
                     }| {
                        let cell = CellRef::new(row, col);
                        let style = self.shown_style(cell);
                        let text_of = self.shown_value(cell).map(|value| {
                            self.spilled_text(cell, &value, &style, spill.home.1, window)
                        });
                        let format = self.state.shown_format(cell);
                        let rendered = self
                            .shown_value(cell)
                            .and_then(|value| self.rendered(cell, &value, format.as_ref()));
                        let style = self.inked(cell, style, rendered.as_ref());
                        // The cells the text is placed in start from the far
                        // side of what it covers on a right-to-left sheet.
                        let home = crate::state::direction::mirrored(
                            rtl,
                            spill.width,
                            spill.home.0,
                            spill.home.1,
                        );
                        let (from, to) = (left.max(clip.0), (left + spill.width).min(clip.1));
                        let x = left - from
                            + home
                            + styling::text_x(&style, spill.home.1, spill.text_width);
                        let text = div()
                            .absolute()
                            .top_0()
                            .left(px(x))
                            // A little slack, in case drawing is wider than
                            // measuring.
                            .w(px(spill.text_width + 1.))
                            .h(px(self.state.row_height(row)))
                            .flex()
                            .whitespace_nowrap();
                        let text = match self.shown_rich(cell) {
                            Some(rich) => text.child(rich::rich_line(&rich, &style)),
                            None => text.child(SharedString::from(text_of.unwrap_or_default())),
                        };
                        div()
                            .absolute()
                            .top_0()
                            .left(px(header_w + from))
                            .w(px((to - from).max(0.)))
                            .h(px(self.state.row_height(row)))
                            .overflow_hidden()
                            .child(styling::styled_text(
                                styling::v_aligned(text, &style),
                                &style,
                            ))
                    },
                )
                .collect();
            // Plain cells are painted by the canvas under the rows; a
            // run of them is one blank element here (see `plain.rs`).
            let mut cells: Vec<gpui::AnyElement> = Vec::new();
            let mut run = plain::Run::new();
            let first_painted = painted.len();
            for (col, layout) in cols.iter().copied().zip(layout) {
                let cell = CellRef::new(row, col);
                match self.plain_cell(cell, &layout, &shading, window) {
                    Some(plain) => {
                        let (left, right) = plain.span(header_w);
                        run.push((col, left, right));
                        painted.push(plain);
                    }
                    None => {
                        if !run.is_empty() {
                            let run = std::mem::take(&mut run);
                            cells.push(self.plain_run(row, run, cx).into_any_element());
                        }
                        painted.push(self.cell_ground(cell, &layout, &shading));
                        cells.push(
                            div()
                                .absolute()
                                .top_0()
                                .left(px(header_w + self.state.col_left(col)))
                                .child(self.render_cell(cell, layout, window, cx))
                                .into_any_element(),
                        );
                    }
                }
            }
            if !run.is_empty() {
                cells.push(self.plain_run(row, run, cx).into_any_element());
            }
            // Every cell of the row has its ground, in order.
            if !turned.leans.is_empty() {
                for (ground, col) in painted[first_painted..].iter_mut().zip(&cols) {
                    ground.lean = turned.leans.get(col).copied();
                }
            }
            let borders = self.border_lines(row, &cols, &turned);
            turned_cells.extend(turned.cells);
            body.push(
                // Each row stands where the state has it: one under the
                // other, their heights would each be rounded to the
                // screen's pixels and the rows drift off the gridlines
                // at zooms where a row is no whole number of them.
                div()
                    .absolute()
                    .left_0()
                    .top(px(header_h + self.state.row_offset(row)))
                    .w_full()
                    .h(px(self.state.row_height(row)))
                    .flex()
                    .children(header)
                    .children(cells)
                    .children(spills)
                    .children(borders)
                    .children(self.filter_buttons(row, &cols, cx))
                    .children(self.pivot_filter_buttons(row, &cols, cx))
                    .children(self.pivot_heading_buttons(row, &cols, cx))
                    .children(self.pivot_drill_buttons(row, &cols, cx)),
            );
        }

        let checkbox_layer = self.checkbox_layer(&rows, &cols);
        let picture_layer = self.cell_picture_layer(&rows, &cols);
        let background_layer = self.background_layer(&rows, &cols, (header_w, header_h));
        let sparkline_layer = self.sparkline_layer((grid_w, grid_h));
        let drawing_layer = self.drawing_layer((grid_w, grid_h), window, cx);
        // Dashed outlines float above the cells, clipped to the cell area.
        let fill_target = match self.drag {
            Drag::Fill { target, .. } if target != selection => Some(target),
            Drag::Move {
                target,
                place: cell_helpers::Place::On,
                ..
            } if target != selection => Some(target),
            Drag::TableResize { target, .. } => Some(target),
            _ => None,
        };
        // The array spilling over the active cell gets a thin outline.
        let sheet = self.state.sheet();
        let references = self
            .state
            .reference_highlights()
            .into_iter()
            .filter(|r| r.sheet == Some(sheet))
            .map(|r| {
                let look = (
                    sheet_look::ref_color(r.index),
                    panes::Outline::Reference(r.index),
                );
                (Some(r.range), look)
            });
        // The selection's border lies under the outlines that move over
        // it; while a cell is edited the entry's own border stands for it.
        let frame =
            (self.state.editor().is_none() || self.state.editing_away()).then_some(selection);
        // Several areas have each a thin line round it in place of the
        // border, and so has the active cell; the cells a Ctrl+drag is
        // taking out are outlined as it goes.
        let several = self.state.several_areas();
        // Excel's line round an area is the gridline there with the
        // selection's fill over it (`#AFAFAF` on a white sheet); the
        // active cell's is the selection's green.
        let area_look = (
            colors::selected_over(colors::grid_line()),
            panes::Outline::Area,
        );
        let active_look = (colors::grid_selection(), panes::Outline::Area);
        let areas: Vec<_> = if several && frame.is_some() {
            let active = self.state.active();
            let active = self
                .state
                .merge_at(active)
                .unwrap_or(CellRange::single(active));
            let all = self.state.areas().into_iter();
            all.map(|area| (Some(area), area_look))
                .chain([(Some(active), active_look)])
                .collect()
        } else {
            Vec::new()
        };
        let removing = (
            self.state.removing_range(),
            (colors::fg3(), panes::Outline::Dashed),
        );
        let frame = frame.filter(|_| !several);
        let clips = self.state.clip_ranges().into_iter().skip(1);
        let clips = clips.map(|r| (Some(r), (colors::grid_selection(), panes::Outline::Dashed)));
        // What the box of a dialog names.
        let picked = self.picked_ranges().into_iter();
        let picked = picked.map(|r| (Some(r), (colors::point(), panes::Outline::Dashed)));
        let outlines = [
            (frame, (colors::grid_selection(), panes::Outline::Frame)),
            (
                self.state.spill_range(),
                (sheet_look::spill_line(), panes::Outline::Spill),
            ),
            (
                self.state.clip_range(),
                (colors::grid_selection(), panes::Outline::Dashed),
            ),
            (
                self.state.painter_range(),
                (colors::grid_selection(), panes::Outline::Dashed),
            ),
            (
                self.state.point_range(),
                (colors::point(), panes::Outline::Dashed),
            ),
            (fill_target, (colors::fg3(), panes::Outline::Dashed)),
        ]
        .into_iter()
        .chain(areas)
        .chain(clips)
        .chain(picked)
        .chain([removing])
        .chain(references)
        .filter_map(|(range, look)| Some((range?, look)))
        // In Page Layout view a range is outlined page by page.
        .flat_map(|(range, look)| {
            let parts = self.state.page_parts(range).into_iter();
            parts.map(move |part| (part, look))
        })
        .flat_map(|(range, look)| self.outlines(range, look, (grid_w, grid_h)));
        // Several areas have no fill handle, as in Excel.
        let fill_handle = (!several)
            .then(|| self.fill_handle(selection, (grid_w, grid_h), cx))
            .flatten();
        let helper_button = match active {
            true => self.helper_button((grid_w, grid_h), cx),
            false => None,
        };
        let outline_over = SELECTION_BORDER * styling::hairline();
        let on_scroll = cx.listener(move |this, event, window, cx| match pane {
            // The wheel scrolls the pane under the pointer.
            Some(pane) => {
                let was = this.state.entered_pane();
                this.state.enter_pane(pane);
                this.on_scroll(event, window, cx);
                this.state.enter_pane(was);
            }
            None => this.on_scroll(event, window, cx),
        });
        // Everything but the scroll bar, placed so that the cell area
        // starts the row headers' width in (see `direction_shift`).
        let inner = div()
            .absolute()
            .top_0()
            .left(px(self.direction_shift()))
            .size_full()
            .flex()
            .flex_col()
            .children(paper_layer)
            .children(background_layer)
            .child(plain::plain_layer(
                painted,
                turned_cells,
                (header_w, header_h),
                move |origin, window, cx| {
                    break_preview::paint_numbers(&page_numbers, origin, window, cx);
                },
            ))
            .children(column_headers)
            // Under the row headers, whose heights are rounded to the
            // screen's pixels and may leave one between them.
            .when(headings, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(headers_x))
                        .top(px(header_h))
                        .w(px(header_w))
                        .h_full()
                        .bg(colors::bg4()),
                )
            })
            .children(body)
            .children(self.merge_layer((grid_w, grid_h), window))
            .children(self.split_lines((grid_w, grid_h)))
            .child(
                div()
                    .absolute()
                    .top(px(header_h))
                    .left(px(header_w))
                    .size_full()
                    .overflow_hidden()
                    .children(focus_layer),
            )
            // The outlines lie over the cell area and the headers' edge
            // towards it, where the border of a selection in the first
            // row or column is drawn.
            .child(
                div()
                    .absolute()
                    .top(px(header_h - outline_over))
                    .left(px(header_w - outline_over))
                    .size_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .absolute()
                            .top(px(outline_over))
                            .left(px(outline_over))
                            .size_full()
                            .children(outlines),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(header_h))
                    .left(px(header_w))
                    .size_full()
                    .overflow_hidden()
                    .when(active, |d| d.child(self.text_layer(Surface::Grid, cx)))
                    .children(checkbox_layer)
                    .children(picture_layer)
                    .children(sparkline_layer)
                    // On the cells, so under what is drawn over them.
                    .children(self.table_handles((grid_w, grid_h), cx))
                    .children(fill_handle)
                    .children(drawing_layer)
                    .children(self.new_shape_layer())
                    .children(self.objects_layer())
                    .children(break_lines)
                    .children(preview_layer)
                    .children(page_overlay)
                    .children(self.margin_guide())
                    .children(self.editor_overlay(window, cx))
                    .children(self.validation_marks((grid_w, grid_h), cx))
                    .children(self.error_marks((grid_w, grid_h)))
                    .children(self.note_marks((grid_w, grid_h), cx))
                    .children(self.trace_layer((grid_w, grid_h)))
                    .children(self.totals_button((grid_w, grid_h), cx))
                    .children(self.error_button((grid_w, grid_h), cx))
                    .children(self.insertion_line().filter(|_| active))
                    .children(helper_button),
            );

        div()
            // The grid in the accessibility tree, its cells pushed as
            // nodes of their own (see `a11y.rs`).
            .id(("grid", pane.map_or(0, |p| p as usize + 1)))
            // The sheet has its own colours and its own text size, not
            // the interface's.
            .bg(if on_paper {
                colors::bg4()
            } else {
                colors::cell_bg()
            })
            .text_color(colors::cell_text())
            .text_size(px(styling::font_px(&CellStyle::default())))
            .line_height(px(styling::line_px(&CellStyle::default())))
            .role(gpui::Role::Grid)
            .aria_label(self.state.book.sheet_name(sheet).to_string())
            // While the grid holds the keyboard (`keyboard.rs`).
            .when(active && keyboard::claim(), |d| d.aria_active_descendant())
            .a11y_synthetic_children(move |builder| {
                *a11y_ids.borrow_mut() = cell_nodes.push(builder)
            })
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_scroll(on_scroll)
            .child(a11y_actions)
            .child(inner)
            // Beside the cells, over what of the last column and row
            // runs under them. Panes side by side share the right one's
            // vertical bar, panes one above the other the bottom one's
            // horizontal bar. The vertical bar runs from the top of the
            // column headers down.
            .when(pane.is_none_or(|p| p.is_right()), |d| {
                let len = header_h + grid_h;
                d.child(
                    self.scroll_bar(Axis::Rows, (top, len), cx)
                        .absolute()
                        .top_0()
                        // Before the cells on a right-to-left sheet.
                        .left(px(if rtl { 0. } else { header_w + grid_w })),
                )
            })
    }

    /// The scroll bar along `axis`, [`SCROLL_BAR`] thick and `track.1`
    /// long, for whoever places it: an arrow button at each end that
    /// scrolls a line, and between them a track with a thumb as long a
    /// share of it as the view is of the sheet's used lines (and a margin
    /// past them), dragged to scroll, in a lane that pages when clicked.
    /// `track.0` is where the bar starts in the window along the axis,
    /// which the drag is measured from.
    ///
    /// The grid places the vertical bar to the right of the cells; the
    /// horizontal one is in the sheet-tab bar, as in Excel (`h_scroll.rs`).
    pub(crate) fn scroll_bar(
        &self,
        axis: Axis,
        track: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (bar, dragging) = self.shown_scroll_bar(axis);
        let lane_track = scroll_lane(track);
        let (offset, len) = bar.thumb(lane_track.1, THUMB_MIN);
        let inset = (SCROLL_BAR - SCROLL_THUMB) / 2.;
        let down = axis == Axis::Rows;
        // On a right-to-left sheet the bar across runs that way too: its
        // thumb starts at the right, as Excel's does.
        let turned = !down && self.state.right_to_left();
        let along = move |pointer: f32| lane_along(turned, lane_track, pointer);
        let thumb = div()
            .absolute()
            .radius_circular()
            .bg(colors::scroll_thumb())
            .hover(|d| d.bg(colors::fg3()))
            .when(dragging, |d| d.bg(colors::fg3()))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let pointer = match axis {
                        Axis::Rows => f32::from(event.position.y),
                        Axis::Cols => f32::from(event.position.x),
                    };
                    this.drag = Drag::Scroll {
                        axis,
                        pane: this.state.entered_pane(),
                        bar,
                        track: lane_track,
                        grab: along(pointer) - offset,
                    };
                    cx.notify();
                }),
            );
        let thumb = if down {
            thumb
                .top(px(offset))
                .left(px(inset))
                .w(px(SCROLL_THUMB))
                .h(px(len))
        } else {
            let left = crate::state::direction::mirrored(turned, lane_track.1, offset, len);
            thumb
                .left(px(left))
                .top(px(inset))
                .h(px(SCROLL_THUMB))
                .w(px(len))
        };
        let groove = div()
            .absolute()
            .radius_circular()
            .bg(colors::scroll_track());
        let groove = if down {
            groove.top_0().left(px(inset)).w(px(SCROLL_THUMB)).h_full()
        } else {
            groove.left_0().top(px(inset)).h(px(SCROLL_THUMB)).w_full()
        };
        let lane = div()
            .relative()
            .flex_none()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // Pressing the lane pages towards the press, and goes
                    // on paging while held until the thumb gets there.
                    let pointer = match axis {
                        Axis::Rows => f32::from(event.position.y),
                        Axis::Cols => f32::from(event.position.x),
                    };
                    if let Some(by) = lane_page(bar, lane_track.1, along(pointer)) {
                        let lane = Some((0., lane_track.1, along(pointer)));
                        this.start_scroll_repeat(axis, by, lane, window, cx);
                    }
                }),
            )
            .child(groove)
            .child(thumb)
            // The thumb follows the pointer off the bar, which is too thin
            // to stay on, as Excel's does.
            .when(dragging, |d| {
                d.child(pointer_capture(cx, |this, position, cx| {
                    this.drag_scroll(position, cx);
                }))
            });
        let lane = if down {
            lane.w(px(SCROLL_BAR)).h(px(lane_track.1))
        } else {
            lane.h(px(SCROLL_BAR)).w(px(lane_track.1))
        };
        let (name, back, forth) = if down {
            ("Vertical scroll bar", "Scroll up", "Scroll down")
        } else if turned {
            ("Horizontal scroll bar", "Scroll right", "Scroll left")
        } else {
            ("Horizontal scroll bar", "Scroll left", "Scroll right")
        };
        let at_start = bar.origin <= bar.first;
        let el = a11y_shell::Access::new(gpui::Role::ScrollBar, name)
            .value((bar.origin + 1).to_string())
            .apply(div().id(name))
            .flex()
            .flex_none()
            .bg(colors::bg4())
            .occlude()
            // Occluding, the bar keeps the root's move and release from
            // what is under it: take them here, so a held button stops and
            // a thumb follows the pointer along the bar.
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    this.end_drag((event.modifiers.control, event.modifiers.alt), cx);
                }),
            )
            .when(turned, |d| d.flex_row_reverse())
            .child(self.scroll_arrow(axis, false, back, at_start, cx))
            .child(lane)
            .child(self.scroll_arrow(axis, true, forth, false, cx));
        if down {
            el.flex_col().w(px(SCROLL_BAR)).h(px(track.1))
        } else {
            el.h(px(SCROLL_BAR)).w(px(track.1))
        }
    }

    /// The scroll bar along `axis` as the pane entered shows it, and
    /// whether its thumb is being dragged. While it is, the bar keeps the
    /// reach it had when the drag began, which the drag maps the pointer
    /// by: otherwise it would grow as the view went past the used range,
    /// and the thumb would shrink away from under the pointer.
    fn shown_scroll_bar(&self, axis: Axis) -> (ScrollBar, bool) {
        let live = self.state.scroll_bar(axis);
        let pane = self.state.entered_pane();
        match self.drag {
            Drag::Scroll {
                axis: a,
                pane: p,
                bar,
                ..
            } if a == axis && p == pane => (
                ScrollBar {
                    origin: live.origin,
                    ..bar
                },
                true,
            ),
            _ => (live, false),
        }
    }

    /// The button at an end of the scroll bar along `axis`, which scrolls
    /// one line `forth` or back: a triangle pointing the way it scrolls.
    fn scroll_arrow(
        &self,
        axis: Axis,
        forth: bool,
        name: &'static str,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let color = colors::scroll_thumb();
        let down = axis == Axis::Rows;
        // The arrow points the way its button is from the lane.
        let points_forth = forth != (!down && self.state.right_to_left());
        let mark = gpui::canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                // The triangle's base is the mark's side and its height
                // half of that, as a scroll bar's arrow is drawn.
                let (x0, y0) = (b.origin.x, b.origin.y);
                let (w, h) = (b.size.width, b.size.height);
                let points = match (down, points_forth) {
                    (true, false) => [(w / 2., h / 4.), (w, h * 0.75), (px(0.), h * 0.75)],
                    (true, true) => [(px(0.), h / 4.), (w, h / 4.), (w / 2., h * 0.75)],
                    (false, false) => [(w / 4., h / 2.), (w * 0.75, px(0.)), (w * 0.75, h)],
                    (false, true) => [(w / 4., px(0.)), (w * 0.75, h / 2.), (w / 4., h)],
                };
                let mut path = gpui::PathBuilder::fill();
                path.move_to(gpui::point(x0 + points[0].0, y0 + points[0].1));
                path.line_to(gpui::point(x0 + points[1].0, y0 + points[1].1));
                path.line_to(gpui::point(x0 + points[2].0, y0 + points[2].1));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .size(px(SCROLL_ARROW));
        a11y_shell::Access::new(gpui::Role::Button, name)
            .disabled(disabled)
            .apply(div().id(name))
            .size(px(SCROLL_BAR))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .hover(|d| d.bg(colors::bg1_hover()))
            .child(mark)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let by = if forth { 1 } else { -1 };
                    this.start_scroll_repeat(axis, by, None, window, cx);
                }),
            )
    }

    /// Scrolls `by` lines along `axis` now and, while the press lasts
    /// (see [`Drag::Repeat`]), again after [`REPEAT_DELAY`] and every
    /// [`REPEAT_EVERY`] after that.
    fn start_scroll_repeat(
        &mut self,
        axis: Axis,
        by: i64,
        lane: Option<(f32, f32, f32)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drag = Drag::Repeat { axis, by, lane };
        self.repeat_scroll(cx);
        let timer = cx.background_executor().clone();
        // Replacing the task drops, and so stops, one before it.
        self.scroll_repeat = Some(cx.spawn_in(window, async move |this, cx| {
            timer.timer(REPEAT_DELAY).await;
            while this
                .update(cx, |wb, cx| wb.repeat_scroll(cx))
                .unwrap_or(false)
            {
                timer.timer(REPEAT_EVERY).await;
            }
        }));
    }

    /// One step of a held scroll bar: false once the press is over, the
    /// thumb has reached the pointer in the lane, or the view cannot go
    /// further.
    fn repeat_scroll(&mut self, cx: &mut Context<Self>) -> bool {
        let Drag::Repeat { axis, by, lane } = self.drag else {
            return false;
        };
        if let Some((start, len, pointer)) = lane {
            let bar = self.state.scroll_bar(axis);
            if lane_page(bar, len, pointer - start).map(i64::signum) != Some(by.signum()) {
                return false;
            }
        }
        let before = self.state.origin();
        self.update(cx, |s| match axis {
            Axis::Rows => s.scroll_by(by, 0),
            Axis::Cols => s.scroll_by(0, by),
        });
        self.state.origin() != before
    }

    /// The small square at the selection's bottom-right corner, dragged to
    /// fill, or `None` while editing or when the corner is off screen
    /// (including scrolled under the frozen rows or columns).
    fn fill_handle(
        &self,
        selection: CellRange,
        (w, h): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let (corner, origin, frozen) = (selection.end, self.state.origin(), self.state.frozen());
        let under_split = (corner.row >= frozen.rows && corner.row < origin.row)
            || (corner.col >= frozen.cols && corner.col < origin.col);
        // The corner past the selection's last column and row.
        let x = self.state.col_far_edge(corner.col);
        let y = self.row_y(corner.row) + self.state.shown_row_height(corner.row);
        if self.state.editor().is_some()
            || under_split
            || !(0. ..=w).contains(&x)
            || !(0. ..=h).contains(&y)
        {
            return None;
        }
        // Seven device pixels square, centred on the corner where the
        // selection's border turns, with one device pixel of the sheet's
        // colour along its top and left (`docs/design.md`, 3.7). It sits
        // in the middle of a larger square that takes the press.
        let hairline = styling::hairline();
        let side = FILL_HANDLE * hairline;
        let hit = FILL_HANDLE_HIT.max(side);
        let inset = styling::snap((hit - side) / 2.);
        Some(
            div()
                .absolute()
                .left(px(x - (FILL_HANDLE + 1.) / 2. * hairline - inset))
                .top(px(y - (FILL_HANDLE + 1.) / 2. * hairline - inset))
                .size(px(hit))
                .cursor(CursorStyle::Crosshair)
                .child(
                    div()
                        .absolute()
                        .left(px(inset))
                        .top(px(inset))
                        .size(px(side))
                        .bg(colors::cell_bg())
                        .child(
                            div()
                                .absolute()
                                .left(px(hairline))
                                .top(px(hairline))
                                .size(px(side - hairline))
                                .bg(colors::grid_selection()),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event, window, cx| {
                        this.fill_handle_mouse_down(event, window, cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event, window, cx| {
                        this.fill_handle_mouse_down(event, window, cx);
                        this.helpers.right_drag = matches!(this.drag, Drag::Fill { .. });
                    }),
                ),
        )
    }

    /// Left edge of `col` on screen, relative to the cell area (see
    /// [`GridState::col_left`]): on a right-to-left sheet the columns
    /// after it lie to its left.
    fn col_x(&self, col: u32) -> f32 {
        self.state.col_left(col)
    }

    /// Top edge of `row` on screen, relative to the cell area: frozen rows
    /// first, then the scrolling ones from the origin (see
    /// [`GridState::row_offset`]).
    fn row_y(&self, row: u32) -> f32 {
        self.state.row_offset(row)
    }

    /// The entry being typed, drawn over the active cell (or the merged
    /// cell it anchors) in its font, growing right and down past the cell
    /// as the text needs, as in other spreadsheets. Clicks in it place
    /// the caret, unless a formula is taking a reference.
    fn editor_overlay(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        self.state.editor()?;
        if self.state.editing_away() {
            return None;
        }
        let active = self.state.active();
        if !self.cell_on_screen(active) {
            return None;
        }
        let (w, h) = match self.state.merge_at(active) {
            Some(m) => (
                self.state.col_span(m.start.col, m.end.col),
                self.state.row_span(m.start.row, m.end.row),
            ),
            None => (
                self.state.col_width(active.col),
                self.state.row_height(active.row),
            ),
        };
        // The left edge of the cell, or of the cells merged into it.
        let left = match self.state.merge_at(active) {
            Some(m) => self.state.cols_left(m.start.col, m.end.col).0,
            None => self.col_x(active.col),
        };
        let style = self.state.style_at(active);
        // Text in runs draws each run in its own font, on lines as tall as
        // their tallest run; plain text in the cell's.
        let text = match self.state.editor().and_then(|e| e.buffer.rich_text()) {
            Some(runs) => {
                let line_h = styling::line_px(&style).max(rich::rich_height(
                    &runs,
                    &style,
                    None,
                    &mut rich::WindowMeasure(window),
                ));
                self.text_view(Surface::Cell, line_h, window, cx)
            }
            None => styling::styled_text(
                self.text_view(Surface::Cell, styling::line_px(&style), window, cx),
                &style,
            ),
        };
        // The entry's border lies where the selection's does: on the
        // gridlines around the cell and a device pixel outside them.
        let border = SELECTION_BORDER * styling::hairline();
        let pad = (CELL_PAD - border / 2.).max(0.);
        // The border takes the gridline's pixel off the bottom of the
        // entry's room; the text is moved down by it, to where the cell
        // draws its own.
        let text = div().relative().top(px(styling::hairline())).child(text);
        Some(
            panes::bordered(styling::v_aligned(div().flex(), &style), border)
                .absolute()
                .left(px(left - border))
                .top(px(self.row_y(active.row) - border))
                .min_w(px(w + 1.5 * border))
                .min_h(px(h + 1.5 * border))
                .pl(px(CELL_PAD))
                .pr(px(pad))
                .whitespace_nowrap()
                .bg(colors::cell_bg())
                .border_color(colors::grid_selection())
                .cursor_text()
                .child(text)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        window.focus(&this.focus, cx);
                        if this.state.editing_points() {
                            let extend = event.modifiers.shift;
                            this.update_at_once(cx, |s| s.click(active, extend));
                        } else {
                            this.text_mouse_down(Surface::Cell, event, window, cx);
                        }
                    }),
                ),
        )
    }

    /// The right button pressed on `cell`: on the selection's edge it picks
    /// the cells up, and elsewhere it opens the cells' menu.
    fn cell_right_mouse_down(
        &mut self,
        cell: CellRef,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.begin_right_drag(cell, event, cx) {
            cx.stop_propagation();
            window.focus(&self.focus, cx);
        } else {
            self.cell_context_menu(cell, event, window, cx);
        }
    }

    /// A right-click on `cell`: selects it unless it is in the selection,
    /// then opens the cell menu there.
    fn cell_context_menu(
        &mut self,
        cell: CellRef,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        if let Some(id) = self.drawing_at(event.position) {
            self.drawing_context_menu(id, event.position, cx);
            return;
        }
        if !self.state.in_selection(cell) {
            self.update(cx, |s| s.click(cell, false));
        }
        let has_link = self.state.hyperlink_at(self.state.active()).is_some();
        let [filter, sort, pick, name] = self.by_cell_items();
        let mut items = vec![
            MenuItem::action("Cut", Cut),
            MenuItem::action("Copy", Copy),
            MenuItem::action("Paste", Paste),
            MenuItem::action("Paste Special…", clipboard::PasteSpecialDialog),
            MenuItem::separator(),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Insert Cells".into(),
                items: vec![
                    MenuItem::action("Shift Down", InsertCellsDown),
                    MenuItem::action("Shift Right", InsertCellsRight),
                    MenuItem::action("Entire Rows", InsertRows),
                    MenuItem::action("Entire Columns", InsertColumns),
                ],
            }),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Delete Cells".into(),
                items: vec![
                    MenuItem::action("Shift Up", DeleteCellsUp),
                    MenuItem::action("Shift Left", DeleteCellsLeft),
                    MenuItem::action("Entire Rows", DeleteRows),
                    MenuItem::action("Entire Columns", DeleteColumns),
                ],
            }),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Clear".into(),
                items: vec![
                    MenuItem::action("All", ClearAll),
                    MenuItem::action("Contents", ClearContents),
                    MenuItem::action("Formats", styling::ClearFormatting),
                ],
            }),
            MenuItem::separator(),
            filter,
            sort,
            MenuItem::separator(),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Number Format".into(),
                items: vec![
                    MenuItem::action("General", FormatGeneral),
                    MenuItem::action("Number", FormatNumber),
                    MenuItem::action("Currency", FormatCurrency),
                    MenuItem::action("Percent", FormatPercent),
                    MenuItem::action("Short Date", FormatShortDate),
                    MenuItem::action("Date", excel_keys::DayMonthYearFormat),
                    MenuItem::action("Time", FormatTime),
                ],
            }),
            MenuItem::submenu(Menu {
                disabled: false,
                name: "Format".into(),
                items: styling::menu_items(),
            }),
            MenuItem::separator(),
            format_cells::menu_item(),
            pick,
            MenuItem::separator(),
            name,
            MenuItem::action("Hyperlink…", links::InsertHyperlink),
        ];
        if has_link {
            items.push(MenuItem::action("Remove Hyperlink", links::RemoveHyperlink));
        }
        items.extend(notes::context_items(
            self.state.note_at(self.state.active()),
        ));
        items.extend(cell_pictures::context_items(&self.state));
        items.extend(tables::context_items(&self.state));
        items.extend(pivots::context_items(&self.state));
        items.extend(break_preview::context_items(&self.state));
        self.open_cell_menu(items, event.position, cx);
    }

    /// A right-click on a row or column header: selects the line unless
    /// it is in the selection, then opens the line menu there.
    fn header_context_menu(
        &mut self,
        line: Line,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus, cx);
        let selected = match line {
            Line::Column(col) => self.state.line_selected(Axis::Cols, col),
            Line::Row(row) => self.state.line_selected(Axis::Rows, row),
        };
        if !selected {
            self.update(cx, |s| match line {
                Line::Column(col) => s.select_columns(col, false),
                Line::Row(row) => s.select_rows(row, false),
            });
        }
        let items = match line {
            Line::Row(_) => vec![
                MenuItem::action("Cut", Cut),
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
                MenuItem::separator(),
                MenuItem::action("Insert Rows Above", InsertRows),
                MenuItem::action("Delete Rows", DeleteRows),
                MenuItem::separator(),
                MenuItem::action("Row Height…", sizes::RowHeightDialog),
                MenuItem::action("Hide", HideRows),
                MenuItem::action("Unhide", UnhideRows),
                MenuItem::separator(),
                MenuItem::action("Clear Contents", ClearContents),
            ],
            Line::Column(_) => vec![
                MenuItem::action("Cut", Cut),
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
                MenuItem::separator(),
                MenuItem::action("Insert Columns Left", InsertColumns),
                MenuItem::action("Delete Columns", DeleteColumns),
                MenuItem::separator(),
                MenuItem::action("Column Width…", sizes::ColumnWidthDialog),
                MenuItem::action("Hide", HideColumns),
                MenuItem::action("Unhide", UnhideColumns),
                MenuItem::separator(),
                MenuItem::action("Clear Contents", ClearContents),
            ],
        };
        self.open_menu(items, event.position, cx);
    }
}

macro_rules! handlers {
    ($el:expr, $cx:expr, $run:ident, { $($action:ty => $body:expr),* $(,)? }) => {
        $el$(.on_action($cx.listener(|this, _: &$action, _, cx| this.$run(cx, $body))))*
    };
}

impl Render for Workbook {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        a11y_shell::seen::begin_frame();
        // Who holds the keyboard, decided once before anything is drawn
        // and before the frame takes the ring from the keys: only that
        // part tells a screen reader it has the focus (`keyboard.rs`).
        let owner = self.settle_focus(window, cx);
        keyboard::begin_frame(owner);
        // What a crash in this frame would cost is written by it.
        self.keep_for_crash();
        let in_reach = self.range_pick.takes_cells().then(|| {
            let right = self.sheet_width(window);
            (self.grid_top(), right)
        });
        dialog::begin_frame(&self.dialog_keys, self.title_bar_height(), in_reach);
        // Edits made here outside a command reach the other windows.
        self.sync_siblings(cx);
        self.watch_dialogs(window, cx);
        self.hold_siblings(window, cx);
        theme::set_current(theme::Theme::for_appearance(window.appearance()));
        styling::set_frame(
            self.state.zoom(),
            self.state.book.default_font(),
            window,
            cx,
        );
        let title = self.window_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let edited = self.is_dirty();
        if edited != self.shown_edited {
            window.set_window_edited(edited);
            self.shown_edited = edited;
        }
        self.close_blurred_name_box(window);
        self.settle_title_bar(window, cx);
        self.settle_desk(window, cx);
        self.settle_links(window, cx);
        // For what changed without a command.
        self.settle_calculation(cx);
        self.settle_shell();
        self.sync_chart_styles(window);
        self.sync_smartart_samples(window, cx);
        self.watch_shell_keys(window, cx);
        self.watch_menu_keys(window, cx);
        self.menu.bar_top = self.title_bar_height();
        self.ask_range_password(window, cx);
        self.refresh_stats(window, cx);
        self.settle_quick_analysis(window);
        let started = std::time::Instant::now();
        let grid =
            keyboard::drawing(Part::Grid, || self.render_grid(window, cx)).into_any_element();
        if frames::enabled() {
            self.frame_stats.frame(started.elapsed());
            self.state.scroll_by(1, 0);
            window.request_animation_frame();
        }
        // Unoptimised, every element a function builds has its own room in
        // the function's frame: what the window holds is built in functions
        // of their own, so that no frame grows large on the main thread's
        // stack (`ribbon_view/tests.rs`, the window drawn on a small stack).
        let root = self.root_el(window, cx);
        // A window that waits for another's dialog runs no command at all.
        let root = if self.waits_for_sibling() {
            root
        } else if self.is_calculating() {
            Self::calculating_handlers(root, cx)
        } else {
            self.all_handlers(root, cx)
        };
        self.print_start_up(window, cx);
        let mut layers = Layers::default();
        self.render_bars(&mut layers, window, cx);
        self.render_dialogs(&mut layers, window, cx);
        self.render_shell(&mut layers, window, cx);
        self.end_dialog_frame(window, cx);
        let formula_bar = keyboard::drawing(Part::Entry, || self.render_formula_bar(window, cx))
            .into_any_element();
        let status_bar =
            keyboard::drawing(Part::Shell, || self.render_status_bar(cx)).into_any_element();
        layers.assemble(root, grid, formula_bar, status_bar)
    }
}

/// What the window draws besides the grid, each part an element already:
/// gathered in the order they are drawn, put together in the order they
/// stand in the window.
#[derive(Default)]
struct Layers {
    title_bar: Option<AnyElement>,
    menu_bar: Option<AnyElement>,
    ribbon: Option<AnyElement>,
    /// The note and rule bars, under the formula bar.
    bars: Vec<AnyElement>,
    tabs: Option<AnyElement>,
    dock: Option<AnyElement>,
    system_bar_search: Option<AnyElement>,
    /// What pops up and the dialogs, over the bars.
    over: Vec<AnyElement>,
    rules_panel: Option<AnyElement>,
    /// Find and Replace and Insert Hyperlink, over the rules panel.
    modeless: Vec<AnyElement>,
    /// Over the dialogs: the ribbon's popups, its KeyTips, a menu.
    top: Vec<AnyElement>,
}

impl Layers {
    fn assemble(
        self,
        root: Div,
        grid: AnyElement,
        formula_bar: AnyElement,
        status_bar: AnyElement,
    ) -> Stateful<Div> {
        let tabs = self.tabs.unwrap_or_else(|| div().into_any_element());
        root
            // The focus is here while the grid has the keyboard; with an id
            // and a role it is in the accessibility tree, so the grid can
            // hand the focus on to its active cell (see `a11y.rs`).
            .id("workbook")
            .role(gpui::Role::Group)
            .children(self.title_bar)
            .children(self.menu_bar)
            .children(self.ribbon)
            .child(formula_bar)
            .children(self.bars)
            .child(task_pane::beside(grid, tabs, self.dock))
            .child(status_bar)
            // Over the bars, and under what pops up and the dialogs.
            .children(self.system_bar_search)
            .children(self.over)
            .children(self.top)
    }
}

/// `draw`'s element, if it draws one.
fn layer<E: IntoElement>(draw: impl FnOnce() -> Option<E>) -> Option<AnyElement> {
    draw().map(IntoElement::into_any_element)
}

/// `draw`'s element, if it draws one, added to `to`, entering as
/// `entrance` has it.
fn entering<E: IntoElement>(
    to: &mut Vec<AnyElement>,
    id: &'static str,
    entrance: motion::Entrance,
    draw: impl FnOnce() -> Option<E>,
) {
    to.extend(draw().map(|o| motion::enter(o, id, entrance).into_any_element()));
}

impl Workbook {
    /// The handlers of every command of the window.
    fn all_handlers(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::calculating_handlers(root, cx);
        let root = Self::number_handlers(root, cx);
        let root = Self::early_handlers(root, cx);
        let root = Self::command_handlers(root, cx);
        let root = Self::file_handlers(root, cx);
        self.late_handlers(root, cx)
    }

    /// The commands there are while a calculation is under way.
    fn calculating_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::group_refusals(root, cx);
        let root = Self::shape_keys(root, cx);
        let root = Self::grid_handlers(root, cx);
        let root = Self::entry_handlers(root, cx);
        Self::window_handlers(root, cx)
    }

    /// The window's root, before its handlers.
    fn root_el(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        // The grid has the keyboard, or a menu opened over it, which runs
        // a shortcut pressed (and names the keys of its commands).
        let mut context = gpui::KeyContext::default();
        context.add(CONTEXT);
        let menus = self.menu.focus.as_ref();
        if (self.focus.is_focused(window) || menus.is_some_and(|f| f.is_focused(window)))
            && self.state.editor().is_none()
            && !self.is_held()
        {
            context.add(GRID);
        }
        div()
            .relative()
            .key_context(context)
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(colors::bg4())
            .radius_window(self.window_corners())
            .text_color(colors::fg1())
            .font_family(tokens::interface_font(cx))
            .type_body()
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if event.modifiers.control {
                    this.helpers.ctrl(true);
                }
                this.release_menu_bar(cx);
                this.release_shell(cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.open_dropped(paths, window, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    this.end_drag((event.modifiers.control, event.modifiers.alt), cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                    this.end_right_drag(event.position, window, cx);
                }),
            )
            // Ctrl alone opens Paste Options, not Ctrl with a click, a drag
            // or the wheel.
            .capture_any_mouse_up(cx.listener(|this, event: &gpui::MouseUpEvent, _, _| {
                if event.modifiers.control {
                    this.helpers.ctrl(true);
                }
            }))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, _| {
                if event.modifiers.control {
                    this.helpers.ctrl(true);
                }
            }))
            .on_modifiers_changed(
                cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, _| {
                    if event.modifiers.control {
                        let dragging = this.drag != Drag::None;
                        this.helpers.ctrl(dragging);
                    }
                }),
            )
            // The Format Painter's cursor: the system has no brush.
            .when(self.state.format_painter().is_some(), |d| {
                d.cursor(CursorStyle::Crosshair)
            })
            .when(
                matches!(self.drag, Drag::Fill { .. })
                    || self.shape_tools.draws.is_some()
                    || self.pictures.waits(),
                |d| d.cursor(CursorStyle::Crosshair),
            )
            .when(matches!(self.drag, Drag::TableResize { .. }), |d| {
                d.cursor(CursorStyle::ResizeUpLeftDownRight)
            })
            .when_some(
                match self.drag {
                    Drag::PageBreak { grip, .. } => Some(grip.axis()),
                    Drag::Margin { grip, .. } => Some(grip.axis),
                    _ => None,
                },
                |d, axis| {
                    d.cursor(match axis {
                        Axis::Rows => CursorStyle::ResizeUpDown,
                        Axis::Cols => CursorStyle::ResizeLeftRight,
                    })
                },
            )
            .when(matches!(self.drag, Drag::Move { copy: true, .. }), |d| {
                d.cursor(CursorStyle::DragCopy)
            })
            .when(matches!(self.drag, Drag::Move { copy: false, .. }), |d| {
                d.cursor(CursorStyle::ClosedHand)
            })
            .when(self.on_move_edge && self.drag == Drag::None, |d| {
                d.cursor(CursorStyle::OpenHand)
            })
    }

    fn grid_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        handlers!(root, cx, update_at_once, {
            MoveLeft => |s| s.key_arrow(Direction::Left, false),
            MoveRight => |s| s.key_arrow(Direction::Right, false),
            SelectUp => |s| s.arrow(Direction::Up, true),
            SelectDown => |s| s.arrow(Direction::Down, true),
            SelectLeft => |s| s.key_arrow(Direction::Left, true),
            SelectRight => |s| s.key_arrow(Direction::Right, true),
            JumpUp => |s| text_input::jump(s, Direction::Up, false),
            JumpDown => |s| text_input::jump(s, Direction::Down, false),
            JumpLeft => |s| text_input::jump(s, Direction::Left, false),
            JumpRight => |s| text_input::jump(s, Direction::Right, false),
            JumpSelectUp => |s| text_input::jump(s, Direction::Up, true),
            JumpSelectDown => |s| text_input::jump(s, Direction::Down, true),
            JumpSelectLeft => |s| text_input::jump(s, Direction::Left, true),
            JumpSelectRight => |s| text_input::jump(s, Direction::Right, true),
            Confirm => |s| s.confirm(true),
            ConfirmUp => |s| s.confirm(false),
            ConfirmArray => GridState::confirm_array,
            TabPrev => |s| s.tab(false),
            ToggleAbsolute => GridState::toggle_absolute,
            Backspace => GridState::backspace,
            Delete => GridState::delete,
            PageUp => |s| s.page(false, false),
            PageDown => |s| s.page(true, false),
            SelectPageUp => |s| s.page(false, true),
            SelectPageDown => |s| s.page(true, true),
            GoToEnd => |s| s.go_end(false),
            SelectToEnd => |s| s.go_end(true),
            SelectToStart => GridState::select_to_start,
            FillSelection => GridState::confirm_all,
            ClearAll => GridState::clear_all,
            ClearContents => GridState::clear_contents,
            Home => |s| s.home(false),
            SelectHome => |s| s.home(true),
            End => |s| s.end(false),
            SelectEnd => |s| s.end(true),
            WordLeft => |s| s.word_step(false, false),
            WordRight => |s| s.word_step(true, false),
            SelectWordLeft => |s| s.word_step(false, true),
            SelectWordRight => |s| s.word_step(true, true),
            DeleteWordBack => GridState::delete_word_back,
            GoToStart => GridState::go_home,
            Undo => GridState::undo,
            Redo => GridState::redo,
        })
    }

    fn number_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        handlers!(root, cx, update, {
            FormatGeneral => |s| s.set_number_format(NumberFormat::general()),
            FormatNumber => |s| s.set_number_format(NumberFormat::new("#,##0.00")),
            FormatCurrency => |s| s.set_number_format(NumberFormat::new("$#,##0.00")),
            FormatPercent => |s| s.set_number_format(NumberFormat::new("0%")),
            FormatComma => |s| s.apply_number_style("Comma", COMMA_STYLE),
            FormatAccounting => |s| s.apply_number_style("Currency", ACCOUNTING_STYLE),
            ClearNotes => |s| {
                let _ = s.clear_notes();
            },
            FormatScientific => |s| s.set_number_format(NumberFormat::new("0.00E+00")),
            FormatShortDate => |s| s.set_number_format(NumberFormat::new("m/d/yyyy")),
            FormatTime => |s| s.set_number_format(NumberFormat::new("h:mm:ss")),
            IncreaseDecimal => |s| s.change_decimals(1),
            DecreaseDecimal => |s| s.change_decimals(-1),
        })
    }

    fn early_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::on_drawing_actions(root, cx);
        let root = Self::shape_actions(root, cx);
        let root = Self::format_pane_actions(root, cx);
        let root = Self::picture_actions(root, cx);
        let root = Self::chart_actions(root, cx);
        let root = Self::chart_design_actions(root, cx);
        let root = Self::on_smartart_design_actions(root, cx);
        let root = Self::on_chart_styles_actions(root, cx);
        let root = Self::pivot_chart_actions(root, cx);
        let root = Self::sparkline_actions(root, cx);
        let root = Self::chart_part_actions(root, cx);
        let root = Self::ribbon_actions(root, cx);
        let root = Self::command_actions(root, cx);
        let root = Self::group_actions(root, cx);
        let root = Self::sparkline_edit_actions(root, cx);
        let root = Self::on_pivot_actions(root, cx);
        let root = Self::on_pivot_drill_actions(root, cx);
        let root = Self::on_pivot_field_actions(root, cx);
        Self::on_pivot_pane_actions(root, cx)
    }

    /// Entries, selecting and calculating.
    fn entry_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::on_repeat(root, cx);
        let root = Self::on_excel_keys_at_once(root, cx);
        let root = Self::go_to_actions(root, cx);
        handlers!(root, cx, update_at_once, {
            AddToSelection => GridState::toggle_adding,
            ExtendSelection => GridState::toggle_extending,
            NextSheet => |s| s.cycle_sheet(1),
            PreviousSheet => |s| s.cycle_sheet(-1),
            calc::CalculateNow => GridState::calculate_now,
            calc::CalculateSheet => GridState::calculate_sheet,
            calc::CalculateAll => GridState::calculate_all,
        })
        .on_action(cx.listener(|this, _: &EditCell, window, cx| {
            this.edit_active(GridState::toggle_edit, window, cx);
        }))
        .on_action(cx.listener(|this, _: &NewLine, window, cx| {
            this.edit_active(GridState::insert_newline, window, cx);
        }))
        .on_action(cx.listener(|this, _: &Cancel, _, cx| {
            if this.cancel_resize(cx) || this.cancel_drag(cx) {
                // The edge or cells let go are where they were. A
                // calculation goes on.
            } else if this.menu_open() {
                this.close_menu(cx);
            } else if this.state.editor().is_some() || !this.end_calculation(cx) {
                this.update_at_once(cx, GridState::escape);
            }
        }))
        // While a calculation is under way they are for the text of an entry.
        .on_action(cx.listener(|this, _: &Copy, _, cx| {
            if !this.calculation_holds() {
                this.copy(false, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &Cut, _, cx| {
            if !this.calculation_holds() {
                this.copy(true, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &Paste, _, cx| {
            if !this.calculation_holds() {
                this.paste_with(crate::state::PasteSpecial::default(), cx);
            }
        }))
        .on_action(cx.listener(|this, _: &MoveUp, _, cx| {
            this.step_completion_or(-1, cx, |s| s.arrow(Direction::Up, false));
        }))
        .on_action(cx.listener(|this, _: &MoveDown, _, cx| {
            this.step_completion_or(1, cx, |s| s.arrow(Direction::Down, false));
        }))
        .on_action(cx.listener(|this, _: &TabNext, _, cx| {
            this.accept_completion_or(cx, |s| s.tab(true));
        }))
        .on_action(cx.listener(|this, _: &SelectRow, window, cx| {
            this.grid_only(window, cx, |s| s.select_whole(Axis::Rows));
        }))
        .on_action(cx.listener(|this, _: &SelectAll, window, cx| {
            this.select_all_or_arguments(window, cx);
        }))
        .on_action(cx.listener(|this, _: &SelectColumn, window, cx| {
            this.grid_only(window, cx, |s| s.select_whole(Axis::Cols));
        }))
        .on_action(cx.listener(|this, _: &InsertDate, window, cx| {
            this.grid_only(window, cx, |s| s.insert_now(false));
        }))
        .on_action(cx.listener(|this, _: &InsertTime, window, cx| {
            this.grid_only(window, cx, |s| s.insert_now(true));
        }))
    }

    fn command_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        validation::on_actions(styling::on_actions(root, cx), cx)
            .on_action(cx.listener(|this, _: &menu::FocusMenuBar, window, cx| {
                this.toggle_menu_bar(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ContextMenu, window, cx| {
                // Shift+F10: the cell menu at the active cell.
                let Some((left, bottom)) = this.below_active_cell() else {
                    return;
                };
                let at = gpui::point(px(left + 12.), px(bottom - 4.));
                let event = MouseDownEvent {
                    button: MouseButton::Right,
                    position: at,
                    modifiers: gpui::Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                };
                this.cell_context_menu(this.state.active(), &event, window, cx);
            }))
            .on_action(cx.listener(|this, _: &clipboard::PasteValues, _, cx| {
                this.paste_with(crate::state::PasteSpecial::values(), cx);
            }))
            .on_action(cx.listener(|this, _: &clipboard::PasteFormats, _, cx| {
                this.paste_with(crate::state::PasteSpecial::formats(), cx);
            }))
            .on_action(cx.listener(|this, _: &clipboard::PasteTranspose, _, cx| {
                this.paste_with(crate::state::PasteSpecial::transposed(), cx);
            }))
            .on_action(
                cx.listener(|this, _: &clipboard::PasteSpecialDialog, window, cx| {
                    this.open_paste_special(window, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &format_cells::FormatCells, window, cx| {
                    if !this.format_selected_object(window, cx) {
                        this.open_format_cells(window, cx);
                    }
                }),
            )
            .on_action(
                cx.listener(|this, on: &format_cells::FormatCellsOn, window, cx| {
                    this.open_format_cells_on(on.page, window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &names::NameManager, window, cx| {
                this.open_name_manager(window, cx);
            }))
            .on_action(cx.listener(|this, _: &names::DefineName, window, cx| {
                this.open_define_name(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &calc::CalculationOptions, window, cx| {
                    this.open_calc_dialog(window, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &sort::SortDialog, window, cx| {
                this.open_sort_dialog(window, cx);
            }))
    }

    /// Opening, saving and closing. A save waits for the calculation.
    fn window_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &NewWindow, _, cx| this.new_window(cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open(window, cx)))
            .on_action(cx.listener(|this, _: &Save, window, cx| {
                if !this.final_and_saved() {
                    this.save(false, window, cx).detach();
                }
            }))
            .on_action(cx.listener(|this, _: &SaveAs, window, cx| {
                this.save(true, window, cx).detach();
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.close_window(window, cx);
            }))
    }

    fn file_handlers(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(
            cx.listener(|this, _: &templates::NewFromTemplate, window, cx| {
                this.browse_for_template(window, cx);
            }),
        )
        .on_action(
            cx.listener(|this, action: &recent::OpenRecent, window, cx| {
                this.open_path(action.path.clone(), window, cx);
            }),
        )
        .on_action(cx.listener(|_, _: &recent::ClearRecent, _, cx| recent::clear(cx)))
        .on_action(
            cx.listener(|_, action: &settings::SetFormulaLanguage, _, cx| {
                settings::set_formula_language(action.tag, cx);
            }),
        )
        .on_action(cx.listener(|_, action: &settings::SetOfficeTheme, _, cx| {
            settings::set_office_theme(action.theme, cx);
        }))
        .on_action(cx.listener(|this, _: &InsertSheet, window, cx| {
            window.focus(&this.focus, cx);
            this.update(cx, GridState::add_sheet);
        }))
        .on_action(cx.listener(|this, _: &RenameSheet, window, cx| this.start_rename(window, cx)))
        .on_action(cx.listener(|this, _: &DeleteSheet, window, cx| this.delete_sheet(window, cx)))
        .on_action(cx.listener(|this, _: &InsertRows, _, cx| {
            this.edit_lines(true, Some(Axis::Rows), cx);
        }))
        .on_action(cx.listener(|this, _: &InsertColumns, _, cx| {
            this.edit_lines(true, Some(Axis::Cols), cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteRows, _, cx| {
            this.edit_lines(false, Some(Axis::Rows), cx);
        }))
        .on_action(cx.listener(|this, _: &DeleteColumns, _, cx| {
            this.edit_lines(false, Some(Axis::Cols), cx);
        }))
        .on_action(cx.listener(|this, _: &InsertCellsDown, _, cx| {
            this.refusable_in_a_moment(cx, |s| {
                s.insert_offering(Axis::Rows, false, |s| s.shift_cells(true, Axis::Rows))
            });
        }))
        .on_action(cx.listener(|this, _: &InsertCellsRight, _, cx| {
            this.refusable_in_a_moment(cx, |s| {
                s.insert_offering(Axis::Cols, false, |s| s.shift_cells(true, Axis::Cols))
            });
        }))
        .on_action(cx.listener(|this, _: &DeleteCellsUp, _, cx| {
            this.refusable_in_a_moment(cx, |s| s.shift_cells(false, Axis::Rows));
        }))
        .on_action(cx.listener(|this, _: &DeleteCellsLeft, _, cx| {
            this.refusable_in_a_moment(cx, |s| s.shift_cells(false, Axis::Cols));
        }))
        .on_action(cx.listener(|this, _: &InsertLines, _, cx| this.edit_lines(true, None, cx)))
        .on_action(cx.listener(|this, _: &DeleteLines, _, cx| this.edit_lines(false, None, cx)))
        .on_action(cx.listener(|this, _: &HideRows, _, cx| {
            this.hide_lines(Axis::Rows, true, cx);
        }))
        .on_action(cx.listener(|this, _: &UnhideRows, _, cx| {
            this.hide_lines(Axis::Rows, false, cx);
        }))
        .on_action(cx.listener(|this, _: &HideColumns, _, cx| {
            this.hide_lines(Axis::Cols, true, cx);
        }))
        .on_action(cx.listener(|this, _: &UnhideColumns, _, cx| {
            this.hide_lines(Axis::Cols, false, cx);
        }))
        .on_action(cx.listener(|this, _: &SortAscending, window, cx| this.sort(false, window, cx)))
        .on_action(cx.listener(|this, _: &SortDescending, window, cx| this.sort(true, window, cx)))
        .on_action(cx.listener(|this, _: &PutCellColorOnTop, window, cx| {
            this.put_on_top(LookPart::Fill, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PutFontColorOnTop, window, cx| {
            this.put_on_top(LookPart::Font, window, cx);
        }))
        .on_action(cx.listener(|this, _: &PutIconOnTop, window, cx| {
            this.put_on_top(LookPart::Icon, window, cx);
        }))
        .on_action(cx.listener(|this, _: &ToggleFilter, _, cx| this.toggle_filter(cx)))
    }

    fn late_handlers(&self, root: Div, cx: &mut Context<Self>) -> Div {
        let root = Self::on_freeze_actions(root, cx);
        let root = Self::on_direction_actions(root, cx);
        let root = Self::on_split_actions(root, cx);
        let root = Self::on_window_actions(root, cx);
        let root = Self::on_break_actions(root, cx);
        let root = Self::on_view_mode_actions(root, cx);
        let root = Self::on_page_layout_actions(root, cx);
        let root = Self::on_merge_actions(root, cx);
        let root = Self::on_autosum_actions(root, cx);
        let root = Self::on_format_painter_actions(root, cx);
        let root = Self::on_series_actions(root, cx);
        let root = Self::on_custom_list_actions(root, cx);
        let root = Self::on_diagram_actions(root, cx);
        let root = Self::on_function_actions(root, cx);
        let root = Self::on_special_actions(root, cx);
        let root = Self::on_create_names_actions(root, cx);
        let root = Self::on_apply_names_actions(root, cx);
        let root = Self::on_pivot_pages_actions(root, cx);
        let root = Self::on_copy_picture_actions(root, cx);
        let root = Self::on_header_picture_actions(root, cx);
        let root = Self::on_select_objects_actions(root, cx);
        let root = Self::on_what_if_actions(root, cx);
        let root = Self::on_checkbox_actions(root, cx);
        let root = Self::on_cell_picture_actions(root, cx);
        let root = Self::on_background_actions(root, cx);
        let root = Self::on_format_control_actions(root, cx);
        let root = Self::on_forecast_actions(root, cx);
        let root = Self::on_toolpak_actions(root, cx);
        let root = Self::on_evaluate_actions(root, cx);
        let root = Self::on_tracing_actions(root, cx);
        let root = Self::on_helper_actions(root, cx);
        let root = Self::on_quick_actions(root, cx);
        let root = Self::on_error_actions(root, cx);
        let root = Self::on_excel_key_actions(root, cx);
        let root = self.find_actions(root, cx);
        let root = self.tab_actions(root, cx);
        let root = self.theme_actions(root, cx);
        let root = self.symbol_actions(root, cx);
        let root = self.equation_actions(root, cx);
        let root = self.status_actions(root, cx);
        let root = self.search_actions(root, cx);
        let root = self.shell_actions(root, cx);
        let root = self.formula_bar_actions(root, cx);
        let root = self.link_actions(root, cx);
        let root = self.note_actions(root, cx);
        let root = self.conditional_actions(root, cx);
        let root = self.print_actions(root, cx);
        let root = self.backstage_actions(root, cx);
        let root = self.options_actions(root, cx);
        let root = self.task_pane_actions(root, cx);
        let root = self.watch_window_actions(root, cx);
        let root = self.access_actions(root, cx);
        let root = self.office_clipboard_actions(root, cx);
        let root = self.performance_actions(root, cx);
        let root = self.workbook_links_actions(root, cx);
        let root = self.navigation_actions(root, cx);
        let root = self.selection_pane_actions(root, cx);
        let root = self.table_actions(root, cx);
        let root = self.cell_styles_actions(root, cx);
        let root = self.table_styles_actions(root, cx);
        let root = self.protection_actions(root, cx);
        let root = self.size_actions(root, cx);
        let root = self.statistics_actions(root, cx);
        let root = self.spelling_actions(root, cx);
        let root = self.final_actions(root, cx);
        let root = self.inspect_actions(root, cx);
        let root = self.compatibility_actions(root, cx);
        let root = self.view_actions(root, cx);
        let root = self.zoom_actions(root, cx);
        let root = Self::custom_view_actions(root, cx);
        let root = Self::signature_line_actions(root, cx);
        let root = Self::screenshot_actions(root, cx);
        let root = Self::arrange_actions(root, cx);
        let root = self.focus_cell_actions(root, cx);
        let root = self.data_tool_actions(root, cx);
        let root = self.insert_chart_actions(root, cx);
        let root = root.on_action(
            cx.listener(|this, _: &FocusNameBox, window, cx| this.open_name_box(window, cx)),
        );
        self.edit_ranges_actions(root, cx)
    }

    /// The bars under the formula bar, the sheet tabs, and the popups of
    /// filters, validation and formulas.
    fn render_bars(&mut self, l: &mut Layers, window: &mut Window, cx: &mut Context<Self>) {
        // Find and Replace and Insert Hyperlink float over the grid, drawn
        // above the menus (`render_shell`).
        entering(
            &mut l.modeless,
            "motion: link_dialog",
            motion::DIALOG,
            || self.render_link_dialog(window, cx),
        );
        entering(
            &mut l.modeless,
            "motion: find_dialog",
            motion::DIALOG,
            || self.render_find_dialog(window, cx),
        );
        l.bars.extend(layer(|| self.render_links_bar(cx)));
        l.bars.extend(layer(|| self.render_final_bar(cx)));
        l.bars.extend(layer(|| self.render_note_bar(window, cx)));
        l.bars.extend(layer(|| self.render_rule_bar(window, cx)));
        l.rules_panel = layer(|| {
            dialog::scope(|| self.render_rules_panel(window, cx))
                .map(|o| motion::enter(o, "motion: rules_panel", motion::DIALOG))
        });
        l.tabs = Some(self.render_tabs(window, cx).into_any_element());
        entering(&mut l.over, "motion: filter_menu", motion::FLYOUT, || {
            self.render_filter_menu(window, cx)
        });
        let validation = self.validation_layers(window, cx);
        l.over.extend(layer(|| self.render_formula_popups(cx)));
        l.over.extend(validation);
        l.over.extend(self.control_list_layer(window, cx));
    }

    fn validation_layers(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        self.ask_before_drop(window, cx);
        dialog::scope(|| self.render_validation_popups(window, cx))
            .into_iter()
            .enumerate()
            .map(|(i, o)| {
                motion::enter(o, ("motion: validation_popups", i), motion::FLYOUT)
                    .into_any_element()
            })
            .collect()
    }

    /// The dialogs, the backstage view and the dock's pane.
    fn render_dialogs(&mut self, l: &mut Layers, window: &mut Window, cx: &mut Context<Self>) {
        use motion::{DIALOG, FLYOUT};
        // Made before the dialogs, which open over it.
        l.dock = layer(|| dialog::scope_as(Part::TaskPane, || self.render_task_pane(window, cx)));
        let over = &mut l.over;
        // Only the box that takes the cells is left of the dialogs.
        if self.range_pick.is_folded() && self.keep_folded() {
            over.clear();
            l.modeless.clear();
            l.rules_panel = None;
            over.extend(layer(|| {
                dialog::scope(|| self.render_folded_dialog(window, cx))
            }));
            return;
        }
        entering(over, "motion: paste_special", DIALOG, || {
            dialog::scope(|| self.render_paste_special(window, cx))
        });
        // Before Format Cells, which its Number Format opens over it.
        entering(over, "motion: pivot_dialogs", DIALOG, || {
            dialog::scope(|| self.render_pivot_dialogs(window, cx))
        });
        // Under Format Cells, which its Format opens.
        entering(over, "motion: rule_dialog", DIALOG, || {
            dialog::scope(|| self.render_rule_dialog(window, cx))
        });
        // Under Format Cells, which the Style dialog opens.
        entering(over, "motion: cell_styles", DIALOG, || {
            dialog::scope(|| self.render_cell_styles(window, cx))
        });
        entering(over, "motion: table_style", DIALOG, || {
            dialog::scope(|| self.render_table_style_popup(window, cx))
        });
        entering(over, "motion: themes", DIALOG, || {
            dialog::scope(|| self.render_themes(window, cx))
        });
        entering(over, "motion: quick_analysis", FLYOUT, || {
            dialog::scope(|| self.render_quick_analysis(window, cx))
        });
        entering(over, "motion: symbols", DIALOG, || {
            dialog::scope(|| self.render_symbols(window, cx))
        });
        entering(over, "motion: shape_tools", DIALOG, || {
            dialog::scope(|| self.render_shape_tools(window, cx))
        });
        entering(over, "motion: equation", DIALOG, || {
            dialog::scope(|| self.render_equation_gallery(window, cx))
        });
        entering(over, "motion: picture_tools", DIALOG, || {
            dialog::scope(|| self.render_picture_tools(window, cx))
        });
        entering(over, "motion: format_cells", DIALOG, || {
            dialog::scope(|| self.render_format_cells(window, cx))
        });
        entering(over, "motion: name_dropdown", FLYOUT, || {
            self.render_name_dropdown(cx)
        });
        entering(over, "motion: name_manager", DIALOG, || {
            dialog::scope(|| self.render_name_manager(window, cx))
        });
        entering(over, "motion: sort_dialog", DIALOG, || {
            dialog::scope(|| self.render_sort_dialog(window, cx))
        });
        entering(over, "motion: calc_dialog", DIALOG, || {
            dialog::scope(|| self.render_calc_dialog(window, cx))
        });
        over.extend(layer(|| {
            dialog::scope_as(Part::Backstage, || self.render_backstage(window, cx))
        }));
        entering(over, "motion: page_setup", DIALOG, || {
            dialog::scope(|| self.render_page_setup(window, cx))
        });
        entering(over, "motion: table_popups", DIALOG, || {
            dialog::scope(|| self.render_table_popups(window, cx))
        });
        entering(over, "motion: chart_dialog", DIALOG, || {
            dialog::scope(|| self.render_chart_dialog(window, cx))
        });
        entering(over, "motion: sparkline_dialog", DIALOG, || {
            dialog::scope(|| self.render_sparkline_dialog(window, cx))
        });
        entering(over, "motion: sparkline_edit", DIALOG, || {
            dialog::scope(|| {
                self.render_sparkline_edit(window, cx)
                    .or_else(|| self.render_sparkline_styles(window, cx))
            })
        });
        entering(over, "motion: protection_dialog", DIALOG, || {
            dialog::scope(|| self.render_protection_dialog(window, cx))
        });
        entering(over, "motion: text_import", DIALOG, || {
            dialog::scope(|| self.render_text_import(window, cx))
        });
        entering(over, "motion: size_dialog", DIALOG, || {
            dialog::scope(|| self.render_size_dialog(window, cx))
        });
        entering(over, "motion: statistics", DIALOG, || {
            dialog::scope(|| self.render_statistics(window, cx))
        });
        entering(over, "motion: inspect", DIALOG, || {
            dialog::scope(|| self.render_inspect(window, cx))
        });
        entering(over, "motion: compatibility", DIALOG, || {
            dialog::scope(|| self.render_compatibility(window, cx))
        });
        entering(over, "motion: data_dialog", DIALOG, || {
            dialog::scope(|| self.render_data_dialog(window, cx))
        });
        entering(over, "motion: go_to", DIALOG, || {
            dialog::scope(|| self.render_go_to(window, cx))
        });
        entering(over, "motion: insert_chart", DIALOG, || {
            dialog::scope(|| self.render_insert_chart(window, cx))
        });
        entering(over, "motion: edit_ranges_dialog", DIALOG, || {
            dialog::scope(|| self.render_edit_ranges_dialog(window, cx))
        });
        entering(over, "motion: options_dialog", DIALOG, || {
            dialog::scope(|| self.render_options(window, cx))
        });
        // Last: Options and Sort open one of these over themselves.
        entering(over, "motion: form", DIALOG, || {
            dialog::scope(|| self.render_form(window, cx))
        });
        // Over the dialog that opened it, whichever that is.
        entering(over, "motion: more_colors", DIALOG, || {
            dialog::scope(|| self.render_more_colors(window, cx))
        });
    }

    /// The menu bar, the ribbon and what it opens, a menu, the title bar,
    /// and the window's edges.
    fn render_shell(&mut self, l: &mut Layers, window: &mut Window, cx: &mut Context<Self>) {
        l.menu_bar = layer(|| keyboard::drawing(Part::MenuBar, || self.render_menu_bar(cx)));
        let ribbon = keyboard::drawing(Part::Ribbon, || self.render_ribbon(window, cx));
        l.ribbon = Some(ribbon.into_any_element());
        l.top.extend(layer(|| {
            keyboard::drawing(Part::Ribbon, || self.render_ribbon_popups(window, cx))
        }));
        l.top.extend(layer(|| {
            keyboard::drawing(Part::Ribbon, || self.render_key_tips(window, cx))
        }));
        entering(&mut l.top, "motion: popup_menu", motion::FLYOUT, || {
            keyboard::drawing(Part::Menu, || self.render_menu(window, cx))
        });
        l.top.extend(l.rules_panel.take());
        l.top.append(&mut l.modeless);
        l.title_bar =
            layer(|| keyboard::drawing(Part::Shell, || self.render_title_bar(window, cx)));
        l.system_bar_search = keyboard::drawing(Part::Shell, || self.system_bar_search(window, cx));
        l.top.extend(self.window_edges(window));
        l.top.extend(layer(|| self.name_box_grip_layer(cx)));
        l.top.extend(self.resize_tip(window, cx));
        l.top.extend(self.waiting_cover(cx));
    }
}

/// Default key bindings, scoped to the workbook.
pub fn key_bindings() -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding;
    let ctx = Some(CONTEXT);
    // First, so that menus and tips show the better known of two keys:
    // GPUI gives them the one bound last.
    let mut bindings = excel_keys::key_bindings();
    bindings.extend([
        KeyBinding::new("up", MoveUp, ctx),
        KeyBinding::new("down", MoveDown, ctx),
        KeyBinding::new("left", MoveLeft, ctx),
        KeyBinding::new("right", MoveRight, ctx),
        KeyBinding::new("shift-up", SelectUp, ctx),
        KeyBinding::new("shift-down", SelectDown, ctx),
        KeyBinding::new("shift-left", SelectLeft, ctx),
        KeyBinding::new("shift-right", SelectRight, ctx),
        KeyBinding::new("enter", Confirm, ctx),
        KeyBinding::new("shift-enter", ConfirmUp, ctx),
        KeyBinding::new("ctrl-shift-enter", ConfirmArray, ctx),
        KeyBinding::new("tab", TabNext, ctx),
        KeyBinding::new("shift-tab", TabPrev, ctx),
        KeyBinding::new("escape", Cancel, ctx),
        KeyBinding::new("f2", EditCell, ctx),
        KeyBinding::new("shift-f8", AddToSelection, ctx),
        KeyBinding::new("f8", ExtendSelection, ctx),
        KeyBinding::new("backspace", Backspace, ctx),
        KeyBinding::new("delete", Delete, ctx),
        KeyBinding::new("pageup", PageUp, ctx),
        KeyBinding::new("pagedown", PageDown, ctx),
        KeyBinding::new("home", Home, ctx),
        KeyBinding::new("shift-home", SelectHome, ctx),
        KeyBinding::new("end", End, ctx),
    ]);
    bindings.extend([
        KeyBinding::new("shift-end", SelectEnd, ctx),
        KeyBinding::new("shift-f10", ContextMenu, ctx),
        KeyBinding::new("alt-shift-f10", error_checking::ErrorMenu, ctx),
        KeyBinding::new("alt-left", WordLeft, ctx),
        KeyBinding::new("alt-right", WordRight, ctx),
        // Where text is typed; on the grid they are Excel's Ungroup and
        // Group (`pivots::key_bindings`).
        KeyBinding::new("alt-shift-left", SelectWordLeft, Some(TEXT_CONTEXT)),
        KeyBinding::new("alt-shift-right", SelectWordRight, Some(TEXT_CONTEXT)),
        KeyBinding::new("alt-enter", NewLine, ctx),
        KeyBinding::new(
            if cfg!(target_os = "macos") {
                "alt-backspace"
            } else {
                "ctrl-backspace"
            },
            DeleteWordBack,
            ctx,
        ),
        KeyBinding::new("shift-pageup", SelectPageUp, ctx),
        KeyBinding::new("shift-pagedown", SelectPageDown, ctx),
        KeyBinding::new("shift-space", SelectRow, ctx),
    ]);
    let m = PRIMARY;
    bindings.extend([
        KeyBinding::new(leak(format!("{m}-up")), JumpUp, ctx),
        KeyBinding::new(leak(format!("{m}-down")), JumpDown, ctx),
        KeyBinding::new(leak(format!("{m}-left")), JumpLeft, ctx),
        KeyBinding::new(leak(format!("{m}-right")), JumpRight, ctx),
        KeyBinding::new(leak(format!("{m}-shift-up")), JumpSelectUp, ctx),
        KeyBinding::new(leak(format!("{m}-shift-down")), JumpSelectDown, ctx),
        KeyBinding::new(leak(format!("{m}-shift-left")), JumpSelectLeft, ctx),
        KeyBinding::new(leak(format!("{m}-shift-right")), JumpSelectRight, ctx),
        KeyBinding::new(leak(format!("{m}-home")), GoToStart, ctx),
        KeyBinding::new(leak(format!("{m}-end")), GoToEnd, ctx),
        KeyBinding::new(leak(format!("{m}-shift-home")), SelectToStart, ctx),
        KeyBinding::new(leak(format!("{m}-shift-end")), SelectToEnd, ctx),
        KeyBinding::new(leak(format!("{m}-space")), SelectColumn, ctx),
        KeyBinding::new(leak(format!("{m}-enter")), FillSelection, ctx),
        KeyBinding::new(leak(format!("{m}-;")), InsertDate, ctx),
        // Shift+; is reported as either key depending on the platform.
        KeyBinding::new(leak(format!("{m}-shift-;")), InsertTime, ctx),
        KeyBinding::new(leak(format!("{m}-:")), InsertTime, ctx),
        KeyBinding::new(leak(format!("{m}-a")), SelectAll, ctx),
        KeyBinding::new(leak(format!("{m}-z")), Undo, ctx),
        KeyBinding::new(leak(format!("{m}-shift-z")), Redo, ctx),
        KeyBinding::new(leak(format!("{m}-y")), Redo, Some(TEXT_CONTEXT)),
        KeyBinding::new(leak(format!("{m}-c")), Copy, ctx),
        KeyBinding::new(leak(format!("{m}-x")), Cut, ctx),
        KeyBinding::new(leak(format!("{m}-v")), Paste, ctx),
        KeyBinding::new(leak(format!("{m}-d")), FillDown, ctx),
        KeyBinding::new(leak(format!("{m}-r")), FillRight, ctx),
        KeyBinding::new(leak(format!("{m}-e")), series_dialog::FlashFill, ctx),
        KeyBinding::new(leak(format!("{m}-n")), NewWindow, ctx),
        KeyBinding::new(leak(format!("{m}-o")), Open, ctx),
        KeyBinding::new(leak(format!("{m}-s")), Save, ctx),
        KeyBinding::new(leak(format!("{m}-shift-s")), SaveAs, ctx),
        // Excel's key for Save As on Windows.
        KeyBinding::new("f12", SaveAs, ctx),
        KeyBinding::new(leak(format!("{m}-w")), CloseWindow, ctx),
        // Shift+9 and Shift+0 are reported as either key depending on
        // the platform.
        KeyBinding::new(leak(format!("{m}-9")), HideRows, ctx),
        KeyBinding::new(leak(format!("{m}-shift-9")), UnhideRows, ctx),
        KeyBinding::new(leak(format!("{m}-(")), UnhideRows, ctx),
        KeyBinding::new(leak(format!("{m}-0")), HideColumns, ctx),
        KeyBinding::new(leak(format!("{m}-shift-0")), UnhideColumns, ctx),
        KeyBinding::new(leak(format!("{m}-)")), UnhideColumns, ctx),
        KeyBinding::new(leak(format!("{m}-f")), Find, ctx),
        KeyBinding::new(leak(format!("{m}-shift-l")), ToggleFilter, ctx),
        KeyBinding::new(
            leak(format!("{m}-alt-l")),
            advanced_filter::ReapplyFilter,
            ctx,
        ),
    ]);
    // Number formats on Cmd/Ctrl+Shift+~ and 1 to 6, as in other
    // spreadsheets. Shift+digit is reported as either key depending on
    // the platform.
    macro_rules! format_keys {
        ($($digit:literal, $shifted:literal => $action:expr),* $(,)?) => {
            $(
                bindings.push(KeyBinding::new(leak(format!("{m}-shift-{}", $digit)), $action, ctx));
                bindings.push(KeyBinding::new(leak(format!("{m}-{}", $shifted)), $action, ctx));
            )*
        };
    }
    format_keys!(
        "`", "~" => FormatGeneral,
        "1", "!" => FormatNumber,
        "5", "%" => FormatPercent,
        "6", "^" => FormatScientific,
    );
    // Excel for Windows has other commands or other formats on these keys
    // (`excel_keys.rs`).
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-shift-=", InsertLines, ctx),
            KeyBinding::new("cmd-+", InsertLines, ctx),
            KeyBinding::new("cmd--", DeleteLines, ctx),
            KeyBinding::new("cmd-g", FindNext, ctx),
            KeyBinding::new("cmd-shift-g", FindPrevious, ctx),
            KeyBinding::new("cmd-q", Quit, None),
        ]);
        format_keys!(
            "2", "@" => FormatTime,
            "3", "#" => excel_keys::DayMonthYearFormat,
            "4", "$" => FormatCurrency,
        );
    }
    bindings.extend(styling::key_bindings());
    bindings.extend(formula_aids::key_bindings());
    bindings.extend(repeat::key_bindings());
    bindings.extend(clipboard::key_bindings());
    bindings.extend(autosum::key_bindings());
    bindings.extend(function_dialogs::key_bindings());
    bindings.extend(format_cells::key_bindings());
    bindings.extend(names::key_bindings());
    bindings.extend(status::key_bindings());
    bindings.extend(command_search::key_bindings());
    bindings.extend(shell_keys::key_bindings());
    bindings.extend(formula_bar::key_bindings());
    bindings.extend(validation::key_bindings());
    bindings.extend(links::key_bindings());
    bindings.extend(notes::key_bindings());
    bindings.extend(print::key_bindings());
    bindings.extend(tables::key_bindings());
    bindings.extend(pivots::key_bindings(ctx));
    bindings.extend(outline::key_bindings());
    bindings.extend(diagrams::key_bindings());
    bindings.push(KeyBinding::new("shift-f11", InsertSheet, ctx));
    bindings.push(KeyBinding::new("f11", charts::InsertChartSheet, ctx));
    bindings.push(KeyBinding::new("f5", GoTo, ctx));
    bindings.push(KeyBinding::new("f7", spelling::CheckSpelling, ctx));
    bindings.push(KeyBinding::new("alt-f3", FocusNameBox, ctx));
    bindings.push(KeyBinding::new("ctrl-pagedown", NextSheet, ctx));
    bindings.extend(sheet_group::key_bindings(ctx));
    bindings.push(KeyBinding::new("ctrl-pageup", PreviousSheet, ctx));
    // Replace is Ctrl+H elsewhere, but Cmd+H on macOS hides the app.
    if cfg!(target_os = "macos") {
        bindings.push(KeyBinding::new("cmd-alt-f", Replace, ctx));
    } else {
        bindings.push(KeyBinding::new("ctrl-h", Replace, ctx));
    }
    bindings.push(KeyBinding::new("ctrl-`", ToggleFormulas, ctx));
    bindings.push(KeyBinding::new("f9", calc::CalculateNow, ctx));
    bindings.push(KeyBinding::new("shift-f9", calc::CalculateSheet, ctx));
    bindings.push(KeyBinding::new("ctrl-alt-f9", calc::CalculateAll, ctx));
    bindings.push(KeyBinding::new(
        "ctrl-alt-5",
        drawings::SelectFirstObject,
        ctx,
    ));
    // Ctrl pressed and let go on its own, as in Excel for Windows.
    if cfg!(not(target_os = "macos")) {
        let grid = Some(GRID_CONTEXT);
        bindings.push(KeyBinding::new(
            "control",
            cell_helpers::PasteOptionsMenu,
            grid,
        ));
    }
    if menu::wants_menu_bar() {
        // Alt pressed and let go on its own, as Windows menus take it.
        bindings.push(KeyBinding::new("alt", menu::FocusMenuBar, ctx));
        bindings.push(KeyBinding::new("f10", menu::FocusMenuBar, ctx));
    }
    bindings.extend(ribbon_view::key_bindings(ctx));
    bindings
}

/// Rebuilds the menus (the system's and every window's bar) after the
/// recent files changed.
pub fn refresh_menus(cx: &mut App) {
    cx.set_menus(menus());
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<Workbook>() {
            let _ = handle.update(cx, |wb, _, cx| {
                wb.menu_bar = menu::owned_menus(menus());
                cx.notify();
            });
        }
    }
}

/// The application menu bar, with the recent files as they are now.
pub fn menus() -> Vec<gpui::Menu> {
    menus_with(&recent::recent_files())
}

/// The menu bar with these files under Open Recent.
fn menus_with(recent: &[std::path::PathBuf]) -> Vec<gpui::Menu> {
    vec![
        Menu {
            disabled: false,
            name: "zcel".into(),
            items: vec![MenuItem::action("Quit zcel", Quit)],
        },
        Menu {
            disabled: false,
            name: "File".into(),
            items: vec![
                MenuItem::action("New", NewWindow),
                MenuItem::action("Open…", Open),
                recent::menu(recent),
                MenuItem::separator(),
                MenuItem::action("Close", CloseWindow),
                MenuItem::action("Save", Save),
                MenuItem::action("Save As…", SaveAs),
            ]
            .into_iter()
            .chain(print::menu_items())
            .chain([
                MenuItem::separator(),
                MenuItem::action("Options…", options::OpenOptions),
            ])
            .collect(),
        },
        Menu {
            disabled: false,
            name: "Edit".into(),
            items: vec![
                MenuItem::action("Undo", Undo),
                MenuItem::action("Redo", Redo),
                MenuItem::separator(),
                MenuItem::action("Cut", Cut),
                MenuItem::action("Copy", Copy),
                MenuItem::action("Paste", Paste),
            ]
            .into_iter()
            .chain(clipboard::menu_items())
            .chain(vec![
                MenuItem::action("Fill Down", FillDown),
                MenuItem::action("Fill Right", FillRight),
                MenuItem::action("Fill Up", series_dialog::FillUp),
                MenuItem::action("Fill Left", series_dialog::FillLeft),
                MenuItem::action("Fill Series…", series_dialog::FillSeries),
                MenuItem::action("Flash Fill", series_dialog::FlashFill),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "AutoSum".into(),
                    items: autosum::menu_items(),
                }),
                MenuItem::separator(),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Clear".into(),
                    items: vec![
                        MenuItem::action("All", ClearAll),
                        MenuItem::action("Contents", ClearContents),
                        MenuItem::action("Formats", styling::ClearFormatting),
                    ],
                }),
                MenuItem::separator(),
                MenuItem::action("Select All", SelectAll),
                MenuItem::separator(),
                MenuItem::action("Find…", Find),
                MenuItem::action("Replace…", Replace),
                MenuItem::action("Find Next", FindNext),
                MenuItem::action("Find Previous", FindPrevious),
                MenuItem::action("Go To…", GoTo),
                MenuItem::separator(),
                MenuItem::action("Spelling…", spelling::CheckSpelling),
            ])
            .chain(links::menu_items())
            .chain(notes::menu_items())
            .chain(drawings::menu_items())
            .chain(charts::menu_items())
            .chain(names::menu_items())
            .collect(),
        },
        panes::view_menu(),
        calc::menu(),
        Menu {
            disabled: false,
            name: "Sheet".into(),
            items: vec![
                MenuItem::action("Insert Sheet", InsertSheet),
                MenuItem::action("Rename Sheet", RenameSheet),
                MenuItem::action("Delete Sheet", DeleteSheet),
            ]
            .into_iter()
            .chain(tabs::menu_items())
            .chain(vec![
                MenuItem::separator(),
                MenuItem::action("Next Sheet", NextSheet),
                MenuItem::action("Previous Sheet", PreviousSheet),
                MenuItem::separator(),
                MenuItem::action("Insert Rows Above", InsertRows),
                MenuItem::action("Insert Columns Left", InsertColumns),
                MenuItem::action("Delete Rows", DeleteRows),
                MenuItem::action("Delete Columns", DeleteColumns),
                MenuItem::separator(),
                MenuItem::action("Insert Cells, Shift Down", InsertCellsDown),
                MenuItem::action("Insert Cells, Shift Right", InsertCellsRight),
                MenuItem::action("Delete Cells, Shift Up", DeleteCellsUp),
                MenuItem::action("Delete Cells, Shift Left", DeleteCellsLeft),
            ])
            .chain(protection::menu_items())
            .collect(),
        },
        Menu {
            disabled: false,
            name: "Format".into(),
            items: vec![
                format_cells::menu_item(),
                MenuItem::separator(),
                MenuItem::action("General", FormatGeneral),
                MenuItem::action("Number", FormatNumber),
                MenuItem::action("Currency", FormatCurrency),
                MenuItem::action("Percent", FormatPercent),
                MenuItem::action("Scientific", FormatScientific),
                MenuItem::action("Short Date", FormatShortDate),
                MenuItem::action("Date", excel_keys::DayMonthYearFormat),
                MenuItem::action("Time", FormatTime),
                MenuItem::separator(),
                MenuItem::action("Increase Decimal", IncreaseDecimal),
                MenuItem::action("Decrease Decimal", DecreaseDecimal),
                MenuItem::separator(),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Row".into(),
                    items: vec![
                        MenuItem::action("Height…", sizes::RowHeightDialog),
                        MenuItem::action("Hide", HideRows),
                        MenuItem::action("Unhide", UnhideRows),
                    ],
                }),
                MenuItem::submenu(Menu {
                    disabled: false,
                    name: "Column".into(),
                    items: vec![
                        MenuItem::action("Width…", sizes::ColumnWidthDialog),
                        MenuItem::action("Hide", HideColumns),
                        MenuItem::action("Unhide", UnhideColumns),
                    ],
                }),
            ]
            .into_iter()
            .chain([MenuItem::separator()])
            .chain(styling::menu_items())
            .chain(merges::menu_items())
            .chain(conditional::menu_items())
            .collect(),
        },
        Menu {
            disabled: false,
            name: "Data".into(),
            items: vec![
                MenuItem::action("Sort Ascending", SortAscending),
                MenuItem::action("Sort Descending", SortDescending),
            ]
            .into_iter()
            .chain(sort::menu_items())
            .chain(vec![
                MenuItem::separator(),
                MenuItem::action("Filter", ToggleFilter),
            ])
            .chain(validation::menu_items())
            .collect(),
        },
        tables::menu(),
        pivots::menu(),
        windows::window_menu(),
    ]
}

#[cfg(test)]
mod tests {
    use super::{across_end, spill_span};
    use zcel_core::HAlign;

    #[test]
    fn key_bindings_parse() {
        // KeyBinding::new panics on a keystroke it cannot parse.
        assert!(!super::key_bindings().is_empty());
    }

    /// The action the workbook's keymap runs for `keys`.
    fn bound_to(keys: &'static str) -> Option<&'static str> {
        bound_in(keys, &[super::CONTEXT]).first().copied()
    }

    /// The actions the workbook's keymap tries for `keys`, first first,
    /// with the focus in `contexts` (outermost first).
    fn bound_in(keys: &'static str, contexts: &[&str]) -> Vec<&'static str> {
        let keymap = gpui::Keymap::new(super::key_bindings());
        let contexts: Vec<_> = contexts
            .iter()
            .map(|c| gpui::KeyContext::parse(c).unwrap())
            .collect();
        let input: Vec<_> = keys
            .split(' ')
            .map(|k| gpui::Keystroke::parse(k).unwrap())
            .collect();
        let (matched, _) = keymap.bindings_for_input(&input, &contexts);
        matched
            .iter()
            .map(|b| b.action().name().rsplit("::").next().unwrap())
            .collect()
    }

    #[test]
    fn no_shortcut_shadows_another() {
        // gpui runs the binding added last, so a second binding of the
        // same keys silently takes them over.
        // Where the grid has the keyboard and where text is typed are
        // apart, and each may have its own command on a key.
        let mut seen = std::collections::HashMap::new();
        let context = |c: &str| gpui::KeyBindingContextPredicate::parse(c).unwrap();
        let (grid, text) = (context(super::GRID_CONTEXT), context(super::TEXT_CONTEXT));
        for binding in super::key_bindings() {
            let places: &[&str] = match binding.predicate() {
                Some(p) if *p == grid => &["grid"],
                Some(p) if *p == text => &["text"],
                _ => &["grid", "text"],
            };
            let keys: Vec<_> = binding
                .keystrokes()
                .iter()
                .map(|k| k.unparse(gpui::OperatingSystem::Windows))
                .collect();
            let action = binding.action().name();
            // Alt+Shift+Left and Right set the level of a line of SmartArt
            // in a context of its own, as in Excel's text pane
            // (`diagrams::key_bindings`).
            if action.ends_with("::DemoteLine") || action.ends_with("::PromoteLine") {
                continue;
            }
            for place in places {
                if let Some(earlier) = seen.insert((keys.clone(), *place), action) {
                    assert_eq!(
                        earlier, action,
                        "{keys:?} is bound to both {earlier} and {action}"
                    );
                }
            }
        }
    }

    #[test]
    fn alt_shift_arrows_group_on_the_grid_alone() {
        // Excel's Group and Ungroup where the grid has the keyboard, and
        // nothing else; selecting by word in a cell's entry or a field
        // (the Name Box), and nothing else.
        let grid = format!("{} {}", super::CONTEXT, super::GRID);
        for (keys, pivot, word) in [
            ("alt-shift-right", "PivotGroup", "SelectWordRight"),
            ("alt-shift-left", "PivotUngroup", "SelectWordLeft"),
        ] {
            assert_eq!(bound_in(keys, &[&grid]), [pivot]);
            assert_eq!(bound_in(keys, &[super::CONTEXT]), [word]);
            assert_eq!(bound_in(keys, &[super::CONTEXT, "NameBox"]), [word]);
        }
    }

    #[test]
    fn primary_v_pastes() {
        assert_eq!(
            bound_to(super::primary("v")).map(|n| n.rsplit("::").next().unwrap()),
            Some("Paste")
        );
    }

    const WIDTHS: [f32; 5] = [50., 50., 50., 50., 50.];

    #[test]
    fn center_across_selection_centres_over_the_empty_cells_that_follow() {
        // The cell and the two after it are its home; the fourth holds
        // something, or is aligned otherwise.
        assert_eq!(across_end(1, 5, |j| j < 4), 3);
        assert_eq!(across_end(1, 5, |_| false), 1);
        assert_eq!(across_end(3, 5, |_| true), 4, "to the last column shown");
        // Short text stays in its home; long text runs out of both sides
        // of it equally, as centred text does out of a cell.
        let across = HAlign::CenterAcross;
        assert_eq!(spill_span((1, 2), &WIDTHS, 60., across, |_| true), (1, 2));
        assert_eq!(spill_span((1, 2), &WIDTHS, 160., across, |_| true), (0, 3));
        assert_eq!(
            spill_span((1, 2), &WIDTHS, 160., across, |j| j != 0),
            (1, 3)
        );
    }

    #[test]
    fn left_text_spills_right_as_far_as_it_needs() {
        let span = spill_span((1, 1), &WIDTHS, 120., HAlign::Left, |_| true);
        assert_eq!(span, (1, 3));
        let span = spill_span((1, 1), &WIDTHS, 120., HAlign::General, |_| true);
        assert_eq!(span, (1, 3));
    }

    #[test]
    fn a_scroll_bars_lane_is_what_its_arrow_buttons_leave() {
        // A bar 200 long from 30: a 17-pixel button at each end.
        assert_eq!(super::scroll_lane((30., 200.)), (47., 166.));
        assert_eq!(
            super::scroll_lane((0., 20.)),
            (17., 0.),
            "no room for a lane"
        );
    }

    #[test]
    fn right_text_spills_left() {
        assert_eq!(
            spill_span((3, 3), &WIDTHS, 120., HAlign::Right, |_| true),
            (1, 3)
        );
    }

    #[test]
    fn centred_text_spills_both_ways_by_the_same_amount() {
        // 70 pixels short: 35 each way, one column on each side.
        assert_eq!(
            spill_span((2, 2), &WIDTHS, 120., HAlign::Center, |_| true),
            (1, 3)
        );
        // 210 short: 105 each way, which takes all of the run.
        assert_eq!(
            spill_span((2, 2), &WIDTHS, 260., HAlign::Center, |_| true),
            (0, 4)
        );
    }

    #[test]
    fn occupied_cells_stop_a_spill_on_their_side_only() {
        let free = |j: usize| j != 1;
        assert_eq!(
            spill_span((2, 2), &WIDTHS, 260., HAlign::Center, free),
            (2, 4)
        );
        assert_eq!(
            spill_span((2, 2), &WIDTHS, 120., HAlign::Right, free),
            (2, 2)
        );
        assert_eq!(
            spill_span((2, 2), &WIDTHS, 120., HAlign::Left, free),
            (2, 4)
        );
    }

    #[test]
    fn text_that_fits_stays_in_its_cell() {
        for align in [HAlign::Left, HAlign::Center, HAlign::Right] {
            assert_eq!(spill_span((2, 2), &WIDTHS, 40., align, |_| true), (2, 2));
        }
    }

    #[test]
    fn spills_stop_at_the_edges_of_the_run() {
        assert_eq!(
            spill_span((0, 0), &WIDTHS, 999., HAlign::Right, |_| true),
            (0, 0)
        );
        assert_eq!(
            spill_span((4, 4), &WIDTHS, 999., HAlign::Left, |_| true),
            (4, 4)
        );
        assert_eq!(
            spill_span((0, 0), &WIDTHS, 999., HAlign::Center, |_| true),
            (0, 4)
        );
    }
}

#[cfg(test)]
mod scroll_repeat_tests {
    use super::*;
    use gpui::{Entity, TestAppContext, VisualTestContext};

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        (wb, vcx)
    }

    fn top(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> u32 {
        wb.read_with(vcx, |wb, _| wb.state.origin().row)
    }

    fn wait(vcx: &mut VisualTestContext, ms: u64) {
        vcx.executor()
            .advance_clock(std::time::Duration::from_millis(ms));
        vcx.run_until_parked();
    }

    #[gpui::test]
    fn a_held_arrow_scrolls_again_after_half_a_second_then_steadily(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        wb.update_in(vcx, |wb, window, cx| {
            wb.start_scroll_repeat(Axis::Rows, 1, None, window, cx);
        });
        vcx.run_until_parked();
        assert_eq!(top(&wb, vcx), 1, "a line at once");
        wait(vcx, 490);
        assert_eq!(top(&wb, vcx), 1, "then nothing for half a second");
        wait(vcx, 10);
        assert_eq!(top(&wb, vcx), 2);
        wait(vcx, 62 * 4);
        assert_eq!(top(&wb, vcx), 6, "then a line every 62 ms");
        // Let go, it stops.
        wb.update(vcx, |wb, cx| wb.end_drag((false, false), cx));
        wait(vcx, 1000);
        assert_eq!(top(&wb, vcx), 6);
        // Up at the top, it has nowhere to go and stops by itself.
        wb.update(vcx, |wb, cx| wb.update(cx, |s| s.scroll_by(-10, 0)));
        wb.update_in(vcx, |wb, window, cx| {
            wb.start_scroll_repeat(Axis::Rows, -1, None, window, cx);
        });
        wait(vcx, 2000);
        assert_eq!(top(&wb, vcx), 0);
        assert!(wb.read_with(vcx, |wb, _| wb.scroll_repeat.is_some()));
    }

    #[gpui::test]
    fn a_held_lane_pages_until_the_thumb_reaches_the_pointer(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let (bar, page) = wb.read_with(vcx, |wb, _| {
            let bar = wb.state.scroll_bar(Axis::Rows);
            (bar, i64::from(bar.visible))
        });
        // A lane 400 pixels long from y = 100, pressed 300 pixels down.
        let (start, len, at) = (100., 400., 300.);
        let by = lane_page(bar, len, at).unwrap();
        assert_eq!(by, page, "below the thumb, a page down");
        wb.update_in(vcx, |wb, window, cx| {
            wb.start_scroll_repeat(Axis::Rows, by, Some((start, len, start + at)), window, cx);
        });
        wait(vcx, 5000);
        let (bar, origin) = wb.read_with(vcx, |wb, _| {
            (wb.state.scroll_bar(Axis::Rows), wb.state.origin().row)
        });
        assert!(origin >= page as u32, "it paged more than once: {origin}");
        assert_eq!(
            lane_page(bar, len, at),
            None,
            "and stopped with the thumb under it"
        );
    }

    #[test]
    fn the_lane_pages_towards_the_press() {
        let bar = ScrollBar {
            first: 0,
            end: 100,
            origin: 40,
            visible: 20,
        };
        let (offset, thumb) = bar.thumb(200., THUMB_MIN);
        assert_eq!(lane_page(bar, 200., offset - 1.), Some(-20));
        assert_eq!(lane_page(bar, 200., offset), None);
        assert_eq!(lane_page(bar, 200., offset + thumb - 1.), None);
        assert_eq!(lane_page(bar, 200., offset + thumb), Some(20));
    }
}

#[cfg(test)]
mod split_click_tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, point};
    use zcel_core::PaneId;

    #[gpui::test]
    fn a_click_in_a_pane_right_of_a_split_lands_on_the_cell_under_it(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        // Split at D6, so the right panes start at column D.
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select(CellRef::new(5, 3), false);
                s.split_view();
            })
        });
        vcx.run_until_parked();
        for (pane, target) in [
            (PaneId::BottomRight, CellRef::new(8, 5)),
            (PaneId::BottomLeft, CellRef::new(8, 1)),
            (PaneId::TopRight, CellRef::new(2, 4)),
        ] {
            let at = wb.update(vcx, |wb, _| {
                let active = wb.state.active_pane();
                wb.state.enter_pane(pane);
                let b = wb.state.pane_bounds(pane);
                let (header_w, header_h) = wb.header_size();
                let x =
                    b.left + header_w + wb.col_x(target.col) + wb.state.col_width(target.col) / 2.;
                let y = b.top
                    + wb.grid_top()
                    + header_h
                    + wb.row_y(target.row)
                    + wb.state.row_height(target.row) / 2.;
                wb.state.enter_pane(active);
                point(px(x), px(y))
            });
            vcx.simulate_click(at, Modifiers::none());
            vcx.run_until_parked();
            assert_eq!(
                wb.read_with(vcx, |wb, _| wb.state.active()),
                target,
                "{pane:?}"
            );
        }
    }
}

#[cfg(test)]
mod scroll_drag_tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, point};

    /// The vertical thumb pressed and dragged down past the bottom of the
    /// window, over the zoom slider in the status bar: the sheet scrolls
    /// as far as the bar reached when the drag began, the thumb stays at
    /// the end of its lane under the pointer, the zoom stays as it was,
    /// and letting go there ends the drag.
    #[gpui::test]
    fn a_thumb_dragged_off_its_bar_scrolls_and_does_not_zoom(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        let (press, over_slider, lane) = wb.update_in(vcx, |wb, window, _| {
            let x = wb.sheet_width(window) - SCROLL_BAR / 2.;
            let (_, header_h) = wb.header_size();
            let len = header_h + wb.state.viewport_height();
            let lane = scroll_lane((wb.grid_top(), len));
            let slider = wb.zoom_track_left.expect("the zoom slider is drawn");
            let bottom = f32::from(window.viewport_size().height) - 4.;
            (
                point(px(x), px(lane.0 + 4.)),
                point(px(slider + 4.), px(bottom)),
                lane,
            )
        });
        assert!(over_slider.y > px(lane.0 + lane.1), "below the lane");
        vcx.simulate_mouse_down(press, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        let held = match wb.read_with(vcx, |wb, _| wb.drag) {
            Drag::Scroll { bar, .. } => bar,
            drag => panic!("the press took hold of the thumb: {drag:?}"),
        };
        vcx.simulate_mouse_move(over_slider, Some(MouseButton::Left), Modifiers::none());
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.state.zoom(), 1., "the slider was not dragged");
            assert_eq!(wb.state.origin().row, held.end - held.visible);
            let (bar, dragging) = wb.shown_scroll_bar(Axis::Rows);
            assert!(dragging);
            let (offset, len) = bar.thumb(lane.1, THUMB_MIN);
            assert_eq!(offset + len, lane.1, "the thumb is at the lane's end");
        });
        // Back up over the cells, off the bar to the left: still dragged.
        vcx.simulate_mouse_move(
            point(px(40.), px(lane.0 + 4.)),
            Some(MouseButton::Left),
            Modifiers::none(),
        );
        vcx.run_until_parked();
        assert_eq!(wb.read_with(vcx, |wb, _| wb.state.origin().row), 0);
        vcx.simulate_mouse_up(over_slider, MouseButton::Left, Modifiers::none());
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(wb.drag, Drag::None);
            assert_eq!(wb.state.zoom(), 1.);
        });
    }
}

#[cfg(test)]
mod areas_tests;

#[cfg(test)]
mod entry_tests;

#[cfg(test)]
mod range_pick_tests;

#[cfg(test)]
mod integration_tests;

#[cfg(test)]
mod header_edge_tests {
    use super::*;
    use gpui::{Modifiers, TestAppContext, point};

    /// As Excel's AutoFit does while the sheet shows formulas: the column
    /// is as wide as the formula, and half that when it shows values.
    #[gpui::test]
    fn a_column_is_fitted_to_the_formulas_shown(cx: &mut TestAppContext) {
        let mut book = Book::new();
        let sheet = book.first_sheet();
        let formula = "=1+1+1+1+1+1+1+1+1+1+1+1+1+1";
        book.set_input(sheet, "A1".parse().unwrap(), formula)
            .unwrap();
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        wb.update_in(vcx, |wb, window, cx| {
            let values = wb.fitted_width(0, window).unwrap();
            wb.update(cx, GridState::toggle_show_formulas);
            let shown = wb.fitted_width(0, window).unwrap();
            let drawn = styling::styled_text_width(window, formula, &CellStyle::default());
            // Counted in the screen's own pixels.
            let scale = window.scale_factor();
            assert!(shown / scale >= drawn, "{shown} {values}");
            assert!(shown > values);
            wb.update(cx, |s| s.fit_col_width(0, shown));
            let width = wb.state.col_width(0) * scale;
            assert!((width - shown).abs() <= 2., "{width} {shown}");
        });
    }

    #[gpui::test]
    fn a_press_just_past_a_column_edge_resizes_and_selects_nothing(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.run_until_parked();
        let (left_of_c, y) = wb.read_with(vcx, |wb, _| {
            let (header_w, header_h) = wb.header_size();
            (header_w + wb.col_x(2), wb.grid_top() + header_h / 2.)
        });
        // A pixel into C's header, on B's right edge: B is resized.
        vcx.simulate_mouse_down(
            point(px(left_of_c + 1.), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        vcx.run_until_parked();
        let (drag, selection) = wb.read_with(vcx, |wb, _| (wb.drag, wb.state.selection()));
        assert!(
            matches!(
                drag,
                Drag::Resize {
                    line: Line::Column(1),
                    ..
                }
            ),
            "{drag:?}"
        );
        assert_eq!(selection.to_string(), "A1", "C is not selected");
        vcx.simulate_mouse_up(
            point(px(left_of_c + 1.), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        // Further in, the press selects C.
        vcx.simulate_click(point(px(left_of_c + 10.), px(y)), Modifiers::none());
        vcx.run_until_parked();
        assert_eq!(
            wb.read_with(vcx, |wb, _| wb.state.selection().to_string()),
            "C:C"
        );
        // A pixel before the edge, B is resized too.
        vcx.simulate_mouse_down(
            point(px(left_of_c - 1.), px(y)),
            MouseButton::Left,
            Modifiers::none(),
        );
        vcx.run_until_parked();
        let drag = wb.read_with(vcx, |wb, _| wb.drag);
        assert!(
            matches!(
                drag,
                Drag::Resize {
                    line: Line::Column(1),
                    ..
                }
            ),
            "{drag:?}"
        );
    }

    /// Typed into the window, as read off Excel: a date and a long number
    /// widen their columns, decimals that can go and text do not.
    #[gpui::test]
    fn typing_widens_columns_for_numbers_that_do_not_fit(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        vcx.run_until_parked();
        let entries = [
            ("12/14/2026 13:45", true),
            ("123456789012345", true),
            ("$1234567.50", true),
            ("0.0000123456789", true),
            ("1234.5678901234", false),
            ("0.123456789012", false),
            ("a text much longer than its column", false),
            ("=1/0", false),
        ];
        for (text, _) in entries {
            vcx.simulate_input(text);
            vcx.simulate_keystrokes("tab");
            vcx.run_until_parked();
        }
        wb.read_with(vcx, |wb, _| {
            for (col, (text, widens)) in entries.iter().enumerate() {
                let setting = wb.state.col_width_setting(col as u32);
                assert_eq!(setting.is_some(), *widens, "{text}");
                assert!(setting.is_none_or(|w| w.fitted));
            }
            // General numbers get room for eleven characters at most.
            let width = |col| wb.state.col_width(col);
            assert!(width(1) < width(0), "{} {}", width(1), width(0));
        });
    }

    #[test]
    fn general_numbers_shorten_as_in_excel() {
        let first = |n: f64| {
            let full = format_general(n);
            shorter_general(n, &full)
                .find(|t| t.len() <= GENERAL_CHARS)
                .unwrap()
        };
        assert_eq!(first(-12345678.25), "-12345678.3");
        assert_eq!(first(123456789.123), "123456789.1");
        assert_eq!(first(-1234567890.12), "-1234567890");
        assert_eq!(first(123456789012.), "1.23457E+11");
        assert_eq!(first(0.00001234567), "1.23457E-05");
    }
}
