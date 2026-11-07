mod state;
mod workbook;

use gpui::{
    App, Application, Bounds, Focusable, TitlebarOptions, WindowBounds, WindowOptions, prelude::*,
    px, size,
};

use workbook::{Quit, Workbook};

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.bind_keys(workbook::key_bindings());
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("zcel".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let view = cx.new(Workbook::new);
                window.focus(&view.focus_handle(cx));
                view
            },
        )
        .expect("failed to open window");
        cx.activate(true);
    });
}
