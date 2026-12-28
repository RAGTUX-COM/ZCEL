//! Drawings in the window: pictures drawn over the cells where their
//! anchors put them, a placeholder for the objects zcel keeps but cannot
//! draw, selection with handles, dragging to move and resize, and
//! inserting a picture from a file.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use zcel_core::chart::Face;

use gpui::accesskit::Role;
use gpui::{
    Context, CursorStyle, Div, MenuItem, MouseButton, MouseDownEvent, PathPromptOptions, Pixels,
    Point, Stateful, Window, actions, canvas, div, prelude::*, px,
};
use zcel_core::chart::{Align, Chart, FieldButton, Mark};
use zcel_core::shape::geometry::Geometry;
use zcel_core::shape::{Object, ObjectKind, Place};
use zcel_core::{
    CellRange, CellRef, Drawing, DrawingId, DrawingKind, Picture, PictureFormat, SparklineKind,
};

use super::a11y_shell::{Access, on_press};
use super::chart_design::{ELEMENTS_BUTTON, ELEMENTS_GAP};
use super::document::Notice;
use super::picture_images::{PictureImages, ShownPicture};
use super::theme::colors;
use super::{Drag, Workbook};
use crate::state::format_object::FormatPage;
use crate::state::{GridState, Handle, Rect, Snaps};
use crate::workbook::tokens::TokenStyle;

actions!(
    zcel,
    [
        InsertPicture,
        BringToFront,
        SendToBack,
        DeleteDrawing,
        LineSparklines,
        ColumnSparklines,
        WinLossSparklines,
        ClearSparklines,
        SelectFirstObject
    ]
);

/// Side of a resize handle, in pixels.
pub(super) const HANDLE: f32 = 7.;
/// The smallest a drawing can be dragged to, in pixels.
const MIN_SIDE: f32 = 8.;

/// What a chart's layout was made for: the book's revision and the
/// chart's width and height in pixels at 100%.
type LaidOutFor = (u64, u32, u32);

/// A sparkline's cell with the cell's width and height in pixels at 100%.
type SparklineKey = (CellRef, u32, u32);

/// A chart as last laid out: what for, its marks, and the buttons of a
/// PivotChart.
type LaidOut = (LaidOutFor, Rc<[Mark]>, Rc<[FieldButton]>);

/// What the drawings on screen are drawn with.
#[derive(Default)]
pub(super) struct DrawingUi {
    pub(super) pictures: PictureImages,
    /// Each chart on screen laid out, with the revision of the book and
    /// the size (in pixels at 100%) the layout was made for.
    charts: HashMap<DrawingId, LaidOut>,
    /// The sparklines on screen laid out, by cell and cell size (in
    /// pixels at 100%), for the revision of the book they were made at.
    sparklines: (u64, HashMap<SparklineKey, Rc<[Mark]>>),
    pub(super) shapes: super::shapes::ShapeUi,
    pub(super) svgs: super::svgs::SvgUi,
    /// Where the Chart Elements button's menu opens: beside it, as last
    /// drawn.
    pub(super) elements_at: gpui::Point<gpui::Pixels>,
    /// Where the selected timeline is in the window, as last drawn.
    pub(super) timeline_at: Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
    /// The parts of the selected chart, as last laid out.
    pub(super) chart_parts: HashMap<DrawingId, super::chart_parts::PartsLaidOut>,
    /// Where the selected chart is in the window, as last drawn.
    pub(super) chart_at: Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
    /// And the selected diagram.
    pub(super) diagram_at: Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
    /// How large a chart sheet's chart was last laid out, in pixels at
    /// 100%, and how many times that it was drawn.
    pub(super) chart_sheet_at: Option<((f32, f32), f32)>,
}

impl DrawingUi {
    /// What the window paints for a picture (see `picture_images.rs`).
    pub(super) fn image(&mut self, picture: &Arc<Picture>) -> Option<ShownPicture> {
        self.pictures.get(picture)
    }

    /// [`Self::image`] of a picture that was asked for before.
    pub(super) fn seen_image(&self, picture: &Arc<Picture>) -> Option<ShownPicture> {
        self.pictures.seen(picture)
    }

    /// What the sparklines on screen are drawn with.
    #[cfg(test)]
    pub(super) fn sparkline_marks(&self) -> Vec<Rc<[Mark]>> {
        self.sparklines.1.values().cloned().collect()
    }
}

pub(super) fn menu_items() -> Vec<MenuItem> {
    vec![
        MenuItem::separator(),
        super::checkboxes::menu_item(),
        MenuItem::action("Picture…", InsertPicture),
        MenuItem::action("Slicer…", super::slicers::InsertSlicer),
        MenuItem::action("Timeline…", super::timelines::InsertTimeline),
        MenuItem::submenu(gpui::Menu {
            disabled: false,
            name: "Sparklines".into(),
            items: vec![
                MenuItem::action("Line", LineSparklines),
                MenuItem::action("Column", ColumnSparklines),
                MenuItem::action("Win/Loss", WinLossSparklines),
                MenuItem::separator(),
                MenuItem::action("Options\u{2026}", super::sparkline_dialog::SparklineOptions),
                MenuItem::action("Style\u{2026}", super::sparkline_edit::SparklineStyles),
                MenuItem::action(
                    "Edit Group Location & Data\u{2026}",
                    super::sparkline_edit::EditSparklineData,
                ),
                MenuItem::action(
                    "Edit Single Sparkline\u{2019}s Data\u{2026}",
                    super::sparkline_edit::EditSingleSparklineData,
                ),
                MenuItem::separator(),
                MenuItem::action("Group", super::sparkline_edit::GroupSparklines),
                MenuItem::action("Ungroup", super::sparkline_edit::UngroupSparklines),
                MenuItem::separator(),
                MenuItem::action("Clear Selected Sparklines", ClearSparklines),
                MenuItem::action(
                    "Clear Selected Sparkline Groups",
                    super::sparkline_edit::ClearSparklineGroups,
                ),
            ],
        }),
    ]
}

impl Workbook {
    pub(super) fn on_drawing_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &InsertPicture, window, cx| {
            this.choose_pictures(false, window, cx);
        }))
        .on_action(cx.listener(|this, _: &SelectFirstObject, _, cx| {
            this.update(cx, |s| {
                s.enter_drawings();
            });
        }))
        .on_action(cx.listener(|this, _: &BringToFront, _, cx| {
            this.update(cx, |s| s.reorder_drawing(true));
        }))
        .on_action(cx.listener(|this, _: &SendToBack, _, cx| {
            this.update(cx, |s| s.reorder_drawing(false));
        }))
        .on_action(cx.listener(|this, _: &LineSparklines, _, cx| {
            this.insert_sparklines(SparklineKind::Line, cx);
        }))
        .on_action(cx.listener(|this, _: &ColumnSparklines, _, cx| {
            this.insert_sparklines(SparklineKind::Column, cx);
        }))
        .on_action(cx.listener(|this, _: &WinLossSparklines, _, cx| {
            this.insert_sparklines(SparklineKind::WinLoss, cx);
        }))
        .on_action(cx.listener(|this, _: &ClearSparklines, _, cx| {
            this.update(cx, |s| {
                s.clear_sparklines();
            });
        }))
        .on_action(cx.listener(|this, _: &DeleteDrawing, _, cx| {
            this.update(cx, |s| {
                s.delete_drawing();
            });
        }))
    }

    /// The selected drawing as an image for the clipboard, when it is a
    /// picture of a kind other applications take.
    pub(super) fn selected_picture_image(&self) -> Option<gpui::Image> {
        if self.state.editor().is_some() {
            return None;
        }
        // One zcel or Excel did something to is taken as it shows.
        let picture = self.state.selected_drawing()?.kind.plain_picture()?;
        // An SVG too: its bytes are handed over, not drawn.
        let format = gpui_format(picture.format)?;
        Some(gpui::Image::from_bytes(format, picture.bytes.to_vec()))
    }

    /// Draws the selected numbers as sparklines, saying why not if it
    /// cannot.
    fn insert_sparklines(&mut self, kind: SparklineKind, cx: &mut Context<Self>) {
        if self.is_modal() {
            return;
        }
        let mut refused = None;
        self.update(cx, |s| refused = s.insert_sparklines(kind).err());
        if let Some(why) = refused {
            self.notice = Some(Notice::error(why));
            cx.notify();
        }
    }

    /// The sparklines of the cells on screen, each painted in its cell.
    pub(super) fn sparkline_layer(&mut self, (w, h): (f32, f32)) -> Vec<gpui::AnyElement> {
        let sheet = self.state.sheet();
        let Some(sparklines) = self.state.book.sparklines(sheet).filter(|s| !s.is_empty()) else {
            self.drawings.sparklines.1.clear();
            return Vec::new();
        };
        // Layouts hold until the book changes.
        if self.drawings.sparklines.0 != self.state.revision() {
            self.drawings.sparklines = (self.state.revision(), HashMap::new());
        }
        let origin = self.state.origin();
        let last_row = self
            .state
            .rows_on_screen(h)
            .last()
            .copied()
            .unwrap_or(origin.row);
        let last_col = (origin.col + self.state.visible_cols() + 1).min(zcel_core::MAX_COLS - 1);
        let shown = CellRange::new(CellRef::new(0, 0), CellRef::new(last_row, last_col));
        let zoom = self.state.zoom();
        let mut out = Vec::new();
        for (group, sparkline) in sparklines.in_range(shown) {
            let cell = sparkline.at;
            if !self.cell_on_screen(cell) {
                continue;
            }
            let (x, y) = (self.col_x(cell.col), self.row_y(cell.row));
            if x > w || y > h {
                continue;
            }
            // A merged cell's sparkline has all of it.
            let (cw, ch) = match self.state.merge_at(cell) {
                Some(merge) => (
                    self.state.col_span(merge.start.col, merge.end.col + 1),
                    self.state.row_span(merge.start.row, merge.end.row + 1),
                ),
                None => (
                    self.state.col_width(cell.col),
                    self.state.row_height(cell.row),
                ),
            };
            let key = (cell, (cw / zoom).round() as u32, (ch / zoom).round() as u32);
            let marks = match self.drawings.sparklines.1.get(&key) {
                Some(marks) => marks.clone(),
                None => {
                    let values = self.state.book.sparkline_values(sheet, group, sparkline);
                    let dates = self.state.book.sparkline_dates(sheet, group);
                    let shared = self.state.book.sparkline_group_range(sheet, group);
                    let marks: Rc<[Mark]> = zcel_core::sparkline_layout(
                        group,
                        &values,
                        dates.as_deref(),
                        shared,
                        (key.1 as f32, key.2 as f32),
                    )
                    .into();
                    self.drawings.sparklines.1.insert(key, marks.clone());
                    marks
                }
            };
            out.push(
                div()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(cw))
                    .h(px(ch))
                    .child(chart_canvas(marks, zoom))
                    .into_any_element(),
            );
        }
        out
    }

    /// A rectangle on the sheet as the cell area shows it, for a drawing
    /// with `anchor`'s scrolling.
    fn on_screen(&self, drawing: &Drawing, sheet: Rect) -> Rect {
        let (still_x, still_y) = self.state.drawing_frozen(&drawing.anchor);
        let (sx, sy) = self.state.scrolled();
        Rect {
            x: sheet.x - if still_x { 0. } else { sx },
            y: sheet.y - if still_y { 0. } else { sy },
            ..sheet
        }
    }

    /// The sheet's drawings, back to front, each clipped to the pane its
    /// corner is in so that scrolled ones pass under frozen cells.
    pub(super) fn drawing_layer(
        &mut self,
        (w, h): (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Div> {
        self.sync_shape_text(window, cx);
        self.drop_other_shapes(window, cx);
        self.drop_unseen_pictures(window, cx);
        self.sync_crop(cx);
        self.sync_samples(window, cx);
        self.drop_whole(window, cx);
        if self.state.drawings().next().is_none() {
            self.drawings.charts.clear();
            return Vec::new();
        }
        let (fw, fh) = (self.state.frozen_width(), self.state.frozen_height());
        let selected = self.state.selected_drawings();
        let dragged = match self.drag {
            Drag::Drawing {
                id,
                handle,
                from,
                now,
                ..
            } => Some((id, handle, from, now)),
            _ => None,
        };
        let drawings: Vec<Drawing> = self.state.drawings().cloned().collect();
        let mut out = Vec::new();
        for drawing in drawings {
            let rect = match dragged {
                Some((id, _, _, now)) if id == drawing.id => self.on_screen(&drawing, now),
                // The others selected go along with one that is moved.
                Some((_, None, from, now)) if selected.contains(&drawing.id) => {
                    let rect = self.state.drawing_rect(&drawing.anchor);
                    Rect {
                        x: rect.x + now.x - from.x,
                        y: rect.y + now.y - from.y,
                        ..rect
                    }
                }
                _ => self
                    .turning_rect(&drawing)
                    .unwrap_or_else(|| self.state.drawing_rect(&drawing.anchor)),
            };
            let (still_x, still_y) = self.state.drawing_frozen(&drawing.anchor);
            let (left, top) = (if still_x { 0. } else { fw }, if still_y { 0. } else { fh });
            let id = drawing.id;
            let drawn = match &drawing.kind {
                DrawingKind::Shape(object) => object.is_drawn(),
                // One that nothing was done to is painted outright.
                kind @ DrawingKind::Picture(_) => {
                    let shown = self.shape_tools.previewed(id);
                    shown
                        .map_or(kind, |(d, _)| &d.kind)
                        .plain_picture()
                        .is_none()
                }
                kind => kind.has_marks(),
            };
            if !self.state.drawing_shown(&drawing) {
                continue;
            }
            // One being cropped shows all of its image, with what is cut
            // off of it dark.
            if self.pictures.crop.as_ref().is_some_and(|c| c.id == id) {
                let layer = self.crop_layer(&drawing, rect, window, cx);
                let frame = div()
                    .absolute()
                    .left(px(self.in_pane_x(rect, (left, w))))
                    .top(px(rect.y - top))
                    .w(px(rect.w))
                    .h(px(rect.h))
                    .children(layer);
                out.push(self.pane_clip((left, top, w, h)).child(frame));
                continue;
            }
            if drawn {
                let shape = self.shape_frame(&drawing, rect, (left, top, w, h), window, cx);
                if let Some(shape) = shape {
                    out.push(shape);
                }
                continue;
            }
            if rect.x > w || rect.y > h || rect.x + rect.w < left || rect.y + rect.h < top {
                continue;
            }
            let content = match &drawing.kind {
                kind @ DrawingKind::Picture(_)
                    if kind.image().is_some_and(|p| p.format == PictureFormat::Svg) =>
                {
                    kind.image()
                        .cloned()
                        .and_then(|p| self.svg_element(&p, (rect.w, rect.h), window, cx))
                }
                kind @ DrawingKind::Picture(_) => kind
                    .image()
                    .and_then(|p| self.drawings.image(p))
                    .map(|image| {
                        // Painted outright: an `img` element keeps the
                        // image's own proportions whatever size it is given.
                        canvas(
                            move |_, window, cx| image.use_render_image(window, cx),
                            |bounds, data, window, _| {
                                if let Some(data) = data {
                                    let _ = window.paint_image(
                                        bounds,
                                        bounds,
                                        gpui::Corners::default(),
                                        data,
                                        0,
                                        false,
                                    );
                                }
                            },
                        )
                        .size_full()
                        .into_any_element()
                    }),
                DrawingKind::Chart(chart) => {
                    let zoom = self.state.zoom();
                    let size = (rect.w / zoom, rect.h / zoom);
                    Some(self.chart_element(id, chart, size, zoom, window))
                }
                DrawingKind::Slicer(_) => self.slicer_element(id, rect, cx),
                DrawingKind::Timeline(_) => self.timeline_element(id, rect, cx),
                DrawingKind::Shape(_)
                | DrawingKind::Control(_)
                | DrawingKind::Diagram(_)
                | DrawingKind::Embedded(_)
                | DrawingKind::Signature(_)
                | DrawingKind::Other(_) => None,
            }
            .unwrap_or_else(|| placeholder(&drawing).into_any_element());
            let buttons = self.chart_field_buttons(id, rect, self.state.zoom(), cx);
            let is_selected = selected.contains(&id);
            let alone = is_selected && selected.len() == 1;
            let press: super::a11y_shell::Press = Rc::new(move |this, _, cx| {
                this.update(cx, |s| s.select_drawing(Some(id)));
            });
            let frame =
                drawing_access(&drawing, is_selected).apply(div().id(("drawing", u64::from(id.0))));
            let mut frame = on_press(frame, cx, press)
                .absolute()
                .left(px(self.in_pane_x(rect, (left, w))))
                .top(px(rect.y - top))
                .w(px(rect.w))
                .h(px(rect.h))
                .occlude()
                .cursor(CursorStyle::OpenHand)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.drawing_mouse_down(id, None, event, window, cx);
                    }),
                )
                // The frame hides the window's own handlers from the
                // pointer while it is over it, which is where a drag of
                // it runs and ends.
                .on_mouse_move(cx.listener(Self::on_mouse_move))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                        this.end_drag((event.modifiers.control, event.modifiers.alt), cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        let id = this.drawing_at(event.position).unwrap_or(id);
                        this.drawing_context_menu(id, event.position, cx);
                    }),
                )
                .child(content)
                .children(buttons);
            if is_selected {
                frame = frame.children(match drawing.kind {
                    DrawingKind::Picture(_) => self.shape_handles(&drawing, rect, alone, cx),
                    _ => handles(id, rect, cx),
                });
            }
            if let (true, DrawingKind::Chart(chart)) = (alone, &drawing.kind) {
                let zoom = self.state.zoom();
                let size = (rect.w / zoom, rect.h / zoom);
                frame = frame.children(self.chart_part_layer(id, chart, size, zoom, window, cx));
            }
            // Beside the chart, or inside it where the window ends.
            let elements = (alone
                && dragged.is_none()
                && matches!(drawing.kind, DrawingKind::Chart(_)))
            .then(|| {
                let beside = rect.x + rect.w + ELEMENTS_GAP;
                let x = if beside + ELEMENTS_BUTTON <= w {
                    beside
                } else {
                    rect.x + rect.w - ELEMENTS_BUTTON - ELEMENTS_GAP
                };
                let x = self.in_pane_x(
                    Rect {
                        x,
                        w: ELEMENTS_BUTTON,
                        ..rect
                    },
                    (left, w),
                );
                self.chart_elements_button(cx)
                    .absolute()
                    .left(px(x))
                    .top(px(rect.y.max(top) - top))
            });
            out.push(
                self.pane_clip((left, top, w, h))
                    .child(frame)
                    .children(elements),
            );
        }
        out
    }

    /// A shape in its frame, clipped to its pane (`left`, `top`, `right`
    /// and `bottom` of `clip`), if any of it shows there. A press goes
    /// through it to the cells, which ask what is drawn where they were
    /// pressed (see [`Self::drawing_at`]).
    fn shape_frame(
        &mut self,
        drawing: &Drawing,
        rect: Rect,
        clip: (f32, f32, f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let zoom = self.state.zoom();
        let (id, size) = (drawing.id, (rect.w / zoom, rect.h / zoom));
        let [l, t, r, b] = self
            .lay_out_shape(id, size, window, cx)?
            .map(|v| v as f32 * zoom);
        let (left, top, right, bottom) = clip;
        if rect.x + l > right || rect.y + t > bottom || rect.x + r < left || rect.y + b < top {
            return None;
        }
        let content = self.shape_element(id, zoom, window, cx);
        let all = self.state.selected_drawings();
        let (selected, alone) = (all.contains(&id), all.len() == 1);
        let frame = div().id(("shape", u64::from(id.0)));
        let frame = if self.state.is_control(id) {
            self.control_access(drawing, frame, cx)
        } else {
            let press: super::a11y_shell::Press = Rc::new(move |this, _, cx| {
                this.update(cx, |s| s.select_drawing(Some(id)));
            });
            on_press(drawing_access(drawing, selected).apply(frame), cx, press)
        };
        let members = match &drawing.kind {
            DrawingKind::Control(_) => self.control_options(id, rect, cx),
            DrawingKind::Shape(object) => members_told(object, (rect.w, rect.h)),
            DrawingKind::Diagram(diagram) if selected && alone => {
                self.diagram_shape_layer(diagram, (rect.w, rect.h), cx)
            }
            DrawingKind::Diagram(diagram) => members_told(&diagram.object, (rect.w, rect.h)),
            _ => Vec::new(),
        };
        let frame = frame
            .absolute()
            .left(px(self.in_pane_x(rect, (left, right))))
            .top(px(rect.y - top))
            .w(px(rect.w))
            .h(px(rect.h))
            .children(content)
            .children(members)
            .children(self.shape_text_layer(drawing, rect, window, cx));
        let handles = match drawing.kind {
            _ if !selected => Vec::new(),
            DrawingKind::Shape(_) | DrawingKind::Picture(_) => {
                self.shape_handles(drawing, rect, alone, cx)
            }
            _ => handles(id, rect, cx),
        };
        let frame = frame.children(handles);
        Some(self.pane_clip(clip).child(frame))
    }

    /// Selects a drawing and opens its menu at `position`.
    pub(super) fn drawing_context_menu(
        &mut self,
        id: DrawingId,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if self.state.is_grouped() {
            return;
        }
        if !self.state.selected_drawings().contains(&id) {
            self.update(cx, |s| s.select_drawing(Some(id)));
        }
        if !self.state.may_select_drawing(id) {
            return;
        }
        let several = self.state.selected_drawings().len() > 1;
        let text = (!several && self.state.takes_text(id)).then(|| {
            [
                MenuItem::action("Edit Text", super::shape_tools::EditShapeText),
                MenuItem::separator(),
            ]
        });
        let group = match (self.state.can_group(), self.state.can_ungroup()) {
            (true, _) => vec![MenuItem::action("Group", super::shape_tools::GroupDrawings)],
            (_, true) => vec![MenuItem::action(
                "Ungroup",
                super::shape_tools::UngroupDrawings,
            )],
            _ => Vec::new(),
        };
        if let Some((_, slicer)) = self.state.selected_slicer().filter(|_| !several) {
            let items = self.slicer_menu(&slicer);
            self.open_menu(items, position, cx);
            return;
        }
        if let Some((_, timeline)) = self.state.selected_timeline().filter(|_| !several) {
            let items = self.timeline_menu(&timeline);
            self.open_menu(items, position, cx);
            return;
        }
        let edit = self.state.selected_chart().map(|_| {
            [
                MenuItem::action("Edit Chart\u{2026}", super::charts::EditChart),
                MenuItem::separator(),
            ]
        });
        let diagram = self.state.selected_diagram().map(|(_, diagram)| {
            let mut items = vec![MenuItem::action(
                "Edit Text\u{2026}",
                super::diagrams::EditSmartArt,
            )];
            items.extend(super::diagrams::design_menu(&diagram));
            items.push(MenuItem::separator());
            items
        });
        let format = self.state.is_control(id).then(|| {
            [
                MenuItem::action(
                    "Format Control\u{2026}",
                    super::format_control::FormatControl,
                ),
                MenuItem::separator(),
            ]
        });
        let signature = self.state.selected_signature_line();
        let signature = signature.map(|_| super::signature_line::line_menu());
        let picture = (!several && self.on_picture()).then(|| {
            [
                MenuItem::submenu(gpui::Menu {
                    disabled: false,
                    name: "Change Picture".into(),
                    items: super::picture_tools::change_menu(),
                }),
                MenuItem::action("Crop", super::picture_tools::CropPicture),
                MenuItem::separator(),
            ]
        });
        let copies = self.state.copies_drawing().then(|| {
            [
                MenuItem::action("Cut", super::Cut),
                MenuItem::action("Copy", super::Copy),
                MenuItem::action("Paste", super::Paste),
                MenuItem::separator(),
            ]
        });
        let kinds = self.state.format_pages(false);
        let object = kinds.contains(&FormatPage::FillLine).then(|| {
            let page = |name: &'static str, page| {
                MenuItem::action(name, super::format_pane::FormatObjectOn { page })
            };
            if self.state.selected_chart().is_some() && !several {
                let name = format!("{}\u{2026}", self.state.format_title());
                let on = super::format_pane::FormatObjectOn {
                    page: FormatPage::Options,
                };
                return vec![MenuItem::separator(), MenuItem::action(name, on)];
            }
            let name = match kinds.contains(&FormatPage::Picture) {
                true => "Format Picture\u{2026}",
                false => "Format Shape\u{2026}",
            };
            vec![
                MenuItem::separator(),
                page("Size and Properties\u{2026}", FormatPage::Size),
                page(name, FormatPage::FillLine),
            ]
        });
        let object = object.into_iter().flatten();
        self.open_menu(
            edit.into_iter()
                .chain(format)
                .flatten()
                .chain(signature.into_iter().flatten())
                .chain(diagram.into_iter().flatten())
                .chain(copies.into_iter().flatten())
                .chain(picture.into_iter().flatten())
                .chain(text.into_iter().flatten())
                .chain(group)
                .chain([
                    MenuItem::action("Bring to Front", BringToFront),
                    MenuItem::action("Bring Forward", super::shape_tools::BringForward),
                    MenuItem::action("Send to Back", SendToBack),
                    MenuItem::action("Send Backward", super::shape_tools::SendBackward),
                    MenuItem::separator(),
                    MenuItem::action("View Alt Text\u{2026}", super::access_pane::AltText),
                    MenuItem::separator(),
                    MenuItem::action("Delete", DeleteDrawing),
                ])
                .chain(object)
                .collect(),
            position,
            cx,
        );
    }

    /// The chart of drawing `id` laid out `size` pixels large at 100% and
    /// drawn `zoom` times that. The layout is kept until the book changes.
    pub(super) fn chart_element(
        &mut self,
        id: DrawingId,
        chart: &Chart,
        size: (f32, f32),
        zoom: f32,
        window: &Window,
    ) -> gpui::AnyElement {
        let key = (
            self.state.revision(),
            size.0.round() as u32,
            size.1.round() as u32,
        );
        let marks = match self.drawings.charts.get(&id) {
            Some((cached, marks, _)) if *cached == key => marks.clone(),
            _ => {
                let data = self.state.book.chart_data(self.state.sheet(), chart);
                let measure = |text: &str, size: f32, face: Face| {
                    f32::from(chart_line(window, text, size, face, 0).width)
                };
                let size = (key.1 as f32, key.2 as f32);
                let marks: Rc<[Mark]> =
                    zcel_core::chart::layout(chart, &data, size, &measure).into();
                let buttons = zcel_core::chart::field_buttons(chart, &data, size, &measure);
                let laid_out = (key, marks.clone(), buttons.into());
                self.drawings.charts.insert(id, laid_out);
                marks
            }
        };
        chart_canvas(marks, zoom).into_any_element()
    }

    /// The buttons a PivotChart just laid out by [`Self::chart_element`]
    /// has for its table's fields; none on any other drawing.
    pub(super) fn chart_field_buttons(
        &self,
        id: DrawingId,
        rect: Rect,
        zoom: f32,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        match self.drawings.charts.get(&id) {
            Some((_, _, buttons)) if !buttons.is_empty() => {
                self.field_button_layer(id, &buttons.clone(), rect, zoom, cx)
            }
            _ => Vec::new(),
        }
    }

    /// Selects the drawing and starts dragging it, or one of its handles.
    pub(super) fn drawing_mouse_down(
        &mut self,
        id: DrawingId,
        handle: Option<Handle>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        // While a calculation is under way a control can be worked, as an
        // entry in its cell is.
        let pressed = self.drawing_at(event.position).unwrap_or(id);
        let works = handle.is_none() && self.state.is_control(pressed);
        if self.is_held() || (self.is_calculating() && !works) {
            return;
        }
        window.focus(&self.focus, cx);
        self.close_menu(cx);
        if handle.is_none()
            && (self.begin_shape(event, cx) || self.press_clear_color(event.position, cx))
        {
            return;
        }
        self.finish_crop(cx);
        // A shape in front of a picture is pressed where it is drawn.
        let id = match handle {
            None => self.drawing_at(event.position).unwrap_or(id),
            Some(_) => id,
        };
        if handle.is_none() && self.control_mouse_down(id, event, window, cx) {
            return;
        }
        // While sheets are grouped no drawing is picked up.
        if self.state.is_grouped() {
            return;
        }
        let keys = event.modifiers;
        let was_selected = self.state.selected_drawings() == [id];
        self.press_drawing(id, handle.is_some(), keys.shift || keys.control, cx);
        // Protection keeps it from being selected: the press does nothing.
        if !self.state.may_select_drawing(id) {
            return;
        }
        // A press inside the chart selected picks a part of it, and only
        // one on its area goes on to move it.
        let moves = handle.is_some() || self.press_chart_part(id, was_selected, event, window, cx);
        if handle.is_none() {
            self.press_diagram(id, was_selected, event, cx);
        }
        // A double click selects the chart's or the picture's first tab
        // of the ribbon, as Excel does.
        if handle.is_none() && event.click_count == 2 {
            self.ribbon_opened_drawing(cx);
        }
        // A double click on a chart opens it for editing.
        if handle.is_none() && event.click_count == 2 && self.state.selected_chart().is_some() {
            self.open_chart_dialog(window, cx);
            return;
        }
        // On a signature line, where Excel signs, it asks for the setup.
        if handle.is_none() && event.click_count == 2 && self.state.signature_line(id).is_some() {
            self.set_up_signature_line(id, window, cx);
            return;
        }
        if handle.is_none() && event.click_count == 2 && self.edit_smartart(id, window, cx) {
            return;
        }
        // On a shape that has or takes text, it goes in the text.
        if handle.is_none() && event.click_count == 2 && self.type_in_shape(id, None, window, cx) {
            self.point_shape_text(event.position, 1, false, cx);
            return;
        }
        let Some(drawing) = self.state.book.drawing(self.state.sheet(), id) else {
            return;
        };
        let from = self.state.anchor_rect(&drawing.anchor);
        // On a right-to-left sheet the handle at the left of the frame
        // pulls the side further along the sheet.
        let handle = handle.map(|h| Handle {
            dx: self.state.across(i64::from(h.dx)) as i8,
            ..h
        });
        if !moves {
            cx.notify();
            return;
        }
        // A drag protection would put back does not start, and a press is
        // no change to refuse.
        let selected = self.state.selected_drawings();
        if !selected.contains(&id) || selected.iter().any(|id| self.state.is_kept(*id)) {
            cx.notify();
            return;
        }
        self.drag = Drag::Drawing {
            id,
            handle,
            grab: (f32::from(event.position.x), f32::from(event.position.y)),
            from,
            now: from,
        };
        cx.notify();
    }

    /// Follows the pointer with the drawing being dragged. Says whether
    /// one is.
    pub(super) fn drag_drawing(
        &mut self,
        position: Point<Pixels>,
        (shift, alt): (bool, bool),
        cx: &mut Context<Self>,
    ) -> bool {
        let Drag::Drawing {
            id,
            handle,
            grab,
            from,
            ..
        } = self.drag
        else {
            return false;
        };
        let delta = (
            self.state.sheet_dx(f32::from(position.x) - grab.0),
            f32::from(position.y) - grab.1,
        );
        let snaps = self.snaps_with(alt);
        // The sides of a turned shape are not along the lines.
        let turned = self
            .state
            .book
            .drawing(self.state.sheet(), id)
            .is_some_and(|d| match &d.kind {
                DrawingKind::Shape(o) | DrawingKind::Picture(o) => o.place.turn != 0.,
                _ => false,
            });
        // A press that has not moved is no drag, on a line or off it.
        let delta =
            if snaps == Snaps::default() || delta == (0., 0.) || (turned && handle.is_some()) {
                delta
            } else {
                let dragged = self.state.selected_drawings();
                self.state.snapped(from, handle, delta, snaps, &dragged)
            };
        let now = match handle {
            // What has its aspect ratio locked, as a picture has at first,
            // keeps its proportions from a corner unless Shift is held;
            // anything else keeps them only while it is.
            Some(handle) => {
                let drawing = self.state.book.drawing(self.state.sheet(), id);
                let kind = drawing.map(|d| &d.kind);
                let locked = drawing.is_some_and(|d| d.rules.keeps_ratio);
                // A line across or down has no height or no width.
                let least = match kind {
                    Some(DrawingKind::Shape(_)) => 0.,
                    _ => MIN_SIDE,
                };
                match kind {
                    Some(DrawingKind::Shape(object) | DrawingKind::Picture(object)) => {
                        let (place, keep) = (&object.place, locked != shift);
                        super::shape_tools::pull_turned(handle, from, place, delta, keep, least)
                    }
                    _ => handle.pull(from, delta, shift, least),
                }
            }
            None => Rect {
                x: (from.x + delta.0).max(0.),
                y: (from.y + delta.1).max(0.),
                ..from
            },
        };
        self.drag = Drag::Drawing {
            id,
            handle,
            grab,
            from,
            now,
        };
        cx.notify();
        true
    }

    /// Drops the drawing being dragged where it is.
    pub(super) fn drop_drawing(&mut self, id: DrawingId, now: Rect, cx: &mut Context<Self>) {
        self.update(cx, |s| s.place_drawing(id, now));
    }

    /// Asks for image files and puts each on the sheet at the active cell.
    pub(super) fn choose_pictures(
        &mut self,
        in_cell: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_modal() {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            // A cell holds one picture.
            multiple: !in_cell,
            prompt: Some("Insert".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |wb, cx| {
                wb.insert_picture_files(&paths, in_cell, cx);
            });
        })
        .detach();
    }

    /// Puts the images in `paths` on the sheet at the active cell, as one
    /// step, or in the cell itself.
    pub(super) fn insert_picture_files(
        &mut self,
        paths: &[PathBuf],
        in_cell: bool,
        cx: &mut Context<Self>,
    ) {
        let mut pictures = Vec::new();
        let mut unread = None;
        for path in paths {
            match read_picture(path) {
                Ok(picture) => pictures.push(picture),
                Err(e) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    unread = Some(Notice::error(format!("Couldn't insert {name}: {e}")));
                }
            }
        }
        if !pictures.is_empty() {
            self.update(cx, |s: &mut GridState| {
                if in_cell {
                    for picture in pictures {
                        s.insert_picture_in_cell(picture, None);
                    }
                } else {
                    s.insert_pictures(pictures);
                }
            });
        }
        if unread.is_some() {
            self.notice = unread;
            cx.notify();
        }
    }
}

impl Workbook {
    /// A box over a pane of the grid (its left, top, right and bottom,
    /// counted the way the sheet runs) that cuts off what reaches out of
    /// it. One for each drawing keeps their order across panes.
    fn pane_clip(&self, (left, top, right, bottom): (f32, f32, f32, f32)) -> Div {
        let width = (right - left).max(0.);
        div()
            .absolute()
            .left(px(self.state.view_x(left, width)))
            .top(px(top))
            .w(px(width))
            .h(px((bottom - top).max(0.)))
            .overflow_hidden()
    }

    /// Where `rect` of the cell area starts across such a box that spans
    /// `left..right`: on a right-to-left sheet a drawing stands as far
    /// from the right as its place on the sheet says, as in Excel.
    fn in_pane_x(&self, rect: Rect, (left, right): (f32, f32)) -> f32 {
        crate::state::direction::mirrored(
            self.state.right_to_left(),
            (right - left).max(0.),
            rect.x - left,
            rect.w,
        )
    }
}

/// The image in the file `path`, or why there is none.
pub(super) fn read_picture(path: &std::path::Path) -> Result<Picture, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let extension = path.extension().and_then(|e| e.to_str());
    Picture::from_bytes(bytes, extension)
        .ok_or_else(|| "it is not an image zcel can show".to_owned())
}

/// What a screen reader is told of a drawing, as Excel tells it: an image,
/// in words what sort, by its alternative text or else its name; and that
/// the keyboard is on it while it is selected.
fn drawing_access(drawing: &Drawing, selected: bool) -> Access {
    let of_filter = match &drawing.kind {
        DrawingKind::Slicer(slicer) => Some((&slicer.caption, "Slicer")),
        DrawingKind::Timeline(timeline) => Some((&timeline.caption, "Timeline")),
        _ => None,
    };
    let said = drawing.description.as_deref().filter(|t| !t.is_empty());
    let access = if let Some((caption, what)) = of_filter {
        // One holds buttons to press, which an image does not.
        Access::new(Role::Group, caption.clone()).description(said.unwrap_or(what).to_owned())
    } else {
        let name = match said {
            Some(text) => text.to_owned(),
            None if drawing.decorative => format!("{}: Decorative", drawing.name),
            None => drawing.name.clone(),
        };
        let access = Access::new(Role::Image, name);
        let access = match kind_in_words(&drawing.kind) {
            Some(kind) => access.kind(kind),
            None => access,
        };
        match &drawing.kind {
            DrawingKind::Chart(chart) if !chart.title_input().is_empty() => {
                access.description(chart.title_input())
            }
            DrawingKind::Embedded(_) => access.description("Embedded object"),
            // Who is to sign, which the picture of it shows.
            DrawingKind::Signature(line) if !line.setup.signer.is_empty() => {
                access.description(line.setup.signer.clone())
            }
            _ => access,
        }
    };
    let access = access.selected(selected).current(selected);
    // The words in a shape or a text box are what it says.
    with_words(access, shape_words(drawing))
}

/// Excel's words for what a drawing is.
fn kind_in_words(kind: &DrawingKind) -> Option<String> {
    Some(match kind {
        DrawingKind::Shape(object) => object_in_words(object).to_owned(),
        DrawingKind::Picture(_) => "image".to_owned(),
        DrawingKind::Signature(_) => "signature line".to_owned(),
        DrawingKind::Diagram(_) => "smartart diagram".to_owned(),
        DrawingKind::Chart(chart) => match chart.form() {
            Some(form) => format!("chart: {}", form.name().to_lowercase()),
            None if chart.is_combo() => "chart: combo".to_owned(),
            None => "chart".to_owned(),
        },
        _ => return None,
    })
}

fn object_in_words(object: &Object) -> &'static str {
    match &object.kind {
        ObjectKind::Group { .. } => "grouped object",
        ObjectKind::Shape(shape) if shape.is_picture => "image",
        ObjectKind::Shape(shape) if shape.is_text_box => "textbox",
        _ => "shape",
    }
}

/// `access` with `words` as its value, if there are any.
fn with_words(access: Access, words: Option<String>) -> Access {
    match words {
        Some(words) => access.value(words),
        None => access,
    }
}

/// The text in a shape or a text box as it is read out, an equation in
/// linear form without the marks about it. `None` for one with no text,
/// and for a group or a diagram whose members say it.
pub(super) fn shape_words(drawing: &Drawing) -> Option<String> {
    match &drawing.kind {
        DrawingKind::Shape(object) => words_of(object),
        _ => None,
    }
}

/// The text of `object`, unless it is a group with a name.
fn words_of(object: &Object) -> Option<String> {
    let mut text = String::new();
    if !matches!(object.kind, ObjectKind::Group { .. }) || object.name.is_empty() {
        add_text(object, &mut text);
    }
    (!text.is_empty()).then_some(text)
}

/// The members of a group `size` large, in it, for a screen reader alone.
/// Those of a group within it are among them, as in Excel.
fn members_told(object: &Object, size: (f32, f32)) -> Vec<gpui::AnyElement> {
    let mut found = Vec::new();
    add_members(object, [0., 0., size.0, size.1].map(f64::from), &mut found);
    let element = |(n, (member, [x, y, w, h])): (usize, (&Object, [f64; 4]))| {
        // A shape of a diagram has no name, and is known by its form.
        let drawn = match &member.kind {
            ObjectKind::Group { members, .. } => members.first().unwrap_or(member),
            _ => member,
        };
        let form = drawn.shape().and_then(|shape| match &shape.geometry {
            Geometry::Preset { name, .. } => zcel_core::shape::gallery::label_of(name),
            _ => None,
        });
        let name = match &member.description {
            Some(text) => text.as_str(),
            None if member.name.is_empty() => form.unwrap_or("Shape"),
            None => &member.name,
        };
        let access = Access::new(Role::Image, name.to_owned()).kind(object_in_words(drawn));
        with_words(access, words_of(member))
            .apply(div().id(("member", n)))
            .absolute()
            .left(px(x as f32))
            .top(px(y as f32))
            .w(px(w as f32))
            .h(px(h as f32))
            .into_any_element()
    };
    found.into_iter().enumerate().map(element).collect()
}

/// Adds the shapes and pictures of a group that lies at `at` to `out`,
/// with where they are. Turning is left out: a reader is given a box.
fn add_members<'a>(group: &'a Object, at: [f64; 4], out: &mut Vec<(&'a Object, [f64; 4])>) {
    /// The most a reader is told of.
    const MOST: usize = 500;
    let ObjectKind::Group { space, members, .. } = &group.kind else {
        return;
    };
    let scale = |of: f64, to: f64| if of > 0. { to / of } else { 1. };
    // A diagram has no plane of its own: its shapes lie as they are drawn.
    let by = match space[2] > 0. {
        true => (scale(space[2], at[2]), scale(space[3], at[3])),
        false => {
            let far =
                |end: fn(&Place) -> f64| members.iter().map(|m| end(&m.place)).fold(0., f64::max);
            let both = scale(far(|p| p.x + p.w), at[2]).min(scale(far(|p| p.y + p.h), at[3]));
            (both, both)
        }
    };
    for member in members.iter().filter(|m| !m.hidden) {
        let place = &member.place;
        let (w, h) = (place.w * by.0, place.h * by.1);
        let (mut x, mut y) = ((place.x - space[0]) * by.0, (place.y - space[1]) * by.1);
        if group.place.flip_h {
            x = at[2] - x - w;
        }
        if group.place.flip_v {
            y = at[3] - y - h;
        }
        let place = [at[0] + x, at[1] + y, w, h];
        if out.len() >= MOST {
            return;
        }
        match &member.kind {
            ObjectKind::Group { .. } if !member.name.is_empty() => add_members(member, place, out),
            _ => out.push((member, place)),
        }
    }
}

/// Adds the text of a shape, or of a group's shapes a line each, to `out`,
/// as far as a screen reader would read it out.
fn add_text(object: &Object, out: &mut String) {
    const MOST: usize = 2000;
    match &object.kind {
        ObjectKind::Shape(shape) => {
            let text = shape.text.as_ref().map(|t| t.plain()).unwrap_or_default();
            let marks = zcel_core::math::edit::is_zone_mark;
            let text: String = text.chars().filter(|c| !marks(*c)).collect();
            let text = text.trim();
            if !text.is_empty() && out.len() < MOST {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.extend(text.chars().take(MOST));
            }
        }
        ObjectKind::Group { members, .. } => {
            for member in members {
                add_text(member, out);
            }
        }
        ObjectKind::Unknown(_) => {}
    }
}

/// The outline of the selected drawing, `rect` large, and the handles on it.
fn handles(id: DrawingId, rect: Rect, cx: &mut Context<Workbook>) -> Vec<gpui::AnyElement> {
    let outline = div()
        .absolute()
        .inset_0()
        .border_1()
        .border_color(colors::grid_selection());
    let mut out = vec![outline.into_any_element()];
    out.extend(Handle::ALL.map(|handle| {
        let at = |pull: i8, len: f32| match pull {
            -1 => -HANDLE / 2.,
            0 => (len - HANDLE) / 2.,
            _ => len - HANDLE / 2.,
        };
        div()
            .absolute()
            .left(px(at(handle.dx, rect.w)))
            .top(px(at(handle.dy, rect.h)))
            .w(px(HANDLE))
            .h(px(HANDLE))
            .bg(colors::cell_bg())
            .border_1()
            .border_color(colors::grid_selection())
            .occlude()
            .cursor(resize_cursor(handle))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.drawing_mouse_down(id, Some(handle), event, window, cx);
                }),
            )
            .on_mouse_move(cx.listener(Workbook::on_mouse_move))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseUpEvent, _, cx| {
                    let keys = (event.modifiers.control, event.modifiers.alt);
                    this.end_drag(keys, cx);
                }),
            )
            .into_any_element()
    }));
    out
}

/// The pointer over a handle: along the ways it pulls.
pub(super) fn resize_cursor(handle: Handle) -> CursorStyle {
    match (handle.dx, handle.dy) {
        (0, _) => CursorStyle::ResizeUpDown,
        (_, 0) => CursorStyle::ResizeLeftRight,
        (dx, dy) if dx == dy => CursorStyle::ResizeUpLeftDownRight,
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

/// The font of a chart's text of `face`: the window's, unless it names
/// its own.
fn chart_font(window: &Window, face: Face) -> gpui::Font {
    let mut font = window.text_style().font();
    if let Some(family) = face.family {
        font.family = family.name().into();
    }
    if face.bold {
        font.weight = gpui::FontWeight::BOLD;
    }
    if face.italic {
        font.style = gpui::FontStyle::Italic;
    }
    font
}

/// One line of a chart's text, shaped at `size` pixels in `color`.
pub(super) fn chart_line(
    window: &Window,
    text: &str,
    size: f32,
    face: Face,
    color: u32,
) -> gpui::ShapedLine {
    let font = chart_font(window, face);
    // Shaping takes one line at a time.
    let text = text.replace('\n', " ");
    let run = gpui::TextRun {
        len: text.len(),
        font,
        color: gpui::rgb(color).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.into(), px(size), &[run], None)
}

/// Paints `text` turned `degrees` clockwise about its middle at `centre`.
/// GPUI sets text level only, so it is drawn as a picture of its own, in
/// the installed font of the name.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_turned(
    centre: gpui::Point<gpui::Pixels>,
    text: &str,
    font: &gpui::Font,
    size: f32,
    color: gpui::Hsla,
    degrees: f32,
    window: &mut Window,
    cx: &gpui::App,
) {
    let run = gpui::TextRun {
        len: text.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = gpui::SharedString::from(text.to_owned());
    let line = window
        .text_system()
        .shape_line(shaped, px(size), &[run], None);
    // A square with room for it whichever way it lies.
    let side = (f32::from(line.width) + size * 2.).ceil();
    let below = f32::from(line.ascent - line.descent) / 2.;
    let weight = font.weight.0;
    let style = match font.style {
        gpui::FontStyle::Normal => "normal",
        _ => "italic",
    };
    let escaped = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
    };
    let half = side / 2.;
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}"><text transform="translate({half} {half}) rotate({degrees})" y="{below}" text-anchor="middle" font-family="{}" font-size="{size}" font-weight="{weight}" font-style="{style}">{}</text></svg>"#,
        escaped(&font.family),
        escaped(text),
    );
    let bounds = gpui::Bounds::new(
        gpui::point(centre.x - px(half), centre.y - px(half)),
        gpui::size(px(side), px(side)),
    );
    // The picture is kept by this name, which is all that it shows.
    let _ = window.paint_svg(
        bounds,
        gpui::SharedString::from(svg.clone()),
        Some(svg.as_bytes()),
        gpui::TransformationMatrix::unit(),
        color,
        cx,
    );
}

/// The canvas that paints a chart's marks, `zoom` times their size.
pub(super) fn chart_canvas(marks: Rc<[Mark]>, zoom: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, (), window, cx| {
            let at = |x: f32, y: f32| {
                gpui::point(
                    bounds.origin.x + px(x * zoom),
                    bounds.origin.y + px(y * zoom),
                )
            };
            let underline = |mark: &Mark, width, size: f32, color, window: &mut Window| {
                let Some([from, to]) = mark.underline(width) else {
                    return;
                };
                let mut path = gpui::PathBuilder::stroke(px((size / 14.).max(1.) * zoom));
                path.move_to(at(from.0, from.1));
                path.line_to(at(to.0, to.1));
                if let Ok(path) = path.build() {
                    window.paint_path(path, gpui::rgb(color));
                }
            };
            let mask = gpui::ContentMask { bounds };
            window.with_content_mask(Some(mask), |window| {
                for mark in marks.iter() {
                    match mark {
                        Mark::Rect {
                            x,
                            y,
                            w,
                            h,
                            fill,
                            stroke,
                        } => {
                            let rect = gpui::Bounds::new(
                                at(*x, *y),
                                gpui::size(px(w * zoom), px(h * zoom)),
                            );
                            if let Some(fill) = fill {
                                window.paint_quad(gpui::fill(rect, gpui::rgb(*fill)));
                            }
                            if let Some((color, width)) = stroke {
                                window.paint_quad(gpui::outline(
                                    rect,
                                    gpui::rgb(*color),
                                    gpui::BorderStyle::Solid,
                                ));
                                let _ = width;
                            }
                        }
                        Mark::Line {
                            points,
                            color,
                            width,
                        } => {
                            let mut path = gpui::PathBuilder::stroke(px(width * zoom));
                            for (i, (x, y)) in points.iter().enumerate() {
                                if i == 0 {
                                    path.move_to(at(*x, *y));
                                } else {
                                    path.line_to(at(*x, *y));
                                }
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, gpui::rgb(*color));
                            }
                        }
                        Mark::Polygon { points, fill } => {
                            let mut path = gpui::PathBuilder::fill();
                            for (i, (x, y)) in points.iter().enumerate() {
                                if i == 0 {
                                    path.move_to(at(*x, *y));
                                } else {
                                    path.line_to(at(*x, *y));
                                }
                            }
                            path.close();
                            if let Ok(path) = path.build() {
                                window.paint_path(path, gpui::rgb(*fill));
                            }
                        }
                        Mark::Turned {
                            x,
                            y,
                            text,
                            size,
                            face,
                            color,
                            degrees,
                        } => {
                            let font = chart_font(window, *face);
                            if face.underline {
                                let line = chart_line(window, text, size * zoom, *face, *color);
                                let width = f32::from(line.width) / zoom;
                                underline(mark, width, *size, *color, window);
                            }
                            paint_turned(
                                at(*x, *y),
                                &text.replace('\n', " "),
                                &font,
                                size * zoom,
                                gpui::rgb(*color).into(),
                                *degrees,
                                window,
                                cx,
                            );
                        }
                        Mark::Text {
                            x,
                            y,
                            text,
                            size,
                            face,
                            color,
                            align,
                        } => {
                            let line = chart_line(window, text, size * zoom, *face, *color);
                            let width = f32::from(line.width) / zoom;
                            underline(mark, width, *size, *color, window);
                            let left = match align {
                                Align::Start => *x,
                                Align::Center => x - width / 2.,
                                Align::End => x - width,
                            };
                            let line_height = px(size * zoom * 1.3);
                            let _ = line.paint(
                                at(left, *y),
                                line_height,
                                gpui::TextAlign::Left,
                                None,
                                window,
                                cx,
                            );
                        }
                    }
                }
            });
        },
    )
    .size_full()
}

/// The format GPUI knows a picture's by, for the kinds it can take.
fn gpui_format(format: PictureFormat) -> Option<gpui::ImageFormat> {
    Some(match format {
        PictureFormat::Png => gpui::ImageFormat::Png,
        PictureFormat::Jpeg => gpui::ImageFormat::Jpeg,
        PictureFormat::Gif => gpui::ImageFormat::Gif,
        PictureFormat::Bmp => gpui::ImageFormat::Bmp,
        PictureFormat::Tiff => gpui::ImageFormat::Tiff,
        PictureFormat::Webp => gpui::ImageFormat::Webp,
        PictureFormat::Svg => gpui::ImageFormat::Svg,
        PictureFormat::Emf | PictureFormat::Wmf => return None,
    })
}

/// Whether a dropped or chosen file is a picture, by its extension.
pub(super) fn is_picture_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .and_then(PictureFormat::from_extension)
        .is_some()
}

/// The box Excel shows for a picture whose image is not to be had: the
/// file it links to is not there, or is not one that can be shown, or it is
/// an SVG that is damaged or takes too much to draw.
fn no_picture(drawing: &Drawing) -> Div {
    let xml = drawing.source.as_ref().map_or("", |(xml, _)| xml);
    let why = match xml.contains("r:link=") {
        true => {
            "The linked image cannot be displayed. The file may have been moved, renamed, or \
             deleted. Verify that the link points to the correct file and location."
        }
        false => "The picture can\u{2019}t be displayed.",
    };
    div()
        .size_full()
        .overflow_hidden()
        .border_1()
        .border_color(colors::fg3())
        .bg(colors::cell_bg())
        .p_2()
        .flex()
        .items_start()
        .gap_2()
        .type_body()
        .text_color(colors::cell_text())
        .child(
            div()
                .flex_none()
                .size(px(16.))
                .border_1()
                .border_color(colors::fg3())
                .flex()
                .items_center()
                .justify_center()
                .text_color(colors::danger_fg())
                .child("\u{2715}"),
        )
        .child(div().flex_1().min_w_0().child(why))
}

/// What stands in for an object zcel keeps but cannot draw: an outline
/// with its name.
pub(super) fn placeholder(drawing: &Drawing) -> Div {
    let what = match &drawing.kind {
        DrawingKind::Picture(_) => return no_picture(drawing),
        DrawingKind::Other(kind) if &**kind == "pic" => return no_picture(drawing),
        DrawingKind::Chart(_) => "Chart",
        DrawingKind::Slicer(_) => "Slicer",
        DrawingKind::Embedded(_) => "Embedded object",
        DrawingKind::Timeline(_) => "Timeline",
        DrawingKind::Signature(_) => "Signature line",
        DrawingKind::Shape(_) | DrawingKind::Control(_) => "Shape",
        DrawingKind::Diagram(_) => "SmartArt",
        DrawingKind::Other(kind) => match &**kind {
            "graphicFrame" => "Chart",
            "diagram" => "SmartArt",
            "control" => "Form control",
            _ => "Shape",
        },
    };
    let label = if drawing.name.is_empty() {
        what.to_owned()
    } else {
        format!("{} ({what}, not drawn)", drawing.name)
    };
    div()
        .size_full()
        .overflow_hidden()
        .border_1()
        .border_dashed()
        .border_color(colors::fg3())
        .flex()
        .items_center()
        .justify_center()
        .type_body()
        .text_color(colors::fg3())
        .child(label)
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;
    use zcel_core::Book;
    use zcel_core::shape::gallery::by_label;

    use super::*;
    use crate::state::GridState;

    /// What a press does to a shape on a protected sheet, as in Excel: a
    /// locked one keeps it and says nothing, an unlocked one is selected
    /// and dragged.
    #[gpui::test]
    fn only_an_unlocked_shape_is_pressed_on_a_protected_sheet(cx: &mut TestAppContext) {
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        let mut ids = Vec::new();
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (i, locked) in [true, false].into_iter().enumerate() {
                    let rect = Rect {
                        x: 40. + 160. * i as f32,
                        y: 40.,
                        w: 100.,
                        h: 60.,
                    };
                    assert!(s.insert_shape(by_label("Oval").unwrap(), rect, (false, false)));
                    let mut drawing = s.selected_drawing().unwrap().clone();
                    drawing.rules.locked = locked;
                    ids.push(drawing.id);
                    s.book.set_drawing(s.sheet(), drawing);
                }
                s.select_drawing(None);
                s.protect_sheet(zcel_core::SheetProtection::default(), "");
            });
        });
        vcx.run_until_parked();
        let rect = |wb: &Workbook, id| {
            wb.state
                .drawing_rect(&wb.state.book.drawing(wb.state.sheet(), id).unwrap().anchor)
        };
        for (id, moves) in [(ids[0], false), (ids[1], true)] {
            let (was, from) = wb.read_with(vcx, |wb, _| {
                let own =
                    wb.drawing_in_window(wb.state.book.drawing(wb.state.sheet(), id).unwrap());
                let middle = gpui::point(px(own.x + own.w / 2.), px(own.y + own.h / 2.));
                (rect(wb, id), middle)
            });
            let keys = gpui::Modifiers::default();
            vcx.simulate_click(from, keys);
            wb.read_with(vcx, |wb, _| {
                let selected = wb.state.selected_drawing().map(|d| d.id);
                assert_eq!(selected, moves.then_some(id));
                assert!(wb.notice.is_none(), "a press says nothing");
            });
            vcx.simulate_mouse_down(from, MouseButton::Left, keys);
            let to = from + gpui::point(px(0.), px(50.));
            vcx.simulate_mouse_move(to, MouseButton::Left, keys);
            vcx.simulate_mouse_up(to, MouseButton::Left, keys);
            wb.read_with(vcx, |wb, _| assert_eq!(rect(wb, id) != was, moves));
        }
    }

    /// The files chosen in Insert Picture are one step to undo.
    #[gpui::test]
    fn pictures_chosen_together_are_one_step(cx: &mut TestAppContext) {
        let dot = zcel_io::raster::Raster {
            width: 2,
            height: 2,
            rect: [0.; 4],
            rgba: [200, 30, 30, 255].repeat(4),
        };
        let dot = dot.png().unwrap();
        let dir = std::env::temp_dir().join(format!("zcel-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = ["one.png", "two.png", "three.png"].map(|name| dir.join(name));
        for file in &files {
            std::fs::write(file, &dot).unwrap();
        }
        let dropped = gpui::ExternalPaths(files.to_vec().into());
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update_in(vcx, |wb, window, cx| wb.open_dropped(&dropped, window, cx));
        let count = |wb: &Workbook| wb.state.drawings().count();
        wb.read_with(vcx, |wb, _| {
            assert_eq!(count(wb), 3);
            assert_eq!(wb.state.selected_drawings().len(), 3);
        });
        wb.update(vcx, |wb, cx| wb.update(cx, GridState::undo));
        wb.read_with(vcx, |wb, _| assert_eq!(count(wb), 0));
        wb.update(vcx, |wb, cx| wb.update(cx, GridState::redo));
        wb.read_with(vcx, |wb, _| {
            assert_eq!(count(wb), 3);
            assert_eq!(wb.state.selected_drawings().len(), 3);
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A screen reader is told what a shape says, and of one marked as
    /// decorative that it is.
    #[test]
    fn a_shape_says_its_text_and_whether_it_is_decorative() {
        let mut state = GridState::new(Book::new());
        let rect = Rect {
            x: 10.,
            y: 10.,
            w: 120.,
            h: 60.,
        };
        assert!(state.insert_shape(by_label("Oval").unwrap(), rect, (false, false)));
        let id = state.selected_drawing().unwrap().id;
        let told = |state: &GridState| drawing_access(state.selected_drawing().unwrap(), true);
        assert_eq!(told(&state).value, None);
        assert_eq!(told(&state).role, Role::Image);
        assert_eq!(told(&state).kind.as_deref(), Some("shape"));
        assert!(state.type_in_shape(id, "Totals\nfor May"));
        state.select_drawing(Some(id));
        let access = told(&state);
        assert_eq!(access.value.as_deref(), Some("Totals\nfor May"));
        assert_eq!(access.label.as_ref(), "Oval 1");
        state.set_alt_text(id, None, true);
        state.select_drawing(Some(id));
        assert_eq!(told(&state).label.as_ref(), "Oval 1: Decorative");
        state.set_alt_text(id, Some("A ring".into()), false);
        state.select_drawing(Some(id));
        assert_eq!(told(&state).label.as_ref(), "A ring");
    }

    /// Each object by the name and the words UI Automation has of Excel's,
    /// and the members of a group in it, those of an inner one too.
    #[gpui::test]
    fn each_drawing_says_what_it_is(cx: &mut TestAppContext) {
        use crate::workbook::a11y_shell::seen;
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                for (at, input) in [("H1", "2"), ("H2", "3"), ("H3", "4")] {
                    s.book
                        .set_input(s.sheet(), at.parse().unwrap(), input)
                        .unwrap();
                }
                s.select("H1".parse().unwrap(), false);
                s.select("H3".parse().unwrap(), true);
                s.insert_chart(zcel_core::chart::ChartType::Column).unwrap();
                let mut ids = Vec::new();
                for (i, label) in ["Oval", "Text Box", "Rectangle"].into_iter().enumerate() {
                    let shape = by_label(label).unwrap_or(zcel_core::shape::gallery::TEXT_BOX);
                    let rect = Rect {
                        x: 20. + 100. * i as f32,
                        y: 20.,
                        w: 60.,
                        h: 40.,
                    };
                    assert!(s.insert_shape(shape, rect, (false, false)));
                    ids.push(s.selected_drawing().unwrap().id);
                }
                assert!(s.type_in_shape(ids[1], "Totals"));
                s.select_drawings(&ids[..2]);
                assert!(s.group_drawings(None));
                let inner = s.selected_drawing().unwrap().id;
                s.select_drawings(&[inner, ids[2]]);
                assert!(s.group_drawings(None));
            });
        });
        vcx.run_until_parked();
        let frame = seen::last_frame();
        let told: Vec<(&str, &str)> = frame
            .iter()
            .filter(|a| a.role == Role::Image)
            .filter_map(|a| Some((&*a.label, a.kind.as_deref()?)))
            .collect();
        assert_eq!(
            told,
            [
                ("Chart 1", "chart: clustered column"),
                ("Group 2", "grouped object"),
                ("Oval 1", "shape"),
                ("TextBox 1", "textbox"),
                ("Rectangle 1", "shape"),
            ]
        );
        let text = frame.iter().find(|a| &*a.label == "TextBox 1").unwrap();
        assert_eq!(text.value.as_deref(), Some("Totals"));
    }
}
