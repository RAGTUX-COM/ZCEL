use gpui::{
    App, Application, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    rgb, size,
};
use zcel_core::{CellRef, Sheet, column_name};

const ROWS: u32 = 30;
const COLS: u32 = 12;
const CELL_W: f32 = 96.;
const CELL_H: f32 = 24.;
const HEADER_W: f32 = 44.;

struct Workbook {
    sheet: Sheet,
}

impl Workbook {
    fn new() -> Self {
        let mut sheet = Sheet::new();
        for (cell, input) in [("A1", "Item"), ("B1", "Qty"), ("A2", "Apples"), ("B2", "3")] {
            sheet.set_input(cell.parse::<CellRef>().expect("valid ref"), input);
        }
        Self { sheet }
    }

    fn header(label: String, width: f32) -> impl IntoElement {
        div()
            .w(px(width))
            .h(px(CELL_H))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0xf3f3f3))
            .border_r_1()
            .border_b_1()
            .border_color(rgb(0xd4d4d4))
            .text_color(rgb(0x555555))
            .child(label)
    }
}

impl Render for Workbook {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let column_headers = div()
            .flex()
            .child(Self::header(String::new(), HEADER_W))
            .children((0..COLS).map(|col| Self::header(column_name(col), CELL_W)));

        let rows = (0..ROWS).map(|row| {
            div()
                .flex()
                .child(Self::header((row + 1).to_string(), HEADER_W))
                .children((0..COLS).map(|col| {
                    let text = self
                        .sheet
                        .get(CellRef::new(row, col))
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    div()
                        .w(px(CELL_W))
                        .h(px(CELL_H))
                        .px_1()
                        .flex()
                        .items_center()
                        .border_r_1()
                        .border_b_1()
                        .border_color(rgb(0xe2e2e2))
                        .overflow_hidden()
                        .child(text)
                }))
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x1f1f1f))
            .text_sm()
            .child(column_headers)
            .children(rows)
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Workbook::new()),
        )
        .expect("failed to open window");
        cx.activate(true);
    });
}
