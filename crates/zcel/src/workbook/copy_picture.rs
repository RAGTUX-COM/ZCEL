//! Home > Copy > Copy as Picture, Paste > Picture and Paste > Linked
//! Picture: the cells selected, or the drawings, as an image. The dialog
//! asks how, as Excel's does; the image goes on the clipboard, and pasted
//! in zcel it is as large as what it was made of.

use std::sync::Arc;

use gpui::{App, ClipboardItem, Context, Div, Global, Stateful, Window, actions, div, prelude::*};
use zcel_core::{CellRange, SheetId};
use zcel_io::{FontBook, RangePicture, Raster, picture_of_range};

use super::copy_drawings::holds;
use super::dialog_field::{disabled_choice, heading};
use super::document::Notice;
use super::forms::Form;
use super::office_clipboard::{self, Held};
use super::{Cancel, Confirm, Workbook, dialog};

actions!(zcel, [CopyAsPicture, PasteAsPicture, PasteAsLinkedPicture]);

const DIALOG_W: f32 = 280.;

const NO_CELLS: &str = "These cells can't be a picture: they are hidden, or too many";
const NO_DRAWING: &str = "zcel can't draw a picture of this object";

/// The dots a picture has to each pixel at 100%, so that it is still sharp
/// enlarged or printed. A bitmap has the screen's own.
const FINE: f64 = 2.;

/// What the dialog asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct CopyPictureDialog {
    /// As shown when printed, rather than on the screen.
    printed: bool,
    /// A bitmap, on white, rather than a picture. Not for the printed look.
    bitmap: bool,
}

impl CopyPictureDialog {
    fn is_bitmap(self) -> bool {
        self.bitmap && !self.printed
    }

    fn dots(self) -> f64 {
        if self.is_bitmap() { 1. } else { FINE }
    }
}

/// The image Copy as Picture made last, and how large it shows.
struct SharedPicture {
    image: Arc<gpui::Image>,
    size: (f32, f32),
}

impl Global for SharedPicture {}

/// How large the image on the clipboard shows, if Copy as Picture made it.
pub(super) fn size_of(item: &ClipboardItem, cx: &App) -> Option<(f32, f32)> {
    let shared = cx.try_global::<SharedPicture>()?;
    holds(item, &shared.image).then_some(shared.size)
}

impl Workbook {
    pub(super) fn on_copy_picture_actions(root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &CopyAsPicture, window, cx| {
            this.open_copy_picture(window, cx);
        }))
        .on_action(cx.listener(|this, _: &PasteAsPicture, _, cx| this.paste_as_picture(cx)))
        .on_action(cx.listener(|this, _: &PasteAsLinkedPicture, _, cx| {
            this.paste_as_linked_picture(cx);
        }))
    }

    fn open_copy_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_modal() || !self.state.commit() {
            cx.notify();
            return;
        }
        if self.state.selected_drawings().is_empty() && self.state.refuse_several_areas() {
            // Said, as for the areas Copy will not take.
            self.apply(cx, |_| {});
            return;
        }
        self.open_form(Form::CopyPicture(CopyPictureDialog::default()), window, cx);
    }

    fn apply_copy_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Form::CopyPicture(how)) = &self.forms.dialog else {
            return;
        };
        let how = *how;
        self.close_form(window, cx);
        let (picture, none) = match self.state.selected_drawings().is_empty() {
            true => (self.picture_of_selection(how), NO_CELLS),
            false => (self.picture_of_drawings(how), NO_DRAWING),
        };
        let Some(RangePicture { png, size }) = picture else {
            self.notice = Some(Notice::error(none));
            cx.notify();
            return;
        };
        let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, png));
        cx.write_to_clipboard(ClipboardItem::new_image(&image));
        office_clipboard::keep(Held::Picture(image.clone(), size), cx);
        cx.set_global(SharedPicture { image, size });
        // The cells copied before are not on the clipboard any more.
        self.state.forget_copy();
        cx.notify();
    }

    fn picture_of_selection(&self, how: CopyPictureDialog) -> Option<RangePicture> {
        let (sheet, range) = (self.state.sheet(), self.state.selection());
        // Of whole rows and columns, the part that has anything in it.
        let range = self.part_in_use(sheet, range);
        let screen = (!how.printed).then(|| self.state.screen_geometry());
        let book = &self.state.book;
        picture_of_range(book, sheet, range, screen, how.dots(), how.is_bitmap())
    }

    /// `range`, or where it is whole rows or columns, as far as the sheet
    /// is used.
    fn part_in_use(&self, sheet: SheetId, range: CellRange) -> CellRange {
        let used = self.state.book.used_range(sheet);
        let end = used.map_or(range.start, |u| u.end);
        let mut part = range;
        if range.start.row == 0 && range.end.row == zcel_core::MAX_ROWS - 1 {
            part.end.row = end.row.max(range.start.row);
        }
        if range.start.col == 0 && range.end.col == zcel_core::MAX_COLS - 1 {
            part.end.col = end.col.max(range.start.col);
        }
        part
    }

    /// The selected drawings in one picture, where they stand to each
    /// other; `None` when zcel draws none of them.
    fn picture_of_drawings(&self, how: CopyPictureDialog) -> Option<RangePicture> {
        let (dots, zoom) = (how.dots(), self.state.zoom());
        let selected = self.state.selected_drawings();
        let mut drawn: Vec<Raster> = Vec::new();
        // In the sheet's order, the front one last.
        for drawing in self.state.drawings().filter(|d| selected.contains(&d.id)) {
            let Some(mut raster) = self.marks_to_copy(drawing).and_then(|m| m.raster(dots)) else {
                continue;
            };
            let at = self.state.anchor_rect(&drawing.anchor);
            let by = [at.x / zoom, at.y / zoom].map(|v| (f64::from(v) * dots).round() / dots);
            raster.rect[0] += by[0];
            raster.rect[1] += by[1];
            drawn.push(raster);
        }
        zcel_io::picture_of_rasters(drawn, dots, how.is_bitmap(), FontBook::system())
    }

    /// The cells of this workbook that are copied, for a picture of them.
    fn cells_to_picture(&self, cx: &mut Context<Self>) -> Option<(SheetId, CellRange)> {
        self.copy_on(cx.read_from_clipboard().as_ref(), cx)
            .filter(|c| self.state.has_source(c))
            .and_then(|c| c.pictured())
    }

    /// Paste > Linked Picture: a picture that follows the cells copied.
    fn paste_as_linked_picture(&mut self, cx: &mut Context<Self>) {
        if let Some((sheet, range)) = self.cells_to_picture(cx) {
            self.paste_linked_picture_of(sheet, range, cx);
        }
    }

    pub(super) fn paste_linked_picture_of(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        cx: &mut Context<Self>,
    ) {
        let range = self.part_in_use(sheet, range);
        let mut made = true;
        self.notice = None;
        self.update(cx, |s| made = s.insert_linked_picture(sheet, range));
        // A refusal has said why by itself.
        if !made && self.notice.is_none() {
            self.notice = Some(Notice::error(NO_CELLS));
            cx.notify();
        }
    }

    /// Paste > Picture: a picture of the cells copied, as they are now.
    fn paste_as_picture(&mut self, cx: &mut Context<Self>) {
        if let Some((sheet, range)) = self.cells_to_picture(cx) {
            self.paste_picture_of(sheet, range, cx);
        }
    }

    pub(super) fn paste_picture_of(
        &mut self,
        sheet: SheetId,
        range: CellRange,
        cx: &mut Context<Self>,
    ) {
        let range = self.part_in_use(sheet, range);
        let screen = Some(self.state.screen_geometry());
        let made = picture_of_range(&self.state.book, sheet, range, screen, FINE, false);
        let picture = made.and_then(|made| {
            let picture = zcel_core::Picture::from_bytes(made.png, Some("png"))?;
            Some((picture, made.size))
        });
        let Some((picture, size)) = picture else {
            self.notice = Some(Notice::error(NO_CELLS));
            cx.notify();
            return;
        };
        self.update(cx, |s| {
            s.insert_picture_sized(picture, size);
        });
    }

    pub(super) fn copy_picture_panel(
        &self,
        how: CopyPictureDialog,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let set = |this: &mut Self, cx: &mut Context<Self>, f: fn(&mut CopyPictureDialog)| {
            if let Some(Form::CopyPicture(d)) = &mut this.forms.dialog {
                f(d);
                cx.notify();
            }
        };
        let looks = [
            dialog::choice("As shown on &screen", !how.printed, cx, move |t, _, cx| {
                set(t, cx, |d| d.printed = false)
            }),
            dialog::choice(
                "As shown when &printed",
                how.printed,
                cx,
                move |t, _, cx| set(t, cx, |d| d.printed = true),
            ),
        ];
        // Excel makes no bitmap of what is printed.
        let formats = match how.printed {
            true => [
                disabled_choice("Pi&cture", true),
                disabled_choice("&Bitmap", false),
            ],
            false => [
                dialog::choice("Pi&cture", !how.bitmap, cx, move |t, _, cx| {
                    set(t, cx, |d| d.bitmap = false)
                }),
                dialog::choice("&Bitmap", how.bitmap, cx, move |t, _, cx| {
                    set(t, cx, |d| d.bitmap = true)
                }),
            ],
        };
        let part = |name: &'static str, choices: [Stateful<Div>; 2]| {
            let choices = dialog::group(name, choices)
                .flex_col()
                .items_start()
                .mt_1()
                .pl_2();
            div().flex().flex_col().child(heading(name)).child(choices)
        };
        self.form_panel("Copy Picture", DIALOG_W, window, cx)
            .child(part("Appearance", looks))
            .child(part("Format", formats))
            .child(dialog::buttons([
                dialog::default_button("OK", cx, Self::apply_copy_picture),
                dialog::button("Cancel", cx, Self::close_form),
            ]))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                this.apply_copy_picture(window, cx);
            }))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.close_form(window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use gpui::accesskit::Role;
    use gpui::{Entity, TestAppContext, VisualTestContext};
    use zcel_core::{Book, DrawingKind, SheetProtection};

    use super::*;
    use crate::workbook::a11y_shell::seen;
    use crate::workbook::{Copy, Paste, key_bindings};

    fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
        cx.update(|cx| cx.bind_keys(key_bindings()));
        let mut book = Book::new();
        let sheet = book.first_sheet();
        for (cell, text) in [("B2", "one"), ("C3", "2")] {
            book.set_input(sheet, cell.parse().unwrap(), text).unwrap();
        }
        let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, None, None, cx));
        vcx.update(|window, cx| {
            let focus = wb.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        wb.update(vcx, |wb, _| {
            wb.state.select("B2".parse().unwrap(), false);
            wb.state.select("C3".parse().unwrap(), true);
        });
        vcx.run_until_parked();
        (wb, vcx)
    }

    /// The size in pixels of the image on the test's own clipboard.
    fn image(vcx: &mut VisualTestContext) -> Option<(u32, u32)> {
        let item = vcx.update(|_, cx| cx.read_from_clipboard())?;
        match item.entries().first()? {
            gpui::ClipboardEntry::Image(image) => {
                super::super::clipboard::picture_of(image)?.pixel_size()
            }
            _ => None,
        }
    }

    /// The pictures on the sheet, by name and size at 100%.
    fn pictures(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<(String, (f32, f32))> {
        wb.read_with(vcx, |wb, _| {
            let of = wb.state.drawings();
            let of = of.filter(|d| matches!(d.kind, DrawingKind::Picture(_)));
            of.map(|d| {
                let rect = wb.state.anchor_rect(&d.anchor);
                (d.name.clone(), (rect.w.round(), rect.h.round()))
            })
            .collect()
        })
    }

    fn choices() -> Vec<(String, bool)> {
        let frame = seen::last_frame();
        let radios = frame.iter().filter(|n| n.role == Role::RadioButton);
        let on = Some(gpui::accesskit::Toggled::True);
        radios
            .map(|n| (n.label.to_string(), n.toggled == on))
            .collect()
    }

    #[gpui::test]
    fn cells_are_copied_as_a_picture_and_pasted_at_their_size(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        vcx.dispatch_action(CopyAsPicture);
        vcx.run_until_parked();
        let shown = |on: [bool; 4]| {
            let names = [
                "As shown on screen",
                "As shown when printed",
                "Picture",
                "Bitmap",
            ];
            names
                .into_iter()
                .map(str::to_owned)
                .zip(on)
                .collect::<Vec<_>>()
        };
        assert_eq!(choices(), shown([true, false, true, false]));
        vcx.simulate_keystrokes("enter");
        // Two columns of 80, as the test's font has them, and two rows of
        // 20, with the last lines.
        assert_eq!(image(vcx), Some((322, 82)));
        let steps = wb.read_with(vcx, |wb, _| wb.state.revision());
        vcx.dispatch_action(Paste);
        assert_eq!(pictures(&wb, vcx), [("Picture 1".into(), (161., 41.))]);
        assert!(wb.read_with(vcx, |wb, _| wb.state.revision()) > steps);
        wb.update(vcx, |wb, _| {
            wb.state.undo();
        });
        assert_eq!(pictures(&wb, vcx), []);
        // A bitmap has the screen's dots. Printed, there is none, and
        // columns are 64 wide.
        vcx.dispatch_action(CopyAsPicture);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-b");
        vcx.run_until_parked();
        assert_eq!(choices(), shown([true, false, false, true]));
        vcx.simulate_keystrokes("enter");
        assert_eq!(image(vcx), Some((161, 41)));
        vcx.dispatch_action(CopyAsPicture);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("alt-b alt-p");
        vcx.run_until_parked();
        assert_eq!(choices(), shown([false, true, true, false]));
        vcx.simulate_keystrokes("enter");
        assert_eq!(image(vcx), Some((258, 82)));
        // Escape copies nothing.
        vcx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("7".into())));
        vcx.dispatch_action(CopyAsPicture);
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        assert_eq!(image(vcx), None);
    }

    #[gpui::test]
    fn what_is_copied_is_pasted_as_a_picture(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let can = |vcx: &mut VisualTestContext| {
            wb.update(vcx, |wb, _| wb.ribbon_facts_for_tests().cells_to_picture)
        };
        assert!(!can(vcx));
        vcx.dispatch_action(PasteAsPicture);
        assert_eq!(pictures(&wb, vcx), []);
        vcx.dispatch_action(Copy);
        assert!(can(vcx));
        wb.update(vcx, |wb, _| wb.state.select("E5".parse().unwrap(), false));
        vcx.dispatch_action(PasteAsPicture);
        assert_eq!(pictures(&wb, vcx), [("Picture 1".into(), (161., 41.))]);
        // The copy is still there for the cells to be pasted.
        assert!(can(vcx));
        // Linked, it is drawn again when its cells change.
        wb.update(vcx, |wb, _| wb.state.select("H9".parse().unwrap(), false));
        vcx.dispatch_action(PasteAsLinkedPicture);
        let linked = |vcx: &mut VisualTestContext| {
            wb.update(vcx, |wb, _| {
                let drawing = wb.state.drawings().last().unwrap();
                let cells = drawing.kind.pictured_cells().map(str::to_owned);
                (cells, drawing.kind.image().unwrap().clone())
            })
        };
        let (cells, was) = linked(vcx);
        assert_eq!(cells.as_deref(), Some("$B$2:$C$3"));
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.select("B2".parse().unwrap(), false);
                s.begin_edit();
                s.edit_text(|b| *b = zcel_core::TextBuffer::new("changed"));
                assert!(s.commit());
            });
        });
        vcx.run_until_parked();
        assert_ne!(linked(vcx).1, was);
        wb.update(vcx, |wb, cx| {
            wb.update(cx, |s| {
                s.undo();
                s.undo();
            });
        });
        vcx.run_until_parked();
        assert_eq!(pictures(&wb, vcx).len(), 1);
        vcx.dispatch_action(Copy);
        // A protected sheet takes no picture, though one can be made of it.
        wb.update(vcx, |wb, _| {
            wb.state.select("B2".parse().unwrap(), false);
            wb.state.protect_sheet(SheetProtection::default(), "");
        });
        assert!(!can(vcx));
        vcx.dispatch_action(PasteAsPicture);
        assert_eq!(pictures(&wb, vcx).len(), 1);
        vcx.dispatch_action(CopyAsPicture);
        vcx.simulate_keystrokes("enter");
        assert_eq!(image(vcx), Some((162, 42)));
    }

    #[gpui::test]
    fn drawings_are_copied_together_as_one_picture(cx: &mut TestAppContext) {
        let (wb, vcx) = open(cx);
        let png = include_bytes!("../../../zcel_io/examples/data/dot.png").to_vec();
        wb.update(vcx, |wb, _| {
            for at in ["E2", "G6"] {
                let picture = zcel_core::Picture::from_bytes(png.clone(), None).unwrap();
                wb.state.select(at.parse().unwrap(), false);
                wb.state.insert_picture_sized(picture, (30., 20.));
            }
            let ids: Vec<_> = wb.state.drawings().map(|d| d.id).collect();
            wb.state.select_drawings(&ids);
        });
        vcx.dispatch_action(CopyAsPicture);
        vcx.simulate_keystrokes("enter");
        // From the one's corner to the other's: two columns and 30, four
        // rows and 20, but for the soft edges.
        let (w, h) = image(vcx).expect("a picture");
        assert!(
            (380..=386).contains(&w) && (200..=208).contains(&h),
            "{w} {h}"
        );
        // Several areas are refused as Excel refuses them.
        wb.update(vcx, |wb, _| {
            wb.state.select_drawing(None);
            wb.state.select("A1".parse().unwrap(), false);
            wb.state.add_area("C3".parse().unwrap());
        });
        vcx.dispatch_action(CopyAsPicture);
        wb.read_with(vcx, |wb, _| {
            assert!(wb.forms.dialog.is_none());
            let said = wb.notice.as_ref().map(|n| n.text.to_string());
            assert_eq!(said.as_deref(), Some(crate::state::MULTIPLE_SELECTIONS));
        });
    }
}
