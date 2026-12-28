// A release build on Windows is a GUI app: no console window opens with it.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// `shots` drives and pictures zcel for its engineers (`workbook/shots.rs`),
// on Windows' private desktops, and is in nothing that anybody else gets.
#[cfg(all(feature = "shots", not(debug_assertions)))]
compile_error!("the feature `shots` is not for a release build");
#[cfg(all(feature = "shots", not(windows)))]
compile_error!("the feature `shots` works on Windows only");

mod icons;
mod ribbon;
#[cfg(all(windows, any(test, not(feature = "shots"))))]
mod single_instance;
mod state;
#[cfg(test)]
mod test_folder;
mod workbook;

use std::path::PathBuf;

use gpui::App;
use zcel_core::Book;

use workbook::Quit;

fn main() {
    // Before anything else: a build that takes pictures opens no window and
    // speaks to no running zcel where a person could see it.
    #[cfg(all(windows, feature = "shots"))]
    let plan = match workbook::shots::admit() {
        Ok(plan) => plan,
        Err(why) => {
            eprintln!("zcel: {why}");
            std::process::exit(2);
        }
    };
    // A panic writes each window's unsaved changes to its recovery copy.
    workbook::guard_against_crashes();
    let files: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // On Windows a second launch hands its files to the zcel already
    // running and exits; the first receives them here.
    #[cfg(all(windows, feature = "shots"))]
    let handed_off = None::<std::sync::mpsc::Receiver<Vec<PathBuf>>>;
    #[cfg(all(windows, not(feature = "shots")))]
    let handed_off = match single_instance::claim(&files) {
        single_instance::Launch::HandedOff => return,
        single_instance::Launch::Owner(rx) => Some(rx),
        single_instance::Launch::Standalone => None,
    };
    // Files the platform asks to open ("Open With", a drop on the Dock
    // icon) arrive on a platform callback without the app; they queue
    // here and a task opens them.
    let (urls_tx, urls_rx) = std::sync::mpsc::channel::<Vec<String>>();
    let app = gpui_platform::application().with_assets(icons::Assets);
    app.on_open_urls(move |urls| {
        let _ = urls_tx.send(urls);
    });
    app.run(move |cx: &mut App| {
        cx.bind_keys(workbook::key_bindings());
        workbook::draw_prompts(cx);
        cx.set_menus(workbook::menus());
        // A launch to open documents (a double-click in Finder, `open -a
        // zcel.app book.xlsx`) delivers them before this runs, with no
        // command-line arguments; they take the place of the empty window.
        let launch_files: Vec<PathBuf> = urls_rx.try_iter().flatten().map(url_to_path).collect();
        // Files later launches sent while this one was starting count as
        // its own; such a launch with none adds nothing.
        #[cfg(windows)]
        let launch_files: Vec<PathBuf> = launch_files
            .into_iter()
            .chain(handed_off.iter().flat_map(|rx| rx.try_iter().flatten()))
            .collect();
        cx.spawn(async move |cx| {
            let timer = cx.background_executor().clone();
            loop {
                timer.timer(std::time::Duration::from_millis(250)).await;
                for path in urls_rx.try_iter().flatten().map(url_to_path) {
                    cx.update(|cx| workbook::open_path_in_new_window(cx, path));
                }
                #[cfg(windows)]
                for files in handed_off.iter().flat_map(|rx| rx.try_iter()) {
                    cx.update(|cx| workbook::open_handed_off(cx, files));
                }
            }
        })
        .detach();
        // Out of the key press's window update, which would hide that
        // window (and its unsaved changes) from the windows quitting asks.
        cx.on_action(|_: &Quit, cx| cx.defer(workbook::quit));
        cx.on_window_closed(|cx, _| workbook::window_closed(cx))
            .detach();

        let files: Vec<PathBuf> = files.into_iter().chain(launch_files).collect();
        if files.is_empty() {
            workbook::open_window(cx, Book::new(), None, None);
        }
        for path in files {
            workbook::open_path_in_new_window(cx, path);
        }
        // Changes a crash left unsaved come back in windows of their own.
        workbook::restore_all(cx);
        cx.background_executor()
            .spawn(async { workbook::clear_printed() })
            .detach();
        #[cfg(all(windows, feature = "shots"))]
        workbook::shots::start(plan, cx);
        cx.activate(true);
    });
}

/// The path a `file://` URL from the platform names; anything else is
/// taken as a path already.
fn url_to_path(url: String) -> PathBuf {
    match url.strip_prefix("file://") {
        Some(path) => PathBuf::from(percent_decode(path)),
        None => PathBuf::from(url),
    }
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
