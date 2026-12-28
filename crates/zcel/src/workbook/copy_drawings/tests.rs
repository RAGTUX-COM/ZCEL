use std::path::{Path, PathBuf};

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, px};
use zcel_core::{Book, Picture};

use super::*;
use crate::workbook::{Copy, Cut, FillDown, Paste, key_bindings};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../zcel_io/tests/fixtures")
        .join(name)
}

fn open(cx: &mut TestAppContext) -> (Entity<Workbook>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(Book::new(), None, None, cx));
    vcx.update(|window, cx| {
        let focus = wb.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    vcx.run_until_parked();
    (wb, vcx)
}

fn dot() -> Picture {
    let bytes = include_bytes!("../../../../zcel_io/examples/data/dot.png").to_vec();
    Picture::from_bytes(bytes, None).unwrap()
}

fn names(wb: &Entity<Workbook>, vcx: &mut VisualTestContext) -> Vec<String> {
    wb.read_with(vcx, |wb, _| {
        wb.state.drawings().map(|d| d.name.clone()).collect()
    })
}

fn clipboard(vcx: &mut VisualTestContext) -> Option<ClipboardItem> {
    vcx.update(|_, cx| cx.read_from_clipboard())
}

/// The bytes of the image on the clipboard.
fn image(vcx: &mut VisualTestContext) -> Vec<u8> {
    let item = clipboard(vcx).expect("something was copied");
    match &item.entries()[0] {
        ClipboardEntry::Image(image) => image.bytes.clone(),
        other => panic!("{other:?}"),
    }
}

#[gpui::test]
fn a_picture_is_copied_as_an_image_and_as_itself(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update(vcx, |wb, _| {
        wb.state.insert_picture(dot(), Some("a dot".into()));
    });
    vcx.dispatch_action(Copy);
    assert_eq!(image(vcx), dot().bytes.to_vec());
    vcx.dispatch_action(Paste);
    assert_eq!(names(&wb, vcx), ["Picture 1", "Picture 2"]);
    wb.read_with(vcx, |wb, _| {
        let last = wb.state.selected_drawing().unwrap();
        assert_eq!(last.name, "Picture 2");
        assert_eq!(last.description.as_deref(), Some("a dot"));
    });
    // Cut takes it off the sheet, and undo puts it back.
    vcx.dispatch_action(Cut);
    assert_eq!(names(&wb, vcx), ["Picture 1"]);
    vcx.dispatch_action(Paste);
    assert_eq!(names(&wb, vcx), ["Picture 1", "Picture 2"]);
    wb.update(vcx, |wb, _| {
        wb.state.undo();
        wb.state.undo();
    });
    assert_eq!(names(&wb, vcx), ["Picture 1", "Picture 2"]);
    // The same image from elsewhere is a picture with no name of its own;
    // cells copied since are what is pasted.
    vcx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("7".into())));
    wb.update(vcx, |wb, _| wb.state.select("H9".parse().unwrap(), false));
    vcx.dispatch_action(Paste);
    assert_eq!(names(&wb, vcx).len(), 2);
    wb.read_with(vcx, |wb, _| {
        let h9 = wb.state.input("H9".parse().unwrap());
        assert_eq!(h9.as_deref(), Some("7"));
    });
}

#[gpui::test]
fn a_chart_is_drawn_for_other_applications(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update(vcx, |wb, _| {
        for (cell, input) in [("A1", "3"), ("A2", "4")] {
            wb.state.set_cell(cell.parse().unwrap(), input).unwrap();
        }
        wb.state.select("A1".parse().unwrap(), false);
        wb.state
            .insert_chart(zcel_core::chart::ChartType::Column)
            .unwrap();
    });
    vcx.dispatch_action(Copy);
    vcx.run_until_parked();
    let png = Picture::from_bytes(image(vcx), None).unwrap();
    // Two pixels to one, and one spare at each side.
    let (w, h) = png.pixel_size().unwrap();
    assert!(
        (960..=970).contains(&w) && (576..=586).contains(&h),
        "{w} by {h}"
    );
    vcx.dispatch_action(Paste);
    assert_eq!(names(&wb, vcx), ["Chart 1", "Chart 2"]);
    // Another window's paste is a chart too, with the values.
    let (other, vcx) = open(vcx);
    vcx.dispatch_action(Paste);
    assert_eq!(names(&other, vcx), ["Chart 1"]);
    other.read_with(vcx, |wb, _| {
        let (_, chart) = wb.state.selected_chart().unwrap();
        let values = chart.plots[0].series[0].values.as_ref().unwrap();
        assert_eq!(values.formula, None);
        assert_eq!(values.cached.len(), 2);
    });
}

#[gpui::test]
fn ctrl_d_duplicates_and_a_drag_with_ctrl_copies(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    wb.update(vcx, |wb, cx| {
        wb.state.insert_picture(dot(), None);
        let id = wb.state.selected_drawing().unwrap().id;
        let rect = Rect {
            x: 200.,
            y: 100.,
            w: 80.,
            h: 80.,
        };
        wb.state.place_drawing(id, rect);
        cx.notify();
    });
    vcx.run_until_parked();
    vcx.dispatch_action(FillDown);
    assert_eq!(names(&wb, vcx), ["Picture 1", "Picture 2"]);
    wb.update(vcx, |wb, cx| {
        wb.state.undo();
        cx.notify();
    });
    vcx.run_until_parked();
    let start = wb.read_with(vcx, |wb, _| {
        let (header_w, header_h) = wb.header_size();
        gpui::point(
            px(wb.grid_left() + header_w + 240.),
            px(wb.grid_top() + header_h + 140.),
        )
    });
    let end = start + gpui::point(px(100.), px(50.));
    vcx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    vcx.simulate_mouse_move(end, MouseButton::Left, Modifiers::control());
    vcx.simulate_mouse_up(end, MouseButton::Left, Modifiers::control());
    vcx.run_until_parked();
    let places = wb.read_with(vcx, |wb, _| -> Vec<(i32, i32)> {
        let drawings = wb.state.drawings();
        let rects = drawings.map(|d| wb.state.anchor_rect(&d.anchor));
        rects
            .map(|r| (r.x.round() as i32, r.y.round() as i32))
            .collect()
    });
    assert_eq!(places, [(200, 100), (300, 150)]);
}

/// A shape of a file is pasted in another window's book and saved there
/// with what its file says of it.
#[gpui::test]
fn a_shape_of_a_file_goes_to_another_book_whole(cx: &mut TestAppContext) {
    let source = fixture("excel-oracle/shapes.xlsx");
    let book = zcel_io::load(&source).unwrap().book;
    let (wb, vcx) = cx.add_window_view(|_, cx| Workbook::new(book, Some(source.clone()), None, cx));
    vcx.run_until_parked();
    let object = wb.update(vcx, |wb, cx| {
        let first = wb.state.drawings().next().unwrap().clone();
        wb.state.select_drawing(Some(first.id));
        assert!(wb.copy_selected_drawing(false, cx));
        first.kind
    });
    vcx.run_until_parked();
    assert!(!image(vcx).is_empty());
    let (other, vcx) = open(vcx);
    vcx.dispatch_action(Paste);
    let dir = crate::test_folder::Folder::new("shape-copy");
    let out = dir.join("out.xlsx");
    other.read_with(vcx, |wb, _| {
        zcel_io::save_as(&wb.state.book, wb.state.sheet(), &out, None).unwrap();
    });
    let back = zcel_io::load(&out).unwrap().book;
    let shape = back.drawings(back.sheet_ids()[0]).next().unwrap();
    let kind = |kind: &DrawingKind| match kind {
        DrawingKind::Shape(object) => object.kind.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(kind(&shape.kind), kind(&object));
}

/// A signature line is not copied, and with one selected the cells under
/// it are not taken in its place.
#[gpui::test]
fn what_cannot_be_copied_is_said_and_no_cells_are_taken(cx: &mut TestAppContext) {
    let (wb, vcx) = open(cx);
    let at = |s: &str| s.parse::<zcel_core::CellRef>().unwrap();
    wb.update(vcx, |wb, cx| {
        wb.apply(cx, |s| {
            for (cell, text) in [("A1", "1"), ("A2", "2")] {
                s.select(at(cell), false);
                s.type_text(text);
                s.commit();
            }
            s.select(at("A2"), false);
            s.insert_signature_line(zcel_core::signature::SignatureSetup::default());
        });
    });
    for cut in [false, true] {
        wb.update(vcx, |wb, _| wb.notice = None);
        if cut {
            vcx.dispatch_action(Cut);
        } else {
            vcx.dispatch_action(Copy);
        }
        vcx.run_until_parked();
        wb.read_with(vcx, |wb, _| {
            assert!(
                wb.state.clip().is_none(),
                "the cells are not what is selected"
            );
            assert_eq!(wb.notice.as_ref().map(|n| &*n.text), Some(NO_COPY));
        });
    }
    wb.update(vcx, |wb, _| wb.notice = None);
    vcx.dispatch_action(FillDown);
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.state.input(at("A2")).as_deref(), Some("2"));
        assert_eq!(wb.notice.as_ref().map(|n| &*n.text), Some(NO_COPY));
    });
    // With a picture beside it, that is cut and the line stays, and is
    // said to.
    wb.update(vcx, |wb, _| {
        wb.state.insert_picture(dot(), None);
        let all: Vec<_> = wb.state.drawings().map(|d| d.id).collect();
        assert_eq!(all.len(), 2);
        wb.state.select_drawings(&all);
    });
    vcx.dispatch_action(Cut);
    assert_eq!(names(&wb, vcx), ["Picture 1"]);
    wb.read_with(vcx, |wb, _| {
        assert_eq!(wb.notice.as_ref().map(|n| &*n.text), Some(LEFT));
    });
}
