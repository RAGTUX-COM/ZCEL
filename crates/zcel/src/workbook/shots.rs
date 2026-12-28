//! Pictures of zcel's window, taken by a script and seen by nobody else:
//! what `tools/zcel_shots/shots.ps1` runs. Its page says how to use it.
//!
//! Only a build with the cargo feature `shots` has this, and that build
//! does nothing else: it refuses to start on any desktop but a private one
//! (`shots/desk.rs`), before it opens a window or speaks to a zcel that is
//! running. No release can have it (`main.rs`). The tests are built with
//! what it uses, so they build it and hold what can be held without a
//! window.
//!
//! The script is read whole before anything is opened. Each of its steps is
//! done in the window that was opened last, which is then drawn, as nothing
//! else asks for that on a desktop without a screen.

mod desk;

use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AsyncApp, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, OperatingSystem, Pixels, PlatformInput, Point, WindowHandle,
    point, px, size,
};
use zcel_core::{CellRange, CellRef, NumberFormat};

use super::Workbook;
use super::screen::{Failure, OpenWindow, Screen, Shot, Windows};

/// How long zcel may run before it is ended, unless `ZCEL_SHOTS_SECONDS`
/// says otherwise: a dialog of the system's would wait for ever.
const SECONDS: u64 = 90;
/// What a step's tasks get before the window is drawn.
const SETTLES: Duration = Duration::from_millis(350);
/// How long a workbook may take to load.
const LOADS: Duration = Duration::from_secs(40);

type At = Point<Pixels>;

/// One line of a script.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// `act zcel::SortDialog`, with the action's data as JSON after it.
    Act(String, Option<String>),
    /// `keys ctrl-1 tab`
    Keys(Vec<Keystroke>),
    /// `type text`, a key for each letter.
    Type(String),
    /// `click x y`, `doubleclick x y` and `rightclick x y`, in the window's
    /// own pixels, those of a picture at 100%.
    Click(At, MouseButton, usize),
    /// `move x y`, for what appears under the pointer.
    Move(At),
    /// `drag x y x y`, and `rightdrag x y x y` with the right button.
    Drag(At, At, MouseButton),
    /// `shiftdrag x y x y`, with Shift held and the button not let go.
    ShiftDrag(At, At),
    /// `select B2:D9`
    Select(CellRange),
    /// `sheet Name`
    Sheet(String),
    /// `set A1 =1+1`, without the window's own way of typing.
    Set(CellRef, String),
    /// `format A1:A9 0.00`
    Format(CellRange, String),
    /// `size 1366 768`, in the window's own pixels.
    Size(f32, f32),
    /// `scale 150`, in percent.
    Scale(u32),
    /// `wait 500`, in milliseconds.
    Wait(u64),
    /// `shot name`
    Shot(String),
    /// `tree name`: what a screen reader is told, as JSON.
    Tree(String),
}

fn numbers<const N: usize>(text: &str) -> Result<[f32; N], String> {
    let read: Result<Vec<f32>, _> = text.split_whitespace().map(f32::from_str).collect();
    read.ok()
        .and_then(|read| <[f32; N]>::try_from(read).ok())
        .ok_or_else(|| format!("{N} numbers are wanted here"))
}

fn cell(text: &str) -> Result<CellRef, String> {
    text.parse().map_err(|_| format!("\"{text}\" is no cell"))
}

fn range(text: &str) -> Result<CellRange, String> {
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    Ok(CellRange::new(cell(from)?, cell(to)?))
}

/// A name for a file, which cannot lead to another folder.
fn file_name(text: &str) -> Result<String, String> {
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    if text.is_empty() || !text.chars().all(fits) {
        return Err(format!("\"{text}\" is no name for a picture"));
    }
    Ok(text.to_owned())
}

impl FromStr for Step {
    type Err = String;

    fn from_str(line: &str) -> Result<Self, String> {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let two = |rest: &str| -> Result<(String, String), String> {
            let (a, b) = rest.split_once(' ').ok_or("two words are wanted here")?;
            Ok((a.to_owned(), b.to_owned()))
        };
        let at = || numbers::<2>(rest).map(|[x, y]| point(px(x), px(y)));
        Ok(match word {
            "act" => match rest.split_once(' ') {
                Some((name, data)) => Self::Act(name.to_owned(), Some(data.to_owned())),
                None => Self::Act(rest.to_owned(), None),
            },
            "keys" => Self::Keys(
                rest.split_whitespace()
                    .map(|key| {
                        Keystroke::parse_with_os(key, OperatingSystem::Windows)
                            .map_err(|e| e.to_string())
                    })
                    .collect::<Result<_, _>>()?,
            ),
            "type" => Self::Type(rest.to_owned()),
            "click" => Self::Click(at()?, MouseButton::Left, 1),
            "doubleclick" => Self::Click(at()?, MouseButton::Left, 2),
            "rightclick" => Self::Click(at()?, MouseButton::Right, 1),
            "move" => Self::Move(at()?),
            "drag" | "rightdrag" | "shiftdrag" => {
                let [x, y, to_x, to_y] = numbers(rest)?;
                let (from, to) = (point(px(x), px(y)), point(px(to_x), px(to_y)));
                match word {
                    "drag" => Self::Drag(from, to, MouseButton::Left),
                    "rightdrag" => Self::Drag(from, to, MouseButton::Right),
                    _ => Self::ShiftDrag(from, to),
                }
            }
            "select" => Self::Select(range(rest)?),
            "sheet" => Self::Sheet(rest.to_owned()),
            "set" => {
                let (at, input) = two(rest)?;
                Self::Set(cell(&at)?, input)
            }
            "format" => {
                let (at, code) = two(rest)?;
                Self::Format(range(&at)?, code)
            }
            "size" => {
                let [w, h] = numbers(rest)?;
                if !(200. ..=4000.).contains(&w) || !(200. ..=4000.).contains(&h) {
                    return Err("a window is 200 to 4000 wide and high".to_owned());
                }
                Self::Size(w, h)
            }
            "scale" => match rest.parse() {
                Ok(percent @ 100..=400) => Self::Scale(percent),
                _ => return Err("a scale is a number from 100 to 400".to_owned()),
            },
            "wait" => Self::Wait(rest.parse().map_err(|_| "a number is wanted here")?),
            "shot" => Self::Shot(file_name(rest)?),
            "tree" => Self::Tree(file_name(rest)?),
            _ => return Err(format!("there is no step \"{word}\"")),
        })
    }
}

/// The steps of a script with the lines they stand on. Empty lines and
/// those that begin with `#` say nothing.
fn read(script: &str) -> Result<Vec<(String, Step)>, String> {
    let lines = script.lines().enumerate();
    lines
        .map(|(i, line)| (i, line.trim_end()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(i, line)| match line.parse() {
            Ok(step) => Ok((line.to_owned(), step)),
            Err(why) => Err(format!("line {}: {why}", i + 1)),
        })
        .collect()
}

/// `folder` as the system names it, if no repository holds it: a picture
/// shows paths and the name of the account, and must not be committed.
fn outside_a_repository(folder: &Path) -> Result<PathBuf, String> {
    let folder = std::fs::canonicalize(folder)
        .map_err(|e| format!("no folder {}: {e}", folder.display()))?;
    match folder.ancestors().find(|a| a.join(".git").exists()) {
        Some(repository) => Err(format!(
            "pictures show paths and names, and {} is a repository",
            repository.display()
        )),
        None => Ok(folder),
    }
}

/// What this run is to do.
pub struct Plan {
    steps: Vec<(String, Step)>,
    folder: PathBuf,
}

/// Reads what is to be done and gives this process no way to the person at
/// the machine. Nothing may be opened before this, nor if it fails.
pub fn admit() -> Result<Plan, String> {
    desk::is_private()?;
    let given = |name: &str| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| format!("{name} is not set"))
    };
    // Else the settings and recovery copies would be the person's.
    given("ZCEL_CONFIG_DIR")?;
    let folder = outside_a_repository(&given("ZCEL_SHOTS_OUT")?)?;
    let script = given("ZCEL_SHOTS")?;
    let script = std::fs::read_to_string(&script)
        .map_err(|e| format!("cannot read {}: {e}", script.display()))?;
    let steps = read(&script)?;
    desk::confine()?;
    // Where the windows will stand, after the change of station.
    desk::is_private()?;
    let seconds = std::env::var("ZCEL_SHOTS_SECONDS").ok();
    let seconds = seconds.and_then(|s| s.parse().ok()).unwrap_or(SECONDS);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        println!("ended after {seconds} seconds");
        std::process::exit(3);
    });
    Ok(Plan { steps, folder })
}

/// Does the steps once the workbook is there, and ends zcel: with 0 when
/// all were done, with 1 after the first that was not.
pub fn start(plan: Plan, cx: &mut App) {
    cx.set_global(Screen::Lists(Arc::new(MadeUp)));
    // Printers that write down what they are given and print nothing.
    let printers = super::printers::made::Recorder::office();
    cx.set_global(super::printers::System(Arc::new(printers)));
    cx.spawn(async move |cx| {
        let done = run(plan, cx).await;
        if let Err(why) = &done {
            println!("{why}");
        }
        std::process::exit(i32::from(done.is_err()));
    })
    .detach();
}

/// The window opened last.
fn last(cx: &App) -> Option<WindowHandle<Workbook>> {
    let mut windows = cx.windows();
    windows.sort_by_key(|w| w.window_id().as_u64());
    windows.iter().rev().find_map(|w| w.downcast())
}

async fn run(plan: Plan, cx: &mut AsyncApp) -> Result<(), String> {
    let timer = cx.background_executor().clone();
    let mut waited = Duration::ZERO;
    let is_there = |cx: &mut App| {
        last(cx).is_some_and(|w| w.read(cx).is_ok_and(|workbook| workbook.loading.is_none()))
    };
    while !cx.update(is_there) {
        if waited > LOADS {
            return Err("the workbook did not load".to_owned());
        }
        timer.timer(Duration::from_millis(100)).await;
        waited += Duration::from_millis(100);
    }
    timer.timer(Duration::from_millis(800)).await;
    let mut wanted = None;
    for (line, step) in plan.steps {
        let failed = |why: String| format!("{line}: {why}");
        // Outside an update, as the window answers at once (`desk.rs`).
        if let Step::Scale(percent) = step {
            let window = cx.update(|cx| {
                let window = AnyWindowHandle::from(last(cx)?);
                let found = window.update(cx, |_, w, _| (desk::handle(w), w.viewport_size()));
                let (handle, size) = found.ok()?;
                Some((window, handle?, size))
            });
            let (window, handle, size) = window.ok_or_else(|| failed("no window".to_owned()))?;
            desk::rescale(handle, percent);
            timer.timer(SETTLES).await;
            let _ = cx.update(|cx| window.update(cx, |_, w, _| w.resize(size)));
            wanted.get_or_insert((size.width, size.height));
        }
        if let Step::Tree(_) = step {
            let handle = cx.update(|cx| {
                let window = AnyWindowHandle::from(last(cx)?);
                window.update(cx, |_, w, _| desk::handle(w)).ok()?
            });
            desk::listen(handle.ok_or_else(|| failed("no window".to_owned()))?);
            timer.timer(SETTLES).await;
            cx.update(draw).map_err(failed)?;
        }
        if let Step::Size(w, h) = step {
            wanted = Some((px(w), px(h)));
        }
        if let Step::Wait(ms) = step {
            timer.timer(Duration::from_millis(ms)).await;
        }
        let is_shot = matches!(step, Step::Shot(_) | Step::Tree(_));
        let said = cx.update(|cx| {
            if is_shot {
                has_size(wanted, cx)?;
            }
            carry_out(step, &plan.folder, cx)
        });
        let said = said.map_err(failed)?;
        if !is_shot {
            timer.timer(SETTLES).await;
        }
        cx.update(draw).map_err(failed)?;
        println!("{line}{}{said}", if said.is_empty() { "" } else { ": " });
    }
    Ok(())
}

/// Windows makes no window larger than its screens, so one can come out
/// smaller than the script says.
fn has_size(wanted: Option<(Pixels, Pixels)>, cx: &mut App) -> Result<(), String> {
    let (Some((w, h)), Some(window)) = (wanted, last(cx)) else {
        return Ok(());
    };
    let is = AnyWindowHandle::from(window).update(cx, |_, w, _| w.viewport_size());
    let is = is.map_err(|e| e.to_string())?;
    if (is.width - w).abs() > px(2.) || (is.height - h).abs() > px(2.) {
        return Err(format!(
            "the window is {} by {} and not {w} by {h}: the screen is too small for it",
            is.width, is.height
        ));
    }
    Ok(())
}

/// Draws the window, which lays it out and gives the focus to what asked
/// for it: a key sent before that would miss a dialog just opened.
fn draw(cx: &mut App) -> Result<(), String> {
    let window = last(cx).ok_or("no window")?;
    AnyWindowHandle::from(window)
        .update(cx, |_, w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        })
        .map_err(|e| e.to_string())
}

fn carry_out(step: Step, folder: &Path, cx: &mut App) -> Result<String, String> {
    let workbook = last(cx).ok_or("no window")?;
    let window = AnyWindowHandle::from(workbook);
    let mouse = |cx: &mut App, events: Vec<PlatformInput>| {
        for event in events {
            let sent = window.update(cx, |_, w, cx| {
                w.dispatch_event(event, cx);
            });
            sent.map_err(|e| e.to_string())?;
            draw(cx)?;
        }
        Ok::<_, String>(())
    };
    let hover = |position, pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::default(),
        })
    };
    let down = |position, button, click_count| {
        PlatformInput::MouseDown(MouseDownEvent {
            position,
            button,
            click_count,
            ..MouseDownEvent::default()
        })
    };
    let up = |position, button, click_count| {
        PlatformInput::MouseUp(MouseUpEvent {
            position,
            button,
            click_count,
            ..MouseUpEvent::default()
        })
    };
    let on_state = |cx: &mut App, change: &mut dyn FnMut(&mut crate::state::GridState)| {
        workbook
            .update(cx, |workbook, _, cx| {
                workbook.update(cx, |state| change(state))
            })
            .map_err(|e| e.to_string())
    };
    match step {
        Step::Act(name, data) => {
            let data = data
                .map(|data| gpui::private::serde_json::from_str(&data))
                .transpose()
                .map_err(|e| e.to_string())?;
            let action = cx.build_action(&name, data).map_err(|e| format!("{e:?}"))?;
            let sent = workbook.update(cx, |workbook, w, cx| {
                // An action goes to what has the focus: the grid, unless a
                // dialog has it.
                if !workbook.is_modal() {
                    w.focus(&workbook.focus, cx);
                }
                w.dispatch_action(action, cx);
            });
            sent.map_err(|e| e.to_string())?;
        }
        Step::Keys(keys) => {
            for key in keys {
                press(window, key, cx)?;
            }
        }
        Step::Type(text) => {
            for c in text.chars() {
                let key = Keystroke {
                    key: if c == ' ' {
                        "space".into()
                    } else {
                        c.to_string()
                    },
                    key_char: Some(c.to_string()),
                    ..Keystroke::default()
                };
                press(window, key, cx)?;
            }
        }
        Step::Click(at, button, count) => {
            let mut events = vec![hover(at, None)];
            for i in 1..=count {
                events.extend([down(at, button, i), up(at, button, i)]);
            }
            mouse(cx, events)?;
        }
        Step::Move(at) => mouse(cx, vec![hover(at, None)])?,
        Step::Drag(from, to, button) => {
            let half = point((from.x + to.x) / 2., (from.y + to.y) / 2.);
            let events = vec![
                hover(from, None),
                down(from, button, 1),
                hover(half, Some(button)),
                hover(to, Some(button)),
                up(to, button, 1),
            ];
            mouse(cx, events)?;
        }
        Step::ShiftDrag(from, to) => {
            let left = MouseButton::Left;
            let half = point((from.x + to.x) / 2., (from.y + to.y) / 2.);
            let mut events = vec![
                hover(from, None),
                down(from, left, 1),
                hover(half, Some(left)),
                hover(to, Some(left)),
            ];
            for event in &mut events {
                match event {
                    PlatformInput::MouseMove(event) => event.modifiers = Modifiers::shift(),
                    PlatformInput::MouseDown(event) => event.modifiers = Modifiers::shift(),
                    _ => {}
                }
            }
            mouse(cx, events)?;
        }
        Step::Select(range) => on_state(cx, &mut |state| {
            state.select(range.start, false);
            state.select(range.end, true);
        })?,
        Step::Sheet(name) => {
            let mut found = false;
            on_state(cx, &mut |state| {
                if let Some(sheet) = state.book.sheet_by_name(&name) {
                    found = true;
                    state.switch_sheet(sheet);
                }
            })?;
            if !found {
                return Err("there is no such sheet".to_owned());
            }
        }
        Step::Set(cell, input) => on_state(cx, &mut |state| {
            let sheet = state.sheet();
            let _ = state.book.set_input(sheet, cell, &input);
        })?,
        Step::Format(range, code) => on_state(cx, &mut |state| {
            let sheet = state.sheet();
            state
                .book
                .set_format(sheet, range, NumberFormat::new(&code));
        })?,
        Step::Size(w, h) => window
            .update(cx, |_, window, _| window.resize(size(px(w), px(h))))
            .map_err(|e| e.to_string())?,
        Step::Scale(_) | Step::Wait(_) => {}
        Step::Shot(name) => {
            draw(cx)?;
            let image = window
                .update(cx, |_, w, _| w.render_to_image())
                .and_then(|image| image)
                .map_err(|e| e.to_string())?;
            let file = folder.join(format!("{name}.png"));
            image.save(file).map_err(|e| e.to_string())?;
            return Ok(format!("{} by {}", image.width(), image.height()));
        }
        Step::Tree(name) => {
            let tree = window.update(cx, |_, w, _| w.debug_a11y_tree_json());
            let tree = tree.map_err(|e| e.to_string())?;
            let tree = tree.ok_or("zcel has not told a screen reader anything")?;
            let file = folder.join(format!("{name}.json"));
            std::fs::write(file, tree).map_err(|e| e.to_string())?;
        }
    }
    Ok(String::new())
}

fn press(window: AnyWindowHandle, key: Keystroke, cx: &mut App) -> Result<(), String> {
    let sent = window.update(cx, |_, w, cx| {
        w.dispatch_keystroke(key, cx);
    });
    sent.map_err(|e| e.to_string())?;
    draw(cx)
}

/// The windows Insert > Screenshot finds here: never one of the person's,
/// which are theirs to show.
struct MadeUp;

/// Their titles, widths and heights: a long title, a tall window and more
/// of them than fit in a row or two.
const WINDOWS: [(&str, u32, u32); 9] = [
    ("Letter to the suppliers - Writer", 1280, 800),
    ("Map", 900, 900),
    (
        "A window whose title is a good deal longer than the room there is for it under a picture",
        1600,
        500,
    ),
    ("Notes", 420, 940),
    ("Pocket calculator", 330, 520),
    ("Photographs of the garden", 1920, 1080),
    ("Zeitplan für den Umzug", 1024, 768),
    ("Terminal", 980, 560),
    ("Music", 1100, 700),
];

/// A drawing of a window: a title bar and lines of text on paper, the bar
/// in a colour of its own.
fn drawing(index: usize) -> Option<Shot> {
    let &(_, width, height) = WINDOWS.get(index)?;
    let hue = |shift: usize| 60 + ((index * 53 + shift) % 130) as u8;
    let bar = [hue(0), hue(47), hue(91), 255];
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let is_text = y > 70 && y % 28 < 10 && x > 40 && x < width - 40 - (y * 7) % 160;
            rgba.extend(match () {
                () if y < 36 => bar,
                () if is_text => [150, 150, 158, 255],
                () => [250, 250, 247, 255],
            });
        }
    }
    Shot::opaque(width, height, rgba)
}

impl Windows for MadeUp {
    fn list(&self, _: Option<isize>) -> Vec<OpenWindow> {
        let named = |(i, (title, ..)): (usize, &(&str, u32, u32))| OpenWindow {
            id: i as isize,
            title: (*title).to_owned(),
        };
        WINDOWS.iter().enumerate().map(named).collect()
    }

    fn window(&self, id: isize) -> Result<Shot, Failure> {
        let index = usize::try_from(id).ok();
        index.and_then(drawing).ok_or(Failure::Gone)
    }

    fn screen(&self) -> Result<Shot, Failure> {
        drawing(5).ok_or(Failure::Gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_folder::Folder;

    #[test]
    fn a_script_is_read_whole_before_anything_opens() {
        let steps = read("# a dialog\nselect B2:C4\n\nact zcel::SortDialog\nshot sort\n").unwrap();
        let steps: Vec<Step> = steps.into_iter().map(|(_, step)| step).collect();
        assert_eq!(
            steps,
            [
                Step::Select(range("B2:C4").unwrap()),
                Step::Act("zcel::SortDialog".into(), None),
                Step::Shot("sort".into()),
            ]
        );
        assert_eq!("scale 150".parse(), Ok(Step::Scale(150)));
        assert_eq!("type a b ".parse(), Ok(Step::Type("a b ".into())));
        assert_eq!(
            "act zcel::Go {\"to\": 1}".parse(),
            Ok(Step::Act("zcel::Go".into(), Some("{\"to\": 1}".into())))
        );
        for (wrong, line) in [
            ("shot a\nclack 1 2", "line 2"),
            ("click 1", "line 1"),
            ("scale 90", "line 1"),
            ("size 10 10", "line 1"),
            ("select A", "line 1"),
            ("shot ../a", "line 1"),
            ("shot ", "line 1"),
        ] {
            let why = read(wrong).unwrap_err();
            assert!(why.starts_with(line), "{wrong}: {why}");
        }
    }

    #[test]
    fn no_picture_goes_into_a_repository() {
        let folder = Folder::new("shots");
        let inner = folder.join("repository").join("out");
        std::fs::create_dir_all(&inner).unwrap();
        assert!(outside_a_repository(&inner).is_ok());
        // A worktree has a file where a clone has a folder.
        std::fs::write(folder.join("repository").join(".git"), "gitdir: x").unwrap();
        assert!(outside_a_repository(&inner).is_err());
        assert!(outside_a_repository(&folder.join("not there")).is_err());
        assert!(outside_a_repository(Path::new(env!("CARGO_MANIFEST_DIR"))).is_err());
    }

    /// The feature is in no build that is not asked for it by name, and in
    /// no script or workflow that builds, bundles or tests zcel.
    #[test]
    fn nothing_that_builds_zcel_turns_this_on() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let manifest = std::fs::read_to_string(root.join("crates/zcel/Cargo.toml")).unwrap();
        assert!(manifest.contains("\nshots = ["));
        assert!(!manifest.contains("\ndefault = "));
        let mut files = vec![root.join("justfile"), root.join("default.nix")];
        for folder in [".github/workflows", "tools/bundle", "tools/release", "nix"] {
            let entries = std::fs::read_dir(root.join(folder)).unwrap();
            files.extend(entries.map(|e| e.unwrap().path()).filter(|p| p.is_file()));
        }
        assert!(files.len() > 8, "{files:?}");
        for file in files {
            let text = std::fs::read(&file).unwrap();
            let text = String::from_utf8_lossy(&text);
            for word in ["all-features", "shots", "gpui/test-support"] {
                assert!(!text.contains(word), "{word} in {}", file.display());
            }
        }
    }

    #[test]
    fn the_windows_pictured_are_made_up() {
        let found = MadeUp.list(None);
        assert_eq!(found.len(), WINDOWS.len());
        for window in found {
            assert!(MadeUp.window(window.id).is_ok(), "{}", window.title);
        }
        assert_eq!(MadeUp.window(99), Err(Failure::Gone));
        assert_eq!(MadeUp.window(-1), Err(Failure::Gone));
        assert!(MadeUp.screen().is_ok());
    }
}
