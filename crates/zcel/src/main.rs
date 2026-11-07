mod state;
mod workbook;

use std::path::PathBuf;

use gpui::{App, Application};
use zcel_core::Sheet;

use workbook::Quit;

fn main() {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    Application::new().run(move |cx: &mut App| {
        cx.bind_keys(workbook::key_bindings());
        cx.set_menus(workbook::menus());
        cx.on_action(|_: &Quit, cx| workbook::quit(cx));
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        if files.is_empty() {
            workbook::open_window(cx, Sheet::new(), None, None);
        }
        for path in files {
            workbook::open_path_in_new_window(cx, path);
        }
        cx.activate(true);
    });
}
