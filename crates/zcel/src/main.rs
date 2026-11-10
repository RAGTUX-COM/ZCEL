mod state;
mod workbook;

use std::path::PathBuf;

use gpui::{App, Application};
use zcel_core::Book;

use workbook::Quit;

fn main() {
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // Files the platform asks to open ("Open With", a drop on the Dock
    // icon) arrive on a platform callback without the app; they queue
    // here and a task opens them.
    let (urls_tx, urls_rx) = std::sync::mpsc::channel::<Vec<String>>();
    let app = Application::new();
    app.on_open_urls(move |urls| {
        let _ = urls_tx.send(urls);
    });
    app.run(move |cx: &mut App| {
        cx.bind_keys(workbook::key_bindings());
        cx.set_menus(workbook::menus());
        cx.spawn(async move |cx| {
            let timer = cx.background_executor().clone();
            loop {
                timer.timer(std::time::Duration::from_millis(250)).await;
                while let Ok(urls) = urls_rx.try_recv() {
                    for url in urls {
                        let path = url
                            .strip_prefix("file://")
                            .map(|p| PathBuf::from(percent_decode(p)))
                            .unwrap_or_else(|| PathBuf::from(&url));
                        let _ = cx.update(|cx| workbook::open_path_in_new_window(cx, path));
                    }
                }
            }
        })
        .detach();
        // Out of the key press's window update, which would hide that
        // window (and its unsaved changes) from the windows quitting asks.
        cx.on_action(|_: &Quit, cx| cx.defer(workbook::quit));
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        if files.is_empty() {
            workbook::open_window(cx, Book::new(), None, None);
        }
        for path in files {
            workbook::open_path_in_new_window(cx, path);
        }
        // Changes a crash left unsaved come back in windows of their own.
        workbook::restore_all(cx);
        cx.activate(true);
    });
}

/// `%20` and friends in a file URL back to the characters they stand for.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
