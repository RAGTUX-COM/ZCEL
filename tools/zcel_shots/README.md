# Pictures of zcel

`shots.ps1` runs zcel by a script of steps and saves pictures of its
window: a dialog, a menu, a theme, another scale. Nobody sees it happen.
zcel stands on a private Windows desktop meanwhile
(`tools/excel_equation/rundesk.ps1`), takes no focus, and can reach neither
the clipboard nor the user's windows. It works on Windows only.

```sh
cargo build --locked -p zcel --features shots
pwsh tools/zcel_shots/shots.ps1 -Steps dialogs.txt -Book book.xlsx -Theme dark -Scale 150 -Out C:\scratch\pictures
```

```
# dialogs.txt
== sort
select A1:C13
act zcel::SortDialog
shot sort
== chart-tab
theme light
size 1600 900
click 220 300
shot chart-tab
```

## The script

A line `== name` begins a part, which gets a zcel started afresh, so what
one part leaves open is not in the next one's picture. Lines that begin
with `#` say nothing. The script is read whole first: a mistake in it is
told with its line and nothing is opened.

| Step | What it does |
| --- | --- |
| `act zcel::SortDialog` | Runs a command by its name, those of the `actions!` lists in `crates/zcel/src`. Data goes after it as JSON. |
| `keys ctrl-1 tab down` | Presses keys. |
| `type some text` | Presses a key for each letter. |
| `click 220 300`, `doubleclick`, `rightclick` | Presses the mouse there. |
| `move 220 300` | Puts the pointer there, for what appears under it. |
| `drag 220 300 400 320`, `rightdrag` | Drags from the first place to the second. |
| `shiftdrag 220 300 400 320` | The same with Shift held, and the button not let go. |
| `select B2:D9` | Selects cells. |
| `sheet Budget` | Shows a sheet. |
| `set A1 =1+1` | Puts an entry into a cell, without typing it. |
| `format A1:A9 0.00` | Gives cells a number format. |
| `scale 150` | Draws from here on as on a screen of that scale, 100 to 400 percent. |
| `size 1366 768` | Makes the window that large. |
| `wait 500` | Waits, in milliseconds. Every step waits a third of a second anyway. |
| `shot name` | Saves `name.png`. |
| `tree name` | Saves `name.json`, what a screen reader is told: roles, names, values. |

Places and sizes are in the window's own pixels. In a picture taken at
150% a button at 300, 150 is therefore at 200, 100.

These stand for a whole part: `book path`, `theme light` (or `dark`,
`contrast`) and `env ZCEL_RIBBON_TAB=insert`, for any of the variables
zcel reads. `-Book`, `-Theme`, `-Scale` and `-Size` are what holds for the
parts that do not say. Unless told otherwise the window is 1366 by 768 at
100% in the light theme.

The Print page lists printers that are made up and print nothing: the
build for pictures has no way to a real one.

The first step that cannot be done ends its part, and the script then
fails. A part is ended after `-Seconds` (90) in any case.

## What it does not do

- The clipboard is out of reach, since every desktop has the user's: a
  copy draws its outline, and nothing can be pasted.
- Insert > Screenshot finds windows drawn for the purpose, never real ones.
- No program can be started: links and printing do nothing.
- The scale is a message to the window like the one Windows sends when a
  window is moved to another screen. The shadow and the frame, which
  Windows draws, are not in a picture.
- A window cannot be larger than the machine's screens, in device pixels.
- The book is opened from a copy, so a save changes nothing of yours.

## Pictures stay out of the repository

They show the names of folders and of the account. The default folder is
`zcel-shots` in the system's folder for temporary files, and both the
script and zcel refuse a folder inside a repository. Delete them when you
are done, and do not attach one to anything public.

## What holds it

The code is `crates/zcel/src/workbook/shots.rs` and `shots/desk.rs`, behind
the cargo feature `shots`. A build with it refuses to start on any desktop
but one `rundesk.ps1` made that is not on the screen, and does so before it
opens a window; it does nothing but run a script. It does not compile as a
release build. The tests of the module check the refusal, that no picture
goes into a repository, and that no bundle script, workflow or recipe turns
the feature on.
