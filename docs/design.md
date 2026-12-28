# Design: measurements of Excel and zcel's tokens

This page is the specification the Fluent plan (F1 to F4 in
[ROADMAP.md](../ROADMAP.md)) is built from. It records what Excel 365 for
Windows draws, measured on one machine on 2026-12-14, the tokens zcel
names those values by, and the decisions about fonts, window materials
and contrast themes. An implementer should be able to build each surface
from this page alone. Where something could not be measured it says so;
section 11 collects those gaps.

No picture, icon or font of Microsoft's is in the repository. The
captures the numbers were read from were deleted after measuring.

## 1. How the measurements were taken

- Excel: Microsoft 365, version 16.0.20625.20206, 64-bit, Click-to-Run
  (`Application.Version` 16.0, `Application.Build` 20625), on Windows 11
  build 26300.
- Display: one monitor, 3840 x 2160 device pixels at 175% (168 dpi). The
  system's display settings were not changed, so nothing here was
  measured at 100%, 150% or 200%. Section 9 says what can be derived for
  those scales.
- System state: Windows in dark mode for apps, transparency effects off,
  no contrast theme, accent `#0078D4`.
- Method: an Excel instance started for the purpose, its window sized to
  2240 x 1400 device pixels (1280 x 800 logical). Element rectangles
  were read through UI Automation from a per-monitor DPI-aware
  PowerShell process. The window, its popups and the Format Cells dialog
  were captured by handle with `PrintWindow` and pixel colours and run
  lengths read from the bitmaps. Text sizes were found by rendering the
  same string in candidate fonts and matching the ink width.
- Themes: Excel's Office Theme was White when found (registry value 5),
  was switched to Black (4) for the dark measurements and put back to
  White. The value 0, which older builds called Colorful, draws exactly
  as Black on this machine, so this build appears to treat it as "use
  system setting" (Windows is in dark mode); a separate Colorful look was
  not found. Dark Gray (3) was not measured. "Light" below is White and
  "dark" is Black.
- Hover states were captured by placing the pointer over the window
  without clicking. Pressed state was captured by posting a button-down
  message to Excel's own child window.

### Units

Excel lays its interface out in logical pixels and multiplies by the
scale. Every size below is given in logical pixels (written "px"), which
is the unit GPUI uses. The measured device value at 175% follows in
parentheses as "(n d)" where it helps. The logical value is the integer
whose product with 1.75 rounds to the measured device value; where no
integer does, the quotient is given to one decimal.

Three things in Excel are not scaled and are always one device pixel:
gridlines, the lines between and under headers, and the borders of the
three boxes of the formula bar. zcel should draw these as hairlines of
one device pixel, not one logical pixel.

## 2. Tokens

zcel's tokens are Fluent 2's, under zcel's names. The names below are
the Rust identifiers the new `Theme` should use (section 8 maps the old
fields onto them). "Fluent" in a table is the published Fluent 2 web
token. Where Excel's measured value differs from Fluent's, Excel wins
and the row says so.

### 2.1 Neutral ramp

The grey ramp is Fluent 2's, named by lightness. Only the steps zcel
uses are listed; the constant is `GREY_n`.

| Step | Hex | Step | Hex | Step | Hex |
| --- | --- | --- | --- | --- | --- |
| 0 | `#000000` | 36 | `#5C5C5C` | 74 | `#BDBDBD` |
| 4 | `#0A0A0A` | 38 | `#616161` | 82 | `#D1D1D1` |
| 8 | `#141414` | 40 | `#666666` | 84 | `#D6D6D6` |
| 12 | `#1F1F1F` | 44 | `#707070` | 88 | `#E0E0E0` |
| 14 | `#242424` | 46 | `#757575` | 92 | `#EBEBEB` |
| 16 | `#292929` | 50 | `#808080` | 94 | `#F0F0F0` |
| 22 | `#383838` | 52 | `#858585` | 96 | `#F5F5F5` |
| 24 | `#3D3D3D` | 54 | `#8A8A8A` | 98 | `#FAFAFA` |
| 26 | `#424242` | 60 | `#999999` | 100 | `#FFFFFF` |
| 32 | `#525252` | 68 | `#ADADAD` | | |

### 2.2 Brand ramp

Fluent builds a brand ramp of sixteen shades, 10 (darkest) to 160. The
ramp below is built on Excel's green. Four shades are Excel's own
measured colours (marked); the others keep the hue and are spaced in
lightness the way Fluent's own brand ramp is. The constant is `BRAND_n`.

| Shade | Hex | Source |
| --- | --- | --- |
| 10 | `#031A0D` | computed |
| 20 | `#052714` | computed |
| 30 | `#07331B` | computed |
| 40 | `#084022` | computed |
| 50 | `#0A502A` | computed |
| 60 | `#0C5E31` | computed |
| 70 | `#0F703B` | measured: underline of the selected ribbon tab, light |
| 80 | `#107C41` | measured: Share button, sheet-tab underline, light |
| 90 | `#219450` | computed |
| 100 | `#37A660` | measured: Share button, dark |
| 110 | `#60BD82` | measured: underline of the selected ribbon tab, dark |
| 120 | `#76C693` | computed |
| 130 | `#96D4AD` | computed |
| 140 | `#B3DFC3` | computed |
| 150 | `#CDEAD7` | computed |
| 160 | `#E9F6EE` | computed |

One more green is not on the ramp: `#217346`, the colour of the grid's
selection border, fill handle and selected header text. It is the same
in light and dark. It is the token `grid_selection`.

### 2.3 Colour tokens

Each token has a light and a dark value. "Measured" means the value was
read from Excel at the place named; the others are Fluent's values, used
for states that were not captured.

| zcel token | Fluent token | Light | Dark | Measured at |
| --- | --- | --- | --- | --- |
| `bg1` | neutralBackground1 | `#FFFFFF` | `#292929` | ribbon body, menus, combo boxes |
| `bg1_hover` | neutralBackground1Hover | `#F5F5F5` | `#3D3D3D` | ribbon button under the pointer |
| `bg1_pressed` | neutralBackground1Pressed | `#E0E0E0` | `#1F1F1F` | ribbon button held down |
| `bg1_selected` | neutralBackground1Selected | `#EBEBEB` | `#383838` | toggled ribbon button (Bottom Align) |
| `bg2` | neutralBackground2 | `#FAFAFA` | `#1F1F1F` | search box in the title bar |
| `bg3` | neutralBackground3 | `#F5F5F5` | `#141414` | status bar, scroll bar track |
| `bg4` | neutralBackground4 | `#F0F0F0` | `#0A0A0A` | window chrome: title bar, tab strip, formula bar band, headers, sheet-tab bar |
| `bg_pane` | none | `#FCFCFC` | `#181818` | task pane; Excel's value, between Fluent's steps |
| `bg_disabled` | neutralBackgroundDisabled | `#F0F0F0` | `#141414` | Fluent; not measured |
| `fg1` | neutralForeground1 | `#242424` | `#FFFFFF` | all chrome text |
| `fg2` | neutralForeground2 | `#424242` | `#D6D6D6` | Fluent; icon strokes measured `#3A3A38` light, `#D4D4D4` dark |
| `fg3` | neutralForeground3 | `#616161` | `#ADADAD` | search placeholder |
| `fg4` | neutralForeground4 | `#707070` | `#999999` | placeholder of the menu search field; scroll bar thumb |
| `fg_disabled` | neutralForegroundDisabled | `#999999` | `#5C5C5C` | disabled menu item. Excel wins over Fluent's light `#BDBDBD` |
| `fg_on_brand` | neutralForegroundOnBrand | `#FFFFFF` | `#000000` | Share button text. Excel wins over Fluent's dark `#FFFFFF` |
| `stroke1` | neutralStroke1 | `#D1D1D1` | `#666666` | group separators, formula bar boxes, menu separators |
| `stroke2` | neutralStroke2 | `#E0E0E0` | `#424242` | top line of the sheet-tab bar, sides of the active sheet tab. Excel wins over Fluent's dark `#525252` |
| `stroke_control` | none | `#8A8A8A` | `#757575` | border of combo boxes, of outline buttons (Comments, pane buttons), of the menu search field |
| `stroke_control_hover` | none | `#808080` | `#858585` | combo box under the pointer |
| `stroke_search` | none | `#D6D6D6` | `#757575` | title-bar search box (dark value is the active window's; inactive `#424242`) |
| `stroke_accessible` | neutralStrokeAccessible | `#616161` | `#ADADAD` | border of a toggled button; outer border of menus and flyouts; zoom slider |
| `stroke_focus` | strokeFocus2 | `#000000` | `#FFFFFF` | keyboard focus ring in a flyout |
| `brand_bg` | brandBackground | `#107C41` | `#37A660` | Share button. Dark is shade 100; Fluent would use 70 |
| `brand_bg_hover` | brandBackgroundHover | `#0F703B` | `#60BD82` | not measured; shades 70 and 110 |
| `brand_bg_pressed` | brandBackgroundPressed | `#084022` | `#219450` | not measured; shades 40 and 90 |
| `brand_stroke` | compoundBrandStroke | `#0F703B` | `#60BD82` | selected ribbon tab underline |
| `brand_fg` | brandForeground1 | `#107C41` | `#60BD82` | not measured; for links and brand-coloured text |
| `caption_close_hover` | none | `#E81123` | `#E81123` | Close button under the pointer; glyph `#FFFFFF` |
| `caption_hover` | none | `#FEFEFE` | `#282828` | Maximize button under the pointer |
| `grid_selection` | none | `#217346` | `#217346` | selection border, fill handle |
| `grid_selection_fill` | none | `#00000038` | `#00000038` | fill of a selected range: black at 22% (cells read `#C7C7C7` over white) |
| `grid_line` | none | `#E0E0E0` | `#E0E0E0` | gridlines; the same in both themes because the sheet stays white |
| `grid_header_line` | none | `#ABABAB` | `#999999` | line between headers and cells |
| `grid_header_text` | none | `#444444` | `#DADADA` | header letters and numbers |
| `grid_header_selected_bg` | none | `#E1E1E1` | `#646464` | header of a selected row or column |
| `grid_header_selected_text` | none | `#217346` | `#FFFFFF` | its text |
| `grid_header_sep` | none | `#ECECEC` | `#3A3A3B` | lines between row headers |
| `grid_header_sep_selected` | none | `#BFBFBF` | `#B1B1B1` | lines beside a selected header |
| `grid_corner` | none | `#DFDFDF` | `#646464` | triangle of the select-all corner |
| `grid_freeze_line` | none | `#9B9B9B` | not measured | edge of frozen panes |
| `scroll_track` | bg3 | `#F5F5F5` | `#141414` | scroll bar track |
| `scroll_thumb` | fg4 | `#707070` | `#999999` | scroll bar thumb and arrows |
| `status_top` | none | `#FFFFFF` | `#3B3A39` | line along the top of the status bar |
| `status_selected` | none | `#E0E0E0` | `#242424` | the current view button |
| `status_hover` | none | `#EBEBEB` | `#292929` | a view button under the pointer |
| `slider` | none | `#616161` | `#B2B2B2` | zoom slider track and thumb |
| `window_edge` | none | `#FFFFFF` | `#292929` | line along the top edge of the window |

Status colours are Fluent's and were not measured in Excel: danger
foreground `#B10E1C` light and `#DC626D` dark, warning foreground
`#BC4B09` and `#FAA06B`, success foreground `#0E700E` and `#54B054`.
Fluent's dark danger foreground is 4.16 to 1 on the dark `bg1`, under
the 4.5 to 1 of body text. Decided 2026-12-14 (F4): there is no Excel
value to follow, since no danger text was measured in Excel's Black
theme, so zcel lightens Fluent's red toward white by the least that
reaches 4.5 on `bg1`: 7%, `#DE6D77`, 4.54 to 1 (5.1 on `bg2`, 5.5 on
`bg_pane`). The hue stays Fluent's. Every text token now reaches 4.5 on
the backgrounds it is drawn on (`workbook/theme.rs` tests this).

The cells are not chrome. A cell with no fill is white and its text
black in both themes, as the file says; Excel's Black theme leaves the
sheet white on this build. The active sheet tab is white in both themes
for the same reason.

### 2.4 Type ramp

Excel's interface type is set in points, so its pixel sizes fall between
Fluent's steps. Excel wins. Sizes are logical pixels; line height is
Fluent's for the nearest step and was not measured.

| zcel token | Size | Line | Weight | Fluent step it replaces | Used for |
| --- | --- | --- | --- | --- | --- |
| `type_caption` | 11 | 14 | 400 | caption2 (10/14) | ribbon group labels, status bar |
| `type_body` | 12 | 16 | 400 | caption1 (12/16) | ribbon commands, combo boxes, menus, dialogs, title bar, search |
| `type_body_strong` | 12 | 16 | 600 | caption1Strong | menu section headers |
| `type_tab` | 13.33 | 18 | 400 | none (10 pt) | ribbon tabs, Comments and Share, grid headers |
| `type_tab_selected` | 13.33 | 18 | 600 | none | the selected ribbon tab |
| `type_sheet` | 14 | 20 | 400 | body1 (14/20) | sheet tabs |
| `type_sheet_selected` | 14 | 20 | 600 | body1Strong | the active sheet tab |
| `type_pane_title` | 15 | 20 | 600 | subtitle2 (16/22) | task pane title |
| `type_title` | 20 | 28 | 600 | subtitle1 | backstage headings; Fluent's, not measured |

The family is section 5's interface stack. Weight 600 is Segoe UI
Semibold.

### 2.5 Spacing, radii, strokes

Spacing is Fluent's scale: `space_0` 0, `space_2` 2, `space_4` 4,
`space_6` 6, `space_8` 8, `space_10` 10, `space_12` 12, `space_16` 16,
`space_20` 20, `space_24` 24, `space_32` 32. Excel's measured paddings
that are not on the scale (1, 7, 13 and so on) are given as numbers in
section 3 and should be written as constants of the view, named there.

| zcel token | Value | Used for |
| --- | --- | --- |
| `radius_none` | 0 | grid, headers, status bar |
| `radius_small` | 2 | ends of the tab underline |
| `radius_medium` | 4 | every control: buttons, combo boxes, the three formula bar boxes, search box, bottom corners of the active sheet tab, menus and flyouts |
| `radius_xlarge` | 8 | surfaces: the ribbon body, dialogs |
| `radius_circular` | half the height | scroll bar thumb and track, switch |
| `stroke_thin` | 1 | every border and separator |
| `stroke_thick` | 2 | tab underlines, focus ring |
| `stroke_hairline` | 1 device pixel | gridlines, header lines, formula bar box borders |

The radius of the ribbon body was measured (corner inset of 14 d over 14
rows, which is 8). The radius of menus and flyouts could not be measured:
they are separate windows whose corners the system rounds, and a capture
by handle shows them square. zcel draws menus inside its own window and
uses `radius_medium`, which is what Windows 11 applies to small popups.

### 2.6 Shadows

Each Fluent shadow is two box shadows, an ambient one and a key one,
both black. In dark themes the alphas double.

| zcel token | Ambient | Key | Used for |
| --- | --- | --- | --- |
| `shadow2` | 0 0 2 at 12% | 0 1 2 at 14% | title-bar search box |
| `shadow4` | 0 0 2 at 12% | 0 2 4 at 14% | ribbon body |
| `shadow8` | 0 0 2 at 12% | 0 4 8 at 14% | mini toolbar, tooltips |
| `shadow16` | 0 0 2 at 12% | 0 8 16 at 14% | menus, flyouts, dropdown lists |
| `shadow64` | 0 0 8 at 12% | 0 32 64 at 14% | dialogs |

Dark values: 24% and 28%. Measured in Excel: under the ribbon body the
chrome darkens from `#F0F0F0` to `#CECECE` at the edge over 14 d (8 px),
and beside it over 4 d (2 px), which `shadow4` reproduces. Under the
search box it darkens to `#D1D1D1` over 4 d, which is `shadow2`. The
shadows of menus and dialogs are drawn by the system outside their
windows and were not captured; their tokens are Fluent's.

GPUI takes several `BoxShadow` values for one element
(`gpui-pre-0.3.12/src/style.rs:292`), so each token is a pair.

### 2.7 Motion

Not measured in Excel. These are Fluent 2's values, for F4.

| zcel token | Value |
| --- | --- |
| `duration_ultra_fast` | 50 ms |
| `duration_faster` | 100 ms |
| `duration_fast` | 150 ms |
| `duration_normal` | 200 ms |
| `duration_gentle` | 250 ms |
| `duration_slow` | 300 ms |
| `curve_decelerate_mid` | cubic-bezier(0, 0, 0, 1), for things entering |
| `curve_accelerate_mid` | cubic-bezier(1, 0, 1, 1), for things leaving |
| `curve_easy_ease` | cubic-bezier(0.33, 0, 0.67, 1), for things moving |
| `curve_linear` | cubic-bezier(0, 0, 1, 1) |

Hover and pressed colour changes use `duration_faster`. A flyout enters
in `duration_fast` with `curve_decelerate_mid`. A pane enters in
`duration_gentle`. All are skipped when reduced motion is on;
`App::reduce_motion()` exists in gpui-pre (`src/app.rs:1405`) but nothing
sets it from the system, so zcel must read the system setting itself.

As built (F4, 2026-12-14, `workbook/motion.rs`): a menu, a dropdown
(the filter, validation, name box and toolbar lists) and the cell menu
fade in from transparent and drop 10 px into place over `duration_fast`;
a dialog, the conditional-format rules panel and the question box fade
in and rise 20 px into place over `duration_gentle`; both follow
`curve_decelerate_mid`. Fluent does not give a dialog its own duration,
so it takes a pane's. Each is gpui-pre's `with_animation` on a layer
over the window that holds the surface, keyed by the surface, so it
runs each time the surface appears. gpui-pre skips any such animation
to its end when `App::reduce_motion` is set, and zcel sets it from the
system: on Windows from "Animation effects" (Settings > Accessibility >
Visual effects), which is `SPI_GETCLIENTAREAANIMATION`. No safe call
reads it, but its value is bit 33 of the binary `UserPreferencesMask`
under `HKCU\Control Panel\Desktop`: the booleans of
`SystemParametersInfo` from `0x1000` are kept as bits of that value,
index `(SPI - 0x1000) / 2`. That rule was checked on this machine for
all 43 of them from `0x1000` to `0x1054` against what
`SystemParametersInfo` returns; the setting itself was not switched off
to watch the bit change. zcel also takes reduced motion when bit 31
(`SPI_GETUIEFFECTS`, every interface effect) is clear.
`ZCEL_REDUCE_MOTION=1` or `0` overrides the system everywhere.

What gpui-pre cannot do is left out: an element that goes is removed at
once, so nothing leaves on `curve_accelerate_mid`; `hover()` and
`active()` styles switch at once, with no transition, so hover and
pressed colours do not change over `duration_faster`; and a submenu
opened inside a menu that is already open appears at once, because the
menus are one surface whose list of open submenus belongs to the menu
code (`workbook/menu.rs`) and could be keyed by it when it is rebuilt.

## 3. Surfaces

The window measured is 1280 x 800 including the system's invisible
resize border, which is 7 px (12 d) at the left, right and bottom. All x
positions below are from the left edge of the visible window.

Vertical stack, top to bottom, at 1280 x 800:

| Band | Height | Background |
| --- | --- | --- |
| Top edge line | 1 (2 d) | `window_edge` |
| Title bar | 48 (84 d) | `bg4` |
| Ribbon tab strip | 30 (53 d) | `bg4` |
| Ribbon body | 100 (174 d) | `bg1` card on `bg4` |
| Formula bar | 38 (66 d) | `bg4` |
| Column headers | one default row | `bg4` |
| Grid | the rest | cells |
| Sheet-tab bar | 32 (56 d) | `bg4` |
| Status bar | 22 (39 d) | `bg3` |

With "Show tabs only" the ribbon body is gone and the formula bar
follows the tab strip directly; nothing else changes.

### 3.1 Title bar

Height 48, background `bg4`, no bottom border. Text is `type_body` in
`fg1`. When the window is not the active one, the title, the Quick
Access icons and the caption glyphs turn `fg_disabled` (measured
`#5C5C5C` in dark), and the search box loses contrast (dark: background
`#141414`, border `#424242`, against `#1F1F1F` and `#757575` when
active).

Left to right:

| Part | Position and size | Style |
| --- | --- | --- |
| App icon | 16 x 16, 16 from the left, centred vertically | zcel's own icon |
| AutoSave label and switch | starts at 42; 107 x 29 | not built; zcel has no AutoSave switch |
| Quick Access buttons (Save, Undo, Redo) | 29 x 29 each (51 x 50 d), 1 apart, 16 px glyph | subtle button: no background at rest, `bg1_hover`, `bg1_pressed`, radius 4 |
| Undo and Redo dropdown part | 13 wide (22 d), joined to its button | chevron 8 px |
| File name and saved state | after the Quick Access buttons, about 14 gap | `type_body`, `fg1`; "name  •  Saved to this PC" and a chevron |
| Search box | 342 x 32 (598 x 56 d), top at 8; left edge at 507 in a 1266-wide client area | background `bg2`, border 1 `stroke_search`, radius 4, `shadow2`; magnifier 16 px at 15 from its left edge; placeholder "Search" at 42, `type_body`, `fg3` |
| Account control | 50 wide, 28 px round picture | not built |
| Minimize, Maximize, Close | 48 x 48 each (84 x 84 d), flush right and top | glyph 10 x 10 (18 d), 1 px strokes, `fg1`. Hover: `caption_hover`; Close hover `caption_close_hover` with a white glyph |

The search box sits where the centre of the space between the title and
the right-hand controls puts it; it is not centred on the window. zcel
should centre it on the window when it fits and shrink it below 342
before it would touch the title.

The system's caption buttons on Windows 11 are 46 x 32 at 100%. Excel
draws its own at 48 x 48, the full height of its title bar, and zcel
does the same (section 6).

### 3.2 Ribbon tab strip

Height 30, background `bg4`. Tabs start 4 from the left.

| Property | Value |
| --- | --- |
| Tab height | 30, the whole strip |
| Tab width | its text plus 8.5 padding each side (15 d) |
| Gap between tabs | 1 (2 d) |
| Text | `type_tab`, `fg1`; the selected tab `type_tab_selected` |
| Selected underline | 2 thick (4 d), as wide as the text, top at 25 from the top of the strip, colour `brand_stroke`, ends rounded by `radius_small` |
| Hover | no background change was seen on a tab under the pointer; not resolved further |
| File tab | drawn as the other tabs; 54 wide |
| Comments button (right) | 89 x 24, top at 3; background `bg1`, border 1 `stroke_control`, radius 4, 16 px icon, `type_tab` |
| Share button (right) | 69 x 24, 8 after Comments, 12 from the right edge; background `brand_bg`, text and icon `fg_on_brand`, radius 4 |

Tabs in this build: File, Home, Insert, Draw, Page Layout, Formulas,
Data, Review, View, Automate, Help. zcel builds the eight the roadmap
names.

### 3.3 Ribbon body (classic)

Height 100. The body is a card: background `bg1`, radius `radius_xlarge`
on all four corners, `shadow4`, 8 from the left edge of the window and
filling the strip's height (the 100 includes 2 of padding above and
below the groups). In Excel the card ends 8 before a separate 59-wide
Copilot card; zcel has none, so its card ends 8 from the right edge.

Groups:

| Property | Value |
| --- | --- |
| Group height | 96 (168 d) |
| Padding left of the first control | 8 (14 d) |
| Padding right of the last control | 8 |
| Separator | 1 wide (2 d), `stroke1`, on the group's right edge, from 5 below the card's top to 6 above its bottom (89 long) |
| Label | `type_caption`, `fg1`, centred in the group, in the bottom 16 of the group (text centre 90 below the card's top) |
| Dialog launcher | 16 x 16 (28 d) in the group's bottom-right corner; 10 px glyph in `fg2` |

Rows of controls:

| Layout | Row height | Row tops, from the group's top |
| --- | --- | --- |
| Three rows | 24 (42 d) | 2, 27, 53 (pitch 45 d) |
| Two rows | 24 | 10, 42 (pitch 56 d, a gap of 8) |
| One large button | 77 (134 d) | 2 |

Controls:

| Control | Size | Style |
| --- | --- | --- |
| Small button, icon only | 26 x 24 (45 x 42 d) | 16 px icon centred; no background at rest; hover `bg1_hover`; pressed `bg1_pressed`; radius 4; 1.5 between neighbours (pitch 48 d) |
| Small button, toggled on | same | background `bg1_selected`, border 1 `stroke_accessible`, radius 4 |
| Small button with label | 24 high, as wide as its content | icon at 4 from the left, label at 24.5 (43 d), `type_body` `fg1`; chevron 8 px after the label when it opens a menu; 6 right padding |
| Split button | button part as above; dropdown part 15 wide (26 d) beside an icon, 24 wide (42 d) when the button is alone in its column | the two parts highlight separately |
| Large button | 41 x 77 (72 x 134 d) at least; wider for a longer label (Add-ins is 46) | 32 px icon, its top 9 below the button's top; label `type_body` centred, top at 43; chevron under the label for a menu. A large split button divides at half height |
| Combo box | 24 high; Font 120 wide (210 d), Font Size 51 (90 d), Number Format 95 (167 d) | background `bg1`, border 1 `stroke_control` (hover `stroke_control_hover`), radius 4; text at 4 from the left, `type_body` `fg1`; dropdown part 13 wide (23 d), highlighted `bg1_hover` on its own |
| Ribbon Display Options | 20 x 20 (35 d) in the card's bottom-right corner | chevron down |

Icons are 16 px in small buttons and 32 px in large ones. They come from
the Fluent UI System Icons; the Icons item of F0 covers them.

### 3.4 Single-line ribbon

Excel for Windows build 20625 has no single-line ribbon. Its Ribbon
Display Options menu offers Full-screen mode, Show tabs only, Always show
Ribbon and Hide Quick Access Toolbar, and nothing else. The single-line
("simplified") ribbon exists in Excel for the web and in other Office
apps, and could not be measured here. Decision: F1's "the single-line
ribbon is offered beside the classic one" has no oracle on Windows.
Either drop it, or build it later from Excel for the web with these
provisional values: body 40 high, one row of 32-high buttons with 20 px
icons, groups divided by the same separators, no group labels.

### 3.5 Formula bar and name box

Band 38 high, background `bg4`. It holds three boxes, each 23 high
(40 d), top at 8, bottom 7 above the headers, background `bg1`, border
one device pixel `stroke1`, radius 4.

| Box | Position | Contents |
| --- | --- | --- |
| Name box | left at 8, 101 wide (177 d) | cell reference at 4 from the left, `type_body` `fg1`; chevron 10 px at the right, 6 from the edge |
| Grip | in the 20 gap after the name box | three dots stacked, 2 px each, `fg2`; drags the name box wider |
| Buttons | 85 wide (149 d) | Cancel, Enter and Insert Function, about 26 each, then a chevron. Cancel and Enter are `fg_disabled` unless a cell is being edited; "fx" is `fg2` |
| Formula field | starts 4 after the buttons, ends 8 from the right edge | text at 4 from the left in the cell font's interface size, `fg1`; expand chevron 14 px at the right |

The top of the band carries the ribbon body's shadow. The formula field
shows no change under the pointer.

### 3.6 Row and column headers

| Property | Value |
| --- | --- |
| Column header height | one default row: 20 at 100% (34 d measured, see 3.7) |
| Row header width | 27.4 (48 d) for one- and two-digit row numbers; Excel widens it as the row numbers on screen get longer |
| Background | `bg4`; selected `grid_header_selected_bg` |
| Text | Segoe UI at `type_tab` size (10 pt), centred both ways; `grid_header_text`; selected `grid_header_selected_text` |
| Line between headers and cells | one device pixel, `grid_header_line` |
| Selected header's edge towards the cells | 2 device pixels, `grid_selection` |
| Lines between column headers | one device pixel, a vertical gradient from transparent at the top to `#D4D4D4` at the bottom (dark: `#313132` to `#6D6D73`) |
| Lines between row headers | one device pixel, `grid_header_sep` |
| Lines beside a selected header | one device pixel, `grid_header_sep_selected` (row headers measured `#CDCDCD` light, `#B6B6B6` dark) |
| Select-all corner | `bg4` with a right triangle 7 x 7 (12 d) in its bottom-right, `grid_corner` |
| Hover | no change seen on a header under the pointer |

The header font is not the workbook's default font on this build: the
headers draw in Segoe UI while the cells draw in Aptos Narrow.

### 3.7 Grid

| Property | Value |
| --- | --- |
| Gridlines | one device pixel, `grid_line`, on the bottom and right edge of each cell |
| Default row height | 34 d at 175%, which Excel reports as 14.57 pt. 20 px (15 pt) at 100%; see below |
| Default column width | 120 d at 175%, reported as 8.54 characters. 64 px (8.43 characters) at 100%; see below |
| Cell text | the cell's font; default Aptos Narrow 11 pt, `#000000` |
| Cell padding | text starts 3 d after the gridline on its left; right-aligned text ends 4 d before the gridline on its right (2 px at 100%) |
| Selection border | 2 device pixels, `grid_selection`: the gridlines bounding the selection plus one device pixel outside them on every side |
| Range fill | `grid_selection_fill` over every selected cell but the active one, which keeps its own fill; one device pixel of the cells' own background is left between the border and the fill |
| Fill handle | 7 x 7 device pixels, `grid_selection`, centred on the selection's bottom-right corner, with one device pixel of white along its top and left |
| Frozen-pane edge | one device pixel, `grid_freeze_line`, in place of the gridline |
| Copy outline | not measured: the moving border did not appear in a capture by handle |

Row height and column width at 100% are derived, not measured. Excel
sizes both from the default font: a column is eight digits of the
font's widest digit plus padding, rounded up to a multiple of 8 device
pixels, and a row is the font's line height plus padding. Section 5
shows that Aptos Narrow has the same digit width (0.5068 em) and the
same line height (1.221 em) as Calibri, whose values at 100% are the
well-known 64 px and 20 px. The 175% figures agree with the rule: the
digit is 13 d, padding 9 d, 8 x 13 + 9 = 113, rounded up to 120.

A sheet can set its own default width (`sheetFormatPr`). Measured at
175% with a 13 d digit: `baseColWidth` of 10, 5 and 12 digits gives 144,
80 and 168 d, the base's digits plus the padding rounded up to 8 d as
the default eight are; `defaultColWidth` is a stored width (12 gives
156 d, 12.5 gives 162, Excel for Mac's 8.83203125 gives 115) and wins
over the base (12 with a width of 9 gives 117).

What Excel draws over the cells, measured at 175% on the white sheet
(the same in the White and Black themes):

| Mark | Value |
| --- | --- |
| Filter button | 29 x 29 d; border 1 d `#A6ACB3`; fill a vertical gradient `#FEFEFF` to `#EFF2F6`; a triangle 11 d wide and 5 tall, `#838588` to `#545557` (drawn `#636466`), centred; its right side against the cell's right gridline, its bottom 1 d above the bottom gridline. Filtered: a funnel and a small triangle (shape not measured) |
| Validation list button | the same button, just right of the active cell's right gridline (over the outer pixel of the selection's border), its bottom 1 d above the bottom gridline |
| Note mark | a right triangle, legs 10 d, `#FF0000`, its right angle in the cell's top-right corner inside the gridlines |
| Threaded comment mark | `#BD67C9`: a 14 x 7 d flag in the top-right corner, with a right triangle 7 d tall under its right half. Resolved: grey (not measured) |
| Error mark | a green `#008000` triangle, 10 d, in the top-left corner (not drawn by zcel) |
| Spill border | 1 d solid, `#2D60B5` at the top to `#326AC7` at the bottom (drawn `#3067C1`), on the gridlines round the range, with a soft grey shadow outside, about `#E8E8E8` fading to white over 12 d; shown while a cell of the range is selected |
| Edited formula's references | in turn `#326AC7`, `#C0353E`, `#8157B7`, `#007C20`, `#B03E84`, `#B64900`, `#267392`, the same in the entry's text; a 2 d border where the selection's lies, 1 d of white inside it, the range tinted with the colour at a tenth (`#EBF0F9`, `#F9EBEC`, `#F2EEF8`, `#E6F2E9`, `#F7ECF3`, `#F8EDE6`, `#E9F1F4` over white), and on each corner a 5 x 5 d square of the colour ringed by 1 d of white, centred on the border's corner |
| Held scroll arrow | a line at once, again after 500 ms, then a line every 62 ms (timed in Excel 365) |

### 3.8 Sheet tabs

Bar 32 high, background `bg4`, with a one-device-pixel `stroke2` line
along its top. The tabs take the left of the bar and the horizontal
scroll bar the right; three dots (2 px, `fg2`) between them drag the
division.

| Part | Position and size | Style |
| --- | --- | --- |
| Scroll buttons | two, 32 x 32 (56 d), the first at 9 from the left | chevron 6 x 10 (10 x 17 d); `#979797` when there is nothing to scroll, else `fg2` |
| First tab | starts at 105 from the left (after a 32 gap) | |
| Tab | as wide as its text plus 13 padding each side; full height | text `type_sheet` `fg1`; a one-device-pixel `stroke1` line, 16 tall and centred, between neighbouring inactive tabs |
| Active tab | from the top of the bar to 4 above its bottom | background `#FFFFFF` in both themes (the sheet's colour), text `#242424` `type_sheet_selected`, sides and bottom one device pixel `stroke2`, bottom corners radius 4; underline 2 thick (3 d), `BRAND_80` in both themes, inset 8 from each side, its top 5 above the tab's bottom (41 d below the bar's top) |
| Add sheet | 32 x 32 after the last tab | plus glyph 12 px (14 x 20 d ink), `fg2` |
| Hover | no change seen on an inactive tab under the pointer |

### 3.9 Scroll bars

Both bars are 17 thick (30 d). The track is `scroll_track`, fully
rounded, 8 thick visually with the same inset as the thumb. The thumb is
8 thick (14 d), `scroll_thumb`, fully rounded, centred in the bar. The
arrow buttons at each end are 17 x 17 with a 6 px triangle in
`scroll_thumb`. The vertical bar runs from the top of the column headers
to the top of the sheet-tab bar. The horizontal bar is inside the
sheet-tab bar, centred vertically.

### 3.10 Status bar and zoom slider

Height 22, background `bg3`, with a 1 px (2 d) `status_top` line along
its top. Text is `type_caption` in `fg1`.

| Part | Position and size | Style |
| --- | --- | --- |
| Mode ("Ready") | text starts 11 from the left; the item is 42 wide | |
| Other items (Accessibility) | follow with 3 between items | 14 px icon, then text; the Accessibility text is semibold |
| View buttons (Normal, Page Layout, Page Break Preview) | 40 x 21 each (70 x 37 d), no gap; the group ends 191 from the right edge | 14 px icon; current view `status_selected`, hover `status_hover`, no radius |
| Zoom out, Zoom in | 18 x 21 each (32 d wide), either side of the slider | minus and plus, 8 px (14 d), `fg1` |
| Zoom slider | 100 wide (175 d) | track 1 thick (2 d), `slider`, with a tick at the middle; thumb 5 x 11 (9 x 19 d), `slider`, no radius |
| Zoom percent | 42 wide (74 d) | "100%", centred |
| Resize grip | 11 wide at the right edge | not built |

### 3.11 Context menu

The cell context menu is two popups: a mini toolbar above and the menu
below it, 15 px (26 d) apart.

Menu, 225 wide (393 d) for the cell menu's content:

| Property | Value |
| --- | --- |
| Background | `bg1` |
| Border | 1 (2 d), `stroke_accessible` |
| Radius and shadow | `radius_medium`, `shadow16` (see 2.5 and 2.6) |
| Search field at the top | 6 from the top and sides, 24 high; border 1 `stroke_control`, radius 4; placeholder "Search the menus", `type_body`, `fg4` |
| Item height | 30 (52 d) |
| Icon | 16 px, its left edge 11 from the menu's left |
| Text | starts at 38 (67 d); `type_body`, `fg1`; disabled `fg_disabled`; the access key underlined |
| Section header ("Paste Options:") | `type_body_strong` |
| Submenu chevron | 8 px, 11 from the right edge, `fg2` |
| Separator | 1 thick (2 d), `stroke1`, from 34 (60 d) to the right border, with 3 d above and below |
| Item with keyboard focus | background `bg1_hover`, ring 2 (3 d) `stroke_focus`, inset 2 from the menu's edges, radius 4 |
| Item under the pointer | `bg1_hover` without the ring (Fluent; not captured in the menu itself) |
| Shortcut text | Excel's cell menu shows none. Where zcel shows one, right-aligned at 11 from the edge, `type_body`, `fg3` |

Mini toolbar: 279 x 56 (489 x 98 d), background `bg1`, border 1
`stroke1`, `radius_medium`, `shadow8`; two rows of 24-high ribbon
controls (Font and Font Size combo boxes, then small buttons) with 8
padding and 4 between rows.

### 3.12 Flyouts and dropdowns

A menu opened from the ribbon (Borders was measured) is drawn as the
context menu is: `bg1`, border 1 `stroke_accessible`, items 30 high,
icon at 11, text at 38, separators from 34. It was 229 wide (401 d).
Section headers ("Borders", "Draw Borders") are `type_body_strong`,
`fg1`, at 15 from the left in a 32-high row. It opens under its button,
left edges aligned.

### 3.13 Dialog: Format Cells

Excel's Format Cells is not a Fluent surface. It is a Win32 dialog drawn
in the system's colours, and it is the same light dialog in the White
and the Black Office themes; only its title bar follows the system's
dark mode. What was measured:

| Property | Value |
| --- | --- |
| Size | 522 x 522 (913 d) visible, of which the system caption is 30 |
| Body | `#F0F0F0` (the system's button face) |
| Tab strip | tabs 21 high, 9 below the caption; the page is `#F9F9F9` with a 1 px `#E5E5E5` border, inset 6 from the sides, ending 43 above the bottom |
| Tabs | Number, Alignment, Font, Border, Fill, Protection; the selected one joins the page and carries the dotted focus rectangle |
| Text | Segoe UI 9 pt (12 px), `#000000` |
| List box | border 1 px `#828790`, items 14 high (25 d); selected item `#0078D4` with white text (the system accent, not Excel's green) |
| Buttons | 78 x 25 (137 x 43 d), 10 apart, 7 from the right, 8 from the bottom; background `#FDFDFD`, border 1 px `#D0D0D0`, radius 4; the default button's border is `#0078D4` |

Decision: zcel keeps this dialog's layout and sizes (522 wide, the six
tabs, 12 px text, 78 x 25 buttons at the bottom right, OK before Cancel)
and draws it from the tokens, so that it follows the theme: background
`bg1`, radius `radius_xlarge`, `shadow64`, a 30-high title row with the
title in `type_body_strong` and a close button, the tab page `bg2` with
a `stroke1` border, list selection `bg1_selected` with `fg1`, buttons
24 high with radius 4 (the default one `brand_bg` with `fg_on_brand`,
the others `bg1` with a `stroke_control` border). A scrim is not drawn:
Excel dims nothing behind a dialog. This departs from the oracle in
colour, on purpose: the oracle here is the system's theme, not Excel's.

### 3.14 Task pane

The Office Clipboard pane was measured; it docks at the left. The panes
the roadmap names (Format, PivotTable Fields, Comments) dock at the
right and were not opened. The pane's own measurements:

| Property | Value |
| --- | --- |
| Width | 265 (464 d), including a 1 px line (`#D4D4D4` light, `#575757` dark) on the side facing the grid |
| Position | between the formula bar and the status bar, beside the grid |
| Background | `bg_pane` |
| Header | 28 high, 4 below the pane's top: title at 11 from the left, `type_pane_title`, `fg1`; Task Pane Options and Close buttons 24 x 24 at the right, 4 from the edge, 8 apart |
| Buttons in the body | 24 high, as wide as their text plus 14 each side; background `bg1`, border 1 `stroke_control`, radius 4, `type_body`; 8 apart; first at 10 from the left |
| Body text | `type_body`, `fg1` |

zcel's right-hand panes use the same values, mirrored, and its own
Clipboard pane docks at the right with them. Section 3.17
has what the right-docked panes themselves measured.

### 3.15 Backstage view

Measured 2026-12-14 on the same machine, Excel build 20625 at 175%, the
window 1280 x 800, in the White theme (registry value 5), which was not
changed. Rectangles are UI Automation's; colours and type were read from
a capture by handle. Only White was measured: every dark value below is
derived from the token named. x is from the left edge of the visible
window, y from its top.

The backstage covers everything under the title bar. The title bar stays
(48 high, `bg4`) with the document name ("m.xlsx • Saved to this PC",
now in `fg_disabled`), the account picture and the Help, Minimize,
Maximize and Close buttons at 48 x 48; the Quick Access Toolbar, the
search box, the ribbon, the formula bar, the grid and the status bar are
gone. Escape or the back arrow returns to the workbook; so does closing
the Options dialog.

| Property | Value |
| --- | --- |
| Navigation column | 160 wide (280 d), from under the title bar to the window's bottom; `bg4` (`#F0F0F0`; dark `#0A0A0A`), the same as the title bar, so the two read as one L-shaped frame. It is not brand green in White |
| Page | the rest, `bg3` (`#F5F5F5`; dark `#141414`); along its top and left edges a 5 d shadow from `#E6E6E6` to `#EFEFEF` (`shadow2` stands for it) |
| Back | the first item, 160 x 45: a circled left arrow 22 across (38 d), `fg1`, at x 14, its centre 22 below the title bar |
| Items | 41 high (72 d) by the full 160; icon 16 at x 18; text at x 43, `type_body` (12 px, matched by ink width), `fg1` |
| Selected item | text Semibold in `brand_stroke` (`#0F703B`; dark `#60BD82`), the icon the same colour, and a bar 2 wide (4 d) and 36 high (64 d) in `brand_stroke` at x 4, centred on the item, its ends rounded (`radius_small`). No fill behind it |
| Separators | 1 px `stroke1`, from x 20 to x 140, in a 16 px gap between items |
| Order | Back, Home, New, Open, Share, a separator, Info, Save, Save As, Print, Export, Close; then at the bottom Account and Options under a separator, the last item ending 16 above the window's bottom |
| Roles | a `List` named "File" of `ListItem`s; a press selects (SelectionItem) |
| Page title | at x 200 (40 into the page), its box from 16 to 58 below the title bar; 20 px (`type_title`), `fg1`. Ink width fits Segoe UI 20 regular, and the strokes look Semibold; the weight is not settled |
| Page content | starts 58 below the title bar, at x 200 to 205 |

Home has no title but a greeting at x 212 in a 40-high row, 21.33 px
(16 pt) Semibold. Under it a "New" row (a collapse chevron, the heading
at 20 px, "More templates" at the right in `brand_fg`) with template
tiles 180 x 153 (picture over a 12 px Semibold name), 23 apart, Blank
workbook first. Then three pill buttons, Recent, Favorites and Shared
with Me (33 high, fully rounded; the chosen one `brand_bg` with
`fg_on_brand`, the others `bg3` with a 1 px `stroke_control` border), a
search field 406 wide at the right (white, 1 px `stroke_control`,
radius 4), column headings Name and Date modified in `type_body` over a
1 px `stroke1` line, and the recent list: rows 56 high divided by 1 px
`stroke1` lines, a 24 px file icon, the name at 15 px over the folder
path at 12 px `fg2` (its parts joined by " » "), the date at the right.
"More workbooks" closes the list.

New: the title, a Blank workbook tile 216 x 200, a search field for
online templates with suggested searches, and a grid of template tiles
216 x 200 at a 220 pitch, each with a Pin button. zcel has only the
blank workbook.

Open is two columns divided by a 1 px `stroke1` line at x 480. Left, a
list of places 280 wide from x 201, each 44 high (60 with a second
line), a 28 px icon and the name at 15 px: Recent, Shared with Me,
OneDrive, This PC, Add a Place, and Browse, which is a button and opens
the system's dialog. The chosen place is `bg1_pressed` (`#E0E0E0`) with
a 1 px `stroke_accessible` border. Right, from x 511: a search field,
tabs Workbooks and Folders (13.33 px, the chosen one Semibold with a
2 px `brand_stroke` underline), the Name and Date modified headings, and
the list grouped under 15 px Semibold headings (Favorites, Today, Last
Week, Older) in rows 63 high. A "Recover Unsaved Workbooks" button
(190 x 29, outline) stands under the list.

Info: the file's name and path, a row of outline buttons (Upload, Share,
Copy path, Copy local path, Open file location; 29 high), then slabs
570 wide, each a square button 97 to 114 by 86 with its explanation
beside it: Protect Workbook, Check for Issues, Version History, Manage
Workbook, Reset Changes Pane, Browser View Options. A Properties column
281 wide starts at x 830: Size, Title, Tags, Categories, the dates and
the people.

Save is a command for a file that has a place; Save As is Open's two
columns with the places Recent, OneDrive, This PC, Add a Place and
Browse. Right, at x 516: a Navigate Up button and the folder's path, a
file-name field 622 x 25, a "Save as type" combo box 624 x 24, a Save
button 62 x 29 at the right under them, "More options..." and New
Folder, then the folder's files under sortable Name and Date modified
headings in rows 56 high.

Print is the settings column, a 1 px `stroke2` line at x 480, and the
preview. The column starts at x 205 and its controls are 229 wide, each
white (`bg1`) with a 1 px `stroke_control` border and radius 4:

| Control, in order | Size and notes |
| --- | --- |
| Print | button 82 x 86, a printer picture over the word |
| Copies | label and spin box 67 x 27, beside the button at its top |
| Printer | heading, 15 px Semibold; combo box 229 x 48 (the printer over its status); "Printer Properties" link right-aligned under it |
| Settings | heading, as Printer |
| Print What | combo box 229 x 48, two lines: "Print Active Sheets" over "Only print the active sheets"; a 28 px picture at the left, the chevron at the right |
| Pages … to … | two spin boxes 67 x 27 on one row |
| Two-Sided, Collation, Orientation, Page Size, Margins, Scale to Fit | combo boxes 229 x 48 at a 51 pitch, text `type_body` |
| Page Setup | link, right-aligned under the last |

The preview fills from x 512 to 31 short of the right edge and from 58
below the title bar to 36 above the bottom, white, with the page drawn
with a 1 d black outline and a 17 px scroll bar at its right. Under it,
at the left: Previous Page, a page field 29 x 25, " of 2", Next Page
(buttons 22 x 22); at the right: Show Margins and Zoom to Page.

Export has a 308-wide list of two choices 55 high (Create PDF/XPS
Document, Change File Type) and, right, a heading with three lines of
explanation over a square Create PDF/XPS button 82 x 86. Close closes
the workbook and is not a page.

Not measured: the hover and pressed colours of a navigation item (the
captures taken with the pointer over one showed no change), the focus
ring, the Black theme, and the Account and Share pages.

As built (F2, `workbook/backstage.rs` and `backstage/`, the Print page
in `workbook/preview.rs`): the navigation is Back, Home, New, Open, a
separator, Info, Save, Save As, Print, Export, Close, and Options at the
foot. Share and Account are left out, zcel having nothing true to show
under them. The view starts under zcel's own title bar, whose search
box stays. Home has the greeting, a Blank workbook tile and the recent
list; New has the tile alone; Open has the places Recent and Browse;
Info has the file's name and path, Protect Sheet and Protect Workbook
with their state, and Size, Last Modified and Sheets; Save As has This
PC and Browse, the folder, the file name, the type (the types zcel
writes) and Save, over a list of folders (the workbook's own, Documents,
Desktop, and those of the recent files) in place of Excel's listing of
the folder's files; Print has the settings column and the preview, the
combo boxes one line high (24) where Excel's are two (48), the
printer's state in small print under its box, a wrong number of copies or
pages said under the pages, and, on macOS and Linux, what zcel leaves to
the system's print dialog (Copies, Printer, Pages, Sides, Collated) shown
disabled; Export has Create PDF. An item under the
pointer is `bg1_selected`, zcel's choice where Excel's showed nothing.
The icons are the Fluent ones the ribbon already embeds (`grid` for
Home, `document_one_page` for New, `book_open` for Open), not Excel's
pictures, and the back arrow is a chevron in a drawn circle.

### 3.16 Options dialog

File > Options leaves the backstage for a separate dialog, "Excel
Options", measured in White:

| Property | Value |
| --- | --- |
| Size | 826 x 678 visible, of which the system's caption is 30; resizable by a size box |
| Body | `bg1` (`#FFFFFF`) |
| Category list | 139 x 606 at 6 from the left and 7 under the caption: `bg4` (`#F0F0F0`), 1 px `stroke_control` border, radius 4; items 137 x 27, text at 13 from the list's edge, `type_body`; the chosen one `bg2` (`#FAFAFA`), with a 2 px `stroke_focus` ring while the list has the keyboard |
| Categories | General, Formulas, Data, Proofing, Copilot, Save, Language, Accessibility, Advanced, a line, Customize Ribbon, Quick Access Toolbar, a line, Add-ins, Trust Center (the lines are 1 px `stroke1` and make the item above 37 high) |
| Page | from x 151 to the right edge, scrolling, with a 17 px scroll bar: a 32 px picture and one sentence at the top, then sections |
| Section | a heading 26 high in Semibold (between 12 and 13.33 px by ink width) over a 1 px `stroke1` rule across the page (624 wide from x 165); its controls start 9 under the rule at x 178, rows at a 25 pitch; a control under a radio group is indented to 195 |
| Controls | checkboxes and radio buttons 22 high (a checked box is `brand_bg`, 13 square); combo boxes 23 high, spin boxes 70 x 26, text fields 23 high, buttons 24 high; labels left, fields in a column beside them; access keys underlined |
| Buttons | OK 75 x 24 and Cancel 75 x 24, 8 apart, Cancel 6 from the right edge, 7 from the bottom; `bg1` with a 1 px `stroke_control` border, radius 4 |

The pages read, section by section, with the controls in order:

- General. User Interface options: "When using multiple displays" (two
  radio buttons), Show Mini Toolbar on selection, Show Quick Analysis
  options on selection, Show Convert to Data Types when typing, Enable
  Live Preview, Collapse the ribbon automatically, Collapse the
  Microsoft Search box by default, ScreenTip style (combo). When
  creating new workbooks: Use this as the default font (combo), Font
  size (combo), Default view for new sheets (combo), Include this many
  sheets (spin). Personalize your copy of Microsoft Office: User name
  (field), Always use these values regardless of sign in to Office,
  Office Background (combo), Office Theme (combo). Then Privacy
  Settings, LinkedIn Features and Start up options.
- Formulas. Calculation options: Workbook Calculation (radio buttons
  Automatic, Partial, Manual, and under Manual "Recalculate workbook
  before saving"); in a second column at x 504 Enable iterative
  calculation, Maximum Iterations (spin), Maximum Change (field).
  Working with formulas: R1C1 reference style, Formula AutoComplete, Use
  table names in formulas, Use GetPivotData functions for PivotTable
  references, two more. Error Checking: Enable background error
  checking, Indicate errors using this color, Reset Ignored Errors.
  Error checking rules: twelve checkboxes in two columns.
- Save. Save workbooks: AutoSave files stored in the Cloud by default,
  Save files in this format (combo), Save AutoRecover information every
  n minutes (checkbox and spin), Keep the last AutoRecovered version if
  I close without saving, AutoRecover file location (field), three
  checkboxes about the backstage and places, Default local file
  location (field), Default personal templates location (field), Show
  data loss warning when editing comma delimited files. AutoRecover
  exceptions for (combo of open workbooks): Disable AutoRecover for
  this workbook only. Then offline editing, Preserve visual appearance
  and Cache Settings.
- Advanced: 57 checkboxes, 11 radio buttons and 12 combo boxes under
  Editing options; Cut, copy, and paste; File open preference; Pen;
  Image Size and Quality; Print; Chart; Display; Display options for
  this workbook (combo of workbooks); Display options for this
  worksheet (combo of sheets); Formulas; When calculating this
  workbook; General; Lotus compatibility. Those zcel has a setting for:
  "After pressing Enter, move selection" with Direction (Editing
  options); "Show this number of Recent Workbooks" and "Show formula
  bar" (Display); "Show horizontal scroll bar", "Show vertical scroll
  bar", "Show sheet tabs" (this workbook); "Show row and column
  headers", "Show formulas in cells instead of their calculated
  results", "Show page breaks", "Show a zero in cells that have zero
  value", "Show gridlines" with "Gridline color" (this worksheet);
  "Enable multi-threaded calculation" (Formulas); "Set precision as
  displayed" and "Use 1904 date system" (When calculating this
  workbook).

This is a Fluent-drawn dialog, unlike Format Cells (3.13): it follows
the Office theme. Dark was not measured; the tokens named give it.

As built (F2, `workbook/options.rs`): the dialog is on the shared frame
(`dialog::panel`), 826 wide, with the category list 139 wide at the left
and the categories zcel has a setting under: General (Show the ribbon,
which is Ribbon Display Options' three modes, and Office Theme),
Formulas (Workbook Calculation Automatic or Manual, Enable iterative
calculation, Maximum Iterations, Maximum Change, and Formula language,
which Excel keeps under Language), Save (Save AutoRecover information
every n minutes, and where the copies are kept) and Advanced (for the
sheet shown: Show formulas in cells, Show page breaks, Show gridlines).
OK puts every change in force and Cancel none. There is no picture at
the head of a page, and the sections are `dialog::section`'s.

### 3.17 Task panes docked at the right

Measured in White on a workbook with a pivot table, a chart and a
threaded comment. The dock is between the formula bar and the status
bar, at the window's right edge; the grid, its vertical scroll bar and
the sheet-tab bar end where it begins, so nothing is covered.

| Property | Value |
| --- | --- |
| Pane | `bg_pane`, with a 1 d line `#D4D4D4` on the side facing the grid; the header and its buttons as in 3.14 (28 high, 4 below the top; title at 11 from the line, `type_pane_title` confirmed by ink width; Task Pane Options and Close pane 24 x 24, 8 apart, Close 9 from the pane's right edge) |
| Width | each pane opens at its own: PivotTable Fields 350, Format Chart Area 285, Comments 320 (as found on this machine; a width the user dragged is kept by Excel, so these may not be the defaults) |
| One pane open | the dock is the pane |
| Several open | they do not sit side by side. A rail 40 wide (`bg1`) is added at the far right with one tab 40 x 40 per open pane, top down in the order opened, each a 16 px icon; the chosen tab is `bg1_selected` with a 1 px `stroke_accessible` border and radius 4. One pane shows at a time, left of the rail, and the dock is the pane's width plus 40 (Format Chart Area 325, Comments 360). Choosing another tab kept the dock's width |
| Grid | narrows by the dock's width: its right edge went from 1246 (no pane) to 921 (325) and 886 (360) |
| Roles | the rail is a pane "Pane Tabs" of `TabItem`s named after the panes; each pane has a `TitleBar` with a `MenuItem` "Task Pane Options" and a `Button` "Close pane" |

PivotTable Fields, top down, inset 8 from the pane's sides, all text
`type_body`: "Choose fields to add to report:" with a tools menu button
46 x 30 at the right; a search field 23 high with its magnifier at the
right; the field list, a white box with a 1 px `stroke_control` border,
152 high, one row of 24 per field (a checkbox 13 square at 3, the name
at 30, Semibold when the field is in the table) and "More Tables...";
"Drag fields between areas below:"; the four areas in two columns and
two rows, Filters and Columns over Rows and Values, each a 16 px icon
and its name over a white box 156 x 57 (161 in the right column), with
1 px `#ABABAB` lines between the columns and the rows; a field in an
area is a button 25 high with a chevron; at the bottom a "Defer Layout
Update" checkbox at the left and an Update button 50 x 27 at the right.

Format Chart Area: under the header a "Chart Elements" chevron and two
text tabs, Chart Options and Text Options (13.33 px, the chosen one
Semibold with a 2 px `brand_stroke` underline); a row of picture tabs
32 x 32 at a 38 pitch (Fill & Line, Effects, Size & Properties; the
chosen one outlined) over a 1 px line with a notch under the chosen
one; then collapsible sections, each a row 23 high at a 29 pitch with a
chevron and a Semibold name: Fill and Border; Shadow, Glow, Soft Edges
and 3-D Format; Size and Properties. The sections offered no UI
Automation pattern to expand them, so their controls were not read.

Comments: a "New" button 67 x 24 at the left (outline), the count
("1 item") in the middle and a Filter button 24 x 24 at the right, all
8 under the header; then a tree "Comment threads" of cards, 12 below. A
card is 295 wide, `bg1` with a 1 px `stroke1` border and radius 4, 2
inside the pane's content edge: a header row 31 high with the author's
picture 24 across, the name (Semibold, about 14.67 px), the cell
("F2", `type_caption`) and Edit comment and More thread actions buttons
at the right; the text at 35 from the card's left in `type_body`, rows
23 high per comment; and a Reply field 265 x 33 with a 1 px
`stroke_control` border, 9 inside the card's sides and 9 above its
bottom. The card of one comment is 100 high.

Not measured: the width of the zone at the pane's edge that resizes it
and the least and greatest widths; the Task Pane Options menu (not
opened); hover and focus states; a pane undocked; dark, which the
tokens give (`bg_pane` `#181818`, the line `#575757` as in 3.14).

As built (F2, `workbook/task_pane.rs`, `comments_pane.rs`, and the tail
of `pivots.rs`): the dock, the title row with Close, the rail of tabs
for several panes and the widths are as above; the line facing the grid
is `stroke1`. There is no Task Pane Options button (a pane cannot be
moved or undocked, and its size has the edge). The edge takes the
pointer over 5 px and, with the keyboard's ring on it, the Left and
Right keys in steps of 16; a pane is no narrower than 200 and leaves
the sheet 240 where the window has it (zcel's numbers; Excel's were not
measured). PivotTable Fields is laid out as above. Comments has New, the count and a card for each thread
with the cell, Resolve or Reopen, Delete, the comments and a Reply box;
the author's picture, Edit and the filter are not there. Format Chart
Area is the frame alone.

### 3.18 Outline bar

Excel's bar of a sheet with groups, measured at 175 %, in device pixels
(px) unless said; the zoom changes it and the display scale does too.

| Part | Excel |
|---|---|
| Where | the rows' bar left of the row headers, the columns' above the column headers, each outside the headers' own width; the corner between them is empty |
| Thickness | 2 px, then a square for each level of group and one more, then 2 px |
| Button | 33 px square at 100 % zoom, 62 at 200 %, 16 at 50 %, and never taller than a header less a pixel: a line of `#828790`, a line of white, a face of `#E4E4E4` |
| Sign | a minus 8 px long and 2 thick at every zoom, crossed for a plus, in `#646464` |
| Numbered buttons | beside the corner header, a digit about 5 d high at every zoom |
| Bracket | 2 px of `#ABABAB`, 13 px into its level's square (28 at 200 %, 5 at 50 %), from the group's first line to its button, with a foot of 6 px at the far end |
| Dot | 2 px square, at the bracket's place in the next level's square, beside each grouped line that has no button there |
| Ground | white |

A collapsed group shows its plus alone. With summary lines before their
groups the bracket runs the other way. In the dark and contrast themes,
which were not measured, the ground is `bg1`, the marks `fg4`, the
buttons' line `stroke_control`, their face `bg1_hover` and the signs
`fg2`. zcel draws this in `workbook/outline_bar.rs` from the shapes
`state/outline.rs` works out.

### 3.19 Format Shape pane

Excel's pane was read with UI Automation from windows of its own kept off
the screen, at 175 %, with a shape, a line, two shapes, a group, a
picture, a slicer and cells selected in turn. Lengths are in d.

| Part | Excel |
|---|---|
| Title | after what is selected: Format Shape, Format Picture, Format Slicer; Format Shape with cells selected |
| Width | 285 |
| Tabs | Shape Options and Text Options, 31 high, for what takes text; none for a line, a picture, a slicer or cells |
| Pages | buttons 32 square at a pitch of 38. Shape Options: Fill & Line, Effects, Size & Properties, and Picture for a picture; a slicer has Size & Properties alone. Text Options: Text Fill & Outline, Text Effects, Textbox |
| Sections | a button with a toggle, 19 high at a pitch of 28, its name at 33 |
| Rows | labels at 42 (radio buttons at 32), controls ending at 255; a spin box 80 by 26 with a slider 55 wide before it where the number is a share; a colour button 46 by 30; pitch 25 for radio buttons, 27 for check boxes, 31 for spin boxes |

The controls, their order, their names, the ends of the spin boxes and
their steps are in `state/format_object.rs` and its files as they were
read. With cells selected the pane stays, its controls off. "No line"
leaves the three radio buttons alone. The begin and end arrows are off for
a closed shape. The names of the choices of Direction, Compound type, Dash
type, Preset gradients and Vertical alignment, which open in menus, were
not read: they are given from knowledge of Excel, and so are the numbers
of the preset gradients but for the light ones, which Excel wrote.

What Excel writes was read from files it saved after each control was
used, and what it reads of zcel's from `check-format-pane.ps1`. A new
gradient has four stops of the first accent; an angle typed clears
`scaled`; Radial and Rectangular start from the bottom right corner. An
effect given a number when there was none is Excel's plain one with that
number.

As built (`workbook/format_pane.rs` draws, `state/format_object.rs` says
what is there and changes it): the frame is that of 3.17. The pictures of
the pages are Fluent's nearest. Sections open and close with the chevron,
the first of a page open, and stay as they were left while the window is
open. A combo box whose choices are long is under its label. Decided:

- What is typed is set by Enter, Tab or a press elsewhere in the pane;
  Escape takes it back, and pressed again leaves the pane.
- A gradient's stops are chosen on their bar and moved with Position, not
  dragged.
- With several objects selected, a value they do not share is shown as
  none; a gradient's stops and a pattern are the first one's.
- What Excel has and zcel does not is shown and off.
- A chart or a form control selected has Size & Properties alone.

## 4. Which token each surface uses

Sections 3.1 to 3.14 name the token beside each property. In summary:

| Surface | Background | Text | Borders and lines | Radius | Shadow |
| --- | --- | --- | --- | --- | --- |
| Title bar | `bg4` | `type_body` `fg1` | none | none | none |
| Search box | `bg2` | `fg3` | `stroke_search` | medium | `shadow2` |
| Tab strip | `bg4` | `type_tab` `fg1` | underline `brand_stroke` | small | none |
| Ribbon body | `bg1` | `type_body` `fg1`; labels `type_caption` | separators `stroke1` | xlarge | `shadow4` |
| Ribbon controls | none, `bg1_hover`, `bg1_pressed`, `bg1_selected` | `fg1`, icons `fg2` | `stroke_control`, `stroke_accessible` | medium | none |
| Formula bar | `bg4`; boxes `bg1` | `type_body` `fg1` | `stroke1` hairline | medium | none |
| Headers | `bg4`, `grid_header_selected_bg` | `type_tab` `grid_header_text` | `grid_header_line`, `grid_header_sep` | none | none |
| Grid | cells | cell fonts | `grid_line`, `grid_selection` | none | none |
| Sheet tabs | `bg4`; active white | `type_sheet` `fg1` | `stroke2`, `stroke1`, underline `BRAND_80` | medium, bottom only | none |
| Scroll bars | `scroll_track` | none | thumb `scroll_thumb` | circular | none |
| Status bar | `bg3` | `type_caption` `fg1` | `status_top` | none | none |
| Menus, flyouts | `bg1` | `type_body` `fg1` | `stroke_accessible`, separators `stroke1` | medium | `shadow16` |
| Dialogs | `bg1` | `type_body` `fg1` | `stroke1` | xlarge | `shadow64` |
| Task panes | `bg_pane` | `type_body`, title `type_pane_title` | `stroke1` | none | none |

## 5. Fonts

### 5.1 The interface font

Excel's interface text has Segoe UI's metrics exactly. "Conditional
Formatting" in the ribbon is 211 d wide and Segoe UI at 9 pt renders it
212 d wide; the tab, group label, status bar, header, menu and pane
title strings match Segoe UI and Segoe UI Semibold at the sizes in 2.4
to within a device pixel.

Segoe UI Variable is installed on this machine, and its Text cut has
the same advance widths as Segoe UI, so width alone cannot tell the two
apart, and at 12 px the letter shapes could not be told apart in an
enlarged capture either. Two things point to the static Segoe UI: the
11 px labels are not widened as Segoe UI Variable's Small optical size
would widen them (its "Conditional Formatting" is 4% wider), and the
Semibold strings match the static Semibold face.

Decision: zcel's interface font on Windows is `Segoe UI`, not Segoe UI
Variable as the roadmap's draft said. It matches Excel's metrics, it is
on Windows 10 as well as 11, and it avoids depending on how GPUI's text
system picks an optical size.

Stacks, first installed family wins:

| Platform | Stack | Why |
| --- | --- | --- |
| Windows | Segoe UI | Excel's font |
| macOS | SF Pro Text through the system font (`.SystemUIFont`), then Helvetica Neue | the platform's interface font; Excel for Mac does the same. Its digits and letters are about 3% wider than Segoe UI's at 12 px, so labels must size to their text and never to a fixed width |
| Linux | Selawik, then Inter, Noto Sans, Cantarell, DejaVu Sans, then the system's sans-serif | Selawik is Microsoft's open font with Segoe UI's metrics (SIL OFL) and is used when the user has it; the others are what distributions ship |

No font is bundled. Semibold is weight 600 of the same family; where a
family has no 600 (DejaVu Sans), 700 is used.

### 5.2 The cell font

New workbooks in this Excel have Aptos Narrow 11 as the Normal font.
Aptos Narrow is not installed as a system font here: it is not in the
system's font collection, and Office has it as a cloud font in
`%LOCALAPPDATA%\Microsoft\FontCache\4\CloudFonts\Aptos Narrow`, which
only Office loads. Excel does draw cells in it (the measured digits are
13 d wide at 175%, Aptos Narrow's width). An application that asks the
system for "Aptos Narrow" on this machine does not get it.

zcel uses Aptos Narrow when the system offers it and never loads it
from Office's cache or bundles it. The fallback, in order:

| Order | Family | Where | Widest digit, em | At 11 pt, 96 dpi | Line, em |
| --- | --- | --- | --- | --- | --- |
| 0 | Aptos Narrow | when installed | 0.5068 | 7.43, rounds to 7 | 1.221 |
| 1 | Calibri | Windows, macOS with Office | 0.5068 | 7.43, rounds to 7 | 1.221 |
| 2 | Carlito | Linux; metric-compatible with Calibri | 0.5068 | 7 | 1.221 |
| 3 | Arial Narrow, Liberation Sans Narrow | any | 0.4561 | 6.69, rounds to 7 | 1.147 |
| 4 | Helvetica Neue, Arial, Liberation Sans | last resort | 0.5562 | 8.16, rounds to 8 | 1.150 |

The figures for Aptos Narrow, Calibri, Arial Narrow and Arial were
measured on this machine from the font files; Carlito, Liberation Sans
Narrow and Liberation Sans are stated from their being metric copies of
Calibri, Arial Narrow and Arial, and were not measured. For comparison,
Aptos (not Narrow) is 0.5342 and Segoe UI 0.5391, both rounding to 8.

Calibri's widest digit and line height equal Aptos Narrow's to four
places, so with Calibri or Carlito as the fallback, column widths and
default row heights come out the same as Excel's: 7 px per digit, 64 px
for the default column and 20 px for the default row at 100%. Individual
letters differ in width, so text that just fits a column in Excel may
be cut or may spill differently in zcel. With the last-resort fonts the
digit is 8 px, a default column of 8.43 characters becomes 72 px, and
sheets come out one eighth wider than in Excel.

How zcel measures today, and what must change:

- `workbook.rs:1672` measures the digit width every frame as the width
  of "0" in the grid's default style, which is GPUI's default family at
  14 px (`workbook/styling.rs:18`, `FONT_SIZE`), not the workbook's
  default font at 11 pt. On Windows that is Segoe UI at 14 px, a digit
  of 7.55 px.
- `state.rs:1209` turns it into a default column of
  `(9.140625 - 5/7) x digit + 9`, which gives 68 px for a 7 px digit and
  73 px for Segoe UI's, against Excel's 64.
- `state/sizes.rs:19` converts file widths assuming a 7 px digit and
  5 px of padding, which is Excel's rule and is right.
- 11 pt is drawn at 14 px; it is 14.67 px at 96 dpi.
- The default row is 24 px (`state.rs:101`); Excel's is 20.

Decision for F3: measure the widest of the digits 0 to 9 in the
workbook's default font at its size in pixels (points x 96 / 72), round
it to whole pixels as Excel does, and use Excel's rule for a column:
`truncate((characters x digit + 5) / digit x 256) / 256` characters,
shown as `round(that x digit)` pixels at 100%, with the default of a new
sheet rounded up to a multiple of 8 pixels. Draw 11 pt at 14.67 px.

## 6. Materials

gpui-pre 0.3.12 was read in the cargo registry. Paths are relative to
`~/.cargo/registry/src/index.crates.io-*/`. No experiment was run: the
questions below are settled by the source, and the app was not built
with these options, so the behaviour is read, not seen.

### 6.1 Mica on Windows 11

A window can ask for it. `WindowBackgroundAppearance`
(`gpui-pre-0.3.12/src/platform.rs:2899`) has `Opaque`, `Transparent`,
`Blurred`, `MicaBackdrop` and `MicaAltBackdrop`. It is set with
`WindowOptions::window_background` (`platform.rs:2667`) or
`Window::set_background_appearance` (`src/window.rs:3295`). The Windows
backend (`gpui-pre-windows-0.3.12/src/window.rs:934-943`, `1606-1628`)
calls `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)` with
`DWMSBT_MAINWINDOW` for Mica and `DWMSBT_TABBEDWINDOW` for Mica Alt, and
does nothing, without an error, on builds before 22621. The renderer
supports it: the swap chain is a composition swap chain with
premultiplied alpha (`directx_renderer.rs:1318-1321`) and clears to
transparent for every appearance but `Opaque` (`:354-357`). The app has
to leave its root background transparent where the backdrop should show.

Two costs. Any appearance other than `Opaque` turns subpixel text
rendering off for the whole window (`gpui-pre-0.3.12/src/window.rs:5150`),
and Excel's text is subpixel rendered. And there is no backdrop blur for
an element inside the window (no such style exists in gpui-pre), so
acrylic menus are not possible; only the whole-window backdrop is.

What Excel does could not be determined: transparency effects are off on
this machine, and with them off Windows shows no Mica in any app. Here
Excel's chrome is the solid `bg4`.

Decision: zcel's windows are `Opaque` and the chrome is the solid `bg4`
(`#F0F0F0` light, `#0A0A0A` dark), which is exactly what Excel shows
when Mica is unavailable. Mica is not adopted now, because it costs
subpixel text. If it is tried later, it is `MicaAltBackdrop` behind the
title bar, tab strip and formula bar only, with every other surface
opaque, and the solid colours above remain the fallback before build
22621, with transparency effects off, under a contrast theme and on
battery saver.

### 6.2 Drawing into the title bar on Windows

zcel can draw the whole title bar. `TitlebarOptions`
(`platform.rs:2825`) has `appears_transparent`; set, the Windows backend
removes the caption and keeps the resize frame
(`gpui-pre-windows-0.3.12/src/window.rs:480-483`, `events.rs:775-796`).

The system's own caption buttons are not kept: with the caption removed
the app draws its buttons, as Excel does. What is kept is their
behaviour. An element marks itself with
`.window_control_area(WindowControlArea::Drag | Close | Max | Min)`
(`src/window.rs:752`, `elements/div.rs:1304`), and the backend answers
the system's hit test from those areas (`events.rs:966-1032`): `Drag`
is `HTCAPTION`, `Close` is `HTCLOSE`, `Min` is `HTMINBUTTON`, and `Max`
is `HTMAXBUTTON` (`events.rs:982`), which is what makes Windows 11 show
the snap-layouts flyout when the pointer rests on the maximize button.
Clicks on the three areas are carried out by the backend
(`events.rs:1089-1165`). Dragging and double-click to maximize come from
`HTCAPTION` reaching the system's default handler when no element takes
the event. The top resize strip is kept (`events.rs:1800-1813`).

The system menu on a right click does not come that way, which the first
run in a window showed (2026-12-14): the default handler decides where a
context-menu request fell from the window's own frame, not from the hit
test, and the frame has no caption left; `Window::show_window_menu` does
nothing on Windows. zcel therefore posts the window the message Windows
uses to pop the system menu up at a point (`WM_POPUPSYSTEMMENU`, 0x313,
which is not in the headers) from a right mouse-up on the drag area
(`workbook/system_menu.rs`, the one place in the views with a Win32
call). Alt+Space opens the same menu with no help.

So: title bar drawn by zcel, yes; snap layouts, yes by the source; the
system's drawing of the caption buttons, no. zcel draws Minimize,
Maximize or Restore, and Close at 48 x 48 with 10 px glyphs as in 3.1.
The glyphs are zcel's own strokes, not characters of Segoe Fluent
Icons, so the look does not depend on a font. Interactive parts of the
title bar (search box, Quick Access buttons) must not be inside a `Drag`
area.

There is no constant for title bar height or button size in gpui-pre;
they are zcel's (48, and 48 x 48).

As built (`workbook/title_bar.rs`), and checked in a window of the debug
build on Windows 11 by UI Automation and by window messages: the hit
test answers `HTCAPTION` on the bar either side of the search box,
`HTCLIENT` on the Quick Access buttons and the search box, `HTMINBUTTON`,
`HTMAXBUTTON` and `HTCLOSE` on the three buttons and `HTTOP` along the
top edge, over the buttons too; a click on Maximize maximizes and on
Restore restores, a double click on the bar does the same, Minimize
minimizes, a drag of the bar with the mouse moves the window, a right
click shows the system menu, and Close with unsaved changes asks. The
hit test reads the areas under the pointer as of the last mouse move
GPUI saw, not the point in the message. `HTMAXBUTTON` under the pointer
is what Windows 11 needs for the snap layouts; the flyout itself was not
seen, since the check could not hold the pointer still on a shared
desktop. Two things GPUI does not offer on Windows: `zoom_window` only
maximizes, so a screen reader's press on Restore cannot restore (a click
does), and the buttons must have no mouse handlers of their own, since a
handled click is not passed on to the system.

`ZCEL_SYSTEM_TITLE_BAR` in the environment gives the system's title bar
back on every platform, with the search box at the right end of the menu
bar.

### 6.3 macOS

Stated from another revision of the same code (`gpui_macos/src/window.rs`
in the Zed checkout under `~/.cargo/git`), because the macOS crate of
gpui-pre is not downloaded on this machine; line numbers are therefore
not given. `appears_transparent` gives a full-size content view with a
transparent title bar; the traffic lights stay the system's and are
placed with `TitlebarOptions::traffic_light_position`. The app calls
`Window::titlebar_double_click()` (`src/window.rs:7224`) on a
double-click in its title bar so that the system's setting decides, and
`start_window_move` to drag. `Blurred` puts an `NSVisualEffectView`
behind the content; there is no Mica.

Decision: on macOS the title bar is zcel's, 48 high as on Windows, with
the traffic lights at the left (position 16, 16), the app icon omitted,
the content starting 78 from the left, and no caption buttons at the
right. The window is `Opaque` with `bg4`. The system menu bar stays.

As built: written from the source and never run. A press on the bar that
the pointer then moves calls `start_window_move`; a double click calls
`titlebar_double_click`; in full screen, where the traffic lights are
hidden, the content starts 16 from the left.

### 6.4 Linux

`WindowOptions::window_decorations` takes `WindowDecorations::Server`
or `Client` (`platform.rs:827`). With `Client` the app draws the title
bar, the buttons, the shadow, the rounded corners and the resize edges
itself, using `Window::window_decorations()` for the tiling state,
`window_controls()` for which buttons the compositor allows
(`platform.rs:850`), `cx.button_layout()` for their side and order
(`src/app.rs:1829`), `start_window_move`, `start_window_resize` and
`show_window_menu` (Wayland: `gpui-pre-linux-0.3.12/src/linux/wayland/window.rs:2085-2115`;
X11: `x11/window.rs:1796-1840`), and `set_client_inset`. The example
`gpui-pre-0.3.12/examples/window_shadow.rs` shows all of it. `Blurred`
works on Wayland compositors with a blur protocol
(`wayland/window.rs:2480-2517`) and is plain transparency on X11.

Decision: on Linux zcel asks for `Client` decorations and draws the same
48-high title bar, with Minimize, Maximize and Close in the order and on
the side `button_layout()` gives, an 8 px corner radius and `shadow16`
around the window when it is not tiled or maximized. If the compositor
answers `Decorations::Server`, zcel keeps the system's title bar and
starts its own layout at the tab strip, with the search box moved to the
right end of the tab strip. The window is `Opaque`.

As built: written from the source and never run. Changed 2026-12-14: no
shadow. A shadow needs the content inset from the window's edges, and
zcel places its popups and reads the pointer in window coordinates in
many views. Strips 4 px wide just inside its edges (10 px squares at the
corners) start the resize, unless the window is tiled, maximized or full
screen. Changed again 2026-12-14: the corners are rounded, 8 px
(`radius_xlarge`), under the same conditions, with no inset. With
`Client` decorations gpui-pre already gives the surface an alpha channel
(`is_transparent`, `wayland/window.rs:651`) while the background stays
`Opaque`, so subpixel text is kept (`should_use_subpixel_rendering`,
`window.rs:5149`). gpui does not clip children to a rounded box, so
each part that lies in a corner rounds itself (`radius_window`): the
root, the title bar and the outermost caption button on each side, the
status bar, and the backstage view with its navigation column and page.
`set_client_corner_radii` tells a compositor's blur the shape. On X11
without a compositor the corners show black. A right click on the bar calls `show_window_menu`, a double
click `zoom_window`. Until the ribbon is drawn, "the tab strip" above is
the menu bar.

### 6.5 Popups

`anchored()` and `deferred()` elements draw inside the window
(`elements/anchored.rs:39`, `deferred.rs:7`), so a menu and its shadow
are clipped at the window's edge. A separate popup window anchored to a
point (`WindowKind::AnchoredPopup`) is refused on Windows
(`gpui-pre-windows-0.3.12/src/window.rs:447`) and X11. Excel's menus are
separate windows and may extend past the window. zcel's menus stay in
the window and flip or shift to fit, as `menu.rs` does now; this is a
difference from Excel to record in `docs/limitations.md` when F2 lands.

## 7. Contrast themes

No contrast theme was turned on, so nothing in this section was seen in
Excel; it is stated from how Office and Windows are documented to
behave, and it is the specification for F4 until someone measures it.

Under a Windows contrast theme Excel drops its own palette and draws
every surface from the system's colour set: backgrounds in the window
colour, text in the window text colour, the borders of controls in the
text colour at 1 px (2 px for focus), selected and hovered items in the
highlight colour with highlight text, disabled text in the grey-text
colour, links in the hot-light colour. Shadows, the ribbon card's
separate background and all tints disappear; a surface is told from its
neighbour by a border. The Office Theme setting is ignored. Cells with
no fill and automatic text take the window and window text colours;
fills and font colours the file sets are kept.

zcel reads these, and maps them so:

| System colour | Win32 index | Replaces |
| --- | --- | --- |
| Window | `COLOR_WINDOW` (5) | every `bg*` token, cells with no fill |
| WindowText | `COLOR_WINDOWTEXT` (8) | `fg1` to `fg4`, every `stroke*`, `grid_line`, `grid_header_line`, automatic cell text |
| Highlight | `COLOR_HIGHLIGHT` (13) | `bg1_hover`, `bg1_selected`, `brand_bg`, `brand_stroke`, `grid_selection`, `grid_header_selected_bg`, `scroll_thumb` |
| HighlightText | `COLOR_HIGHLIGHTTEXT` (14) | `fg_on_brand`, text on anything drawn in Highlight |
| ButtonFace | `COLOR_BTNFACE` (15) | background of buttons and combo boxes |
| ButtonText | `COLOR_BTNTEXT` (18) | their text and border |
| GrayText | `COLOR_GRAYTEXT` (17) | `fg_disabled` |
| Hotlight | `COLOR_HOTLIGHT` (26) | `brand_fg` (links) |

`grid_selection_fill` becomes Highlight at 30%. Every border that is a
hairline or `stroke_thin` in the normal themes stays that width; every
control gains a 1 px WindowText border where it had none (ribbon
buttons get one on hover and when toggled, in Highlight). All shadows
are removed.

Whether a contrast theme is on is the `HCF_HIGHCONTRASTON` bit (1) of
`SPI_GETHIGHCONTRAST`. gpui-pre exposes none of this: it has no call for
system colours, contrast or the accent (searched for `GetSysColor`,
`SPI_GETHIGHCONTRAST`, `high contrast`, `accent` in gpui-pre, its
Windows and its Linux crate). `unsafe` is denied in this workspace, so
zcel cannot call `GetSysColor` directly. Decision: read the registry
with the safe `windows-registry` crate, which is already in
`Cargo.lock` as a dependency of gpui-pre's: the flag is bit 0 of the
string value `Flags` under `HKCU\Control Panel\Accessibility\HighContrast`,
and the colours are the values `Window`, `WindowText`, `Hilight`,
`HilightText`, `ButtonFace`, `ButtonText`, `GrayText` and `HotTrackingColor`
under `HKCU\Control Panel\Colors`, each a string of three decimal
numbers, "R G B". They are read at start and again when the window's
appearance changes, which gpui-pre reports on the system's colour-set
change (`gpui-pre-windows-0.3.12/src/events.rs:1232-1255`). On this
machine, with no contrast theme, the flag is off (`Flags` is 126) and
the values are Window `#FFFFFF`, WindowText `#000000`, Highlight
`#0078D4`, HighlightText `#FFFFFF`, ButtonFace `#F0F0F0`, ButtonText
`#000000`, GrayText `#6D6D6D`, Hotlight `#0066CC`.

On macOS the equivalent is "Increase contrast", and on Linux the
portal's `contrast` setting; for both, zcel keeps its light or dark
tokens and replaces `stroke1` and `stroke2` by `stroke_accessible`.
Neither is exposed by gpui-pre today.

### 7.1 As built

Built for F4 on 2026-12-14, still without turning a contrast theme on
(other work was measuring colours on the same screen):

- `workbook/system.rs` reads `Flags` and the eight colours as above,
  through `windows-registry` 0.6 (MIT or Apache-2.0), now a direct
  dependency of the app on Windows. A colour that cannot be read drops
  the whole set and zcel draws its light or dark theme. The reader takes
  its values through a trait, and the tests feed it the values Windows'
  own theme files give (below) and this machine's.
- `Theme::contrast` in `workbook/theme.rs` maps them as the table says,
  with these choices: `stroke_control` is ButtonText, since it is the
  border of buttons and fields; `stroke_control_hover` is Highlight;
  `danger_fg`, `warning_fg` and `success_fg` are WindowText;
  `caption_*`, `status_selected` and `status_hover` are treated as hover;
  `spill` is HotLight and `point` and `thread_mark` Highlight; `paper`
  stays white, since the print preview shows what prints. ButtonFace is
  read but not used: zcel has no token for a button's face apart from
  `bg1`, so buttons are the window colour.
- Hover and selection. Excel draws a hovered or selected item in
  Highlight with HighlightText. zcel's views keep an item's text colour
  when its background changes, so `bg1_hover`, `bg1_pressed`,
  `bg1_selected`, `text_selection`, `cell_text_selection` and `point_bg`
  are Highlight mixed into Window, in tenths, as far as WindowText still
  reads on it at 4.5 to 1 (all of it when WindowText reads on Highlight
  as it is). With Night sky that is 60% of its lilac; with Desert, whose
  brown highlight takes dark text, 40%. Drawing the full Highlight needs
  each view to switch its text to HighlightText on hover and selection.
- `Theme::resolve` decides the set: `ZCEL_APPEARANCE=contrast` draws
  Night sky; otherwise a contrast theme of the system wins over the
  Office Theme setting, which then waits, as Excel's does.
- The system is asked again when a window is activated and when gpui-pre
  reports the system's light or dark mode changed. gpui-pre relays only
  `ImmersiveColorSet` changes, and only when the light or dark mode
  differs, not `WM_SYSCOLORCHANGE` or `SPI_SETHIGHCONTRAST`; and
  `windows-registry` offers no safe watch (`RegNotifyChangeKeyValue`
  needs `unsafe`). Someone who turns a contrast theme on does it in
  Settings and comes back, which activates the window.
- No shadow is drawn (`tokens::shadows`). The `dark` flag of the set is
  whether WindowText is lighter than Window.

The four contrast themes of Windows 11, from their theme files in
`C:\Windows\Resources\Ease of Access Themes` (values `R G B` as the
registry holds them; Window, WindowText, Hilight, HilightText,
ButtonFace, ButtonText, GrayText, HotTrackingColor):

| Theme | File | Window | WindowText | Hilight | HilightText | ButtonFace | ButtonText | GrayText | HotTracking |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Aquatic | `hcblack` | `#202020` | `#FFFFFF` | `#8EE3F0` | `#263B50` | `#202020` | `#FFFFFF` | `#A6A6A6` | `#75E9FC` |
| Desert | `hcwhite` | `#FFFAEF` | `#3D3D3D` | `#903909` | `#FFF5E3` | `#FFFAEF` | `#202020` | `#676767` | `#1C5E75` |
| Dusk | `hc1` | `#2D3236` | `#FFFFFF` | `#A1BFDE` | `#212D3B` | `#2D3236` | `#B6F6F0` | `#A6A6A6` | `#70EBDE` |
| Night sky | `hc2` | `#000000` | `#FFFFFF` | `#D6B4FD` | `#2B2B2B` | `#000000` | `#FFEE32` | `#A6A6A6` | `#8080FF` |

The tests hold every text token to 4.5 to 1 and every control border
to 3 to 1 on its backgrounds in all four, as in the light and dark sets.
That the registry holds exactly these values while a theme is on was
not seen.

## 8. Migrating `Theme`

`crates/zcel/src/workbook/theme.rs` has one struct of 26 colours and a
`colors::name()` function for each. The new `Theme` holds the tokens of
section 2.3; the type, spacing, radius, stroke, shadow and motion tokens
are constants beside it, since they do not change with the theme. Each
old field maps as follows.

| Old field | Old light, dark | New token | New light, dark | Note |
| --- | --- | --- | --- | --- |
| `surface` | `#FFFFFF`, `#1E1F22` | `bg1` | `#FFFFFF`, `#292929` | where it is the window's chrome (bars), use `bg4`; for the status bar `bg3`; for panes `bg_pane` |
| `cell_bg` | `#FFFFFF`, `#1E1F22` | `cell_bg` (kept) | `#FFFFFF`, `#FFFFFF` | the sheet stays white in dark; a dark-cells option is F4's |
| `grid_line` | `#E2E2E2`, `#34363B` | `grid_line` | `#E0E0E0`, `#E0E0E0` | hairline |
| `thumb` | `#00000050`, `#FFFFFF40` | `scroll_thumb` | `#707070`, `#999999` | opaque, on `scroll_track` |
| `thumb_hover` | `#00000090`, `#FFFFFF70` | `fg3` | `#616161`, `#ADADAD` | not measured |
| `header_bg` | `#F3F3F3`, `#2A2C31` | `bg4` | `#F0F0F0`, `#0A0A0A` | |
| `header_active_bg` | `#DDE6F5`, `#33415C` | `grid_header_selected_bg` for headers; `bg1_hover` for hover; `bg1_selected` for toggled | `#E1E1E1`, `#646464`; `#F5F5F5`, `#3D3D3D`; `#EBEBEB`, `#383838` | the old field did three jobs |
| `header_border` | `#D0D0D0`, `#3F4249` | `stroke1` for chrome; `grid_header_line` and `grid_header_sep` in the grid; `stroke_control` for fields | `#D1D1D1`, `#666666` | |
| `hidden_mark` | `#8C8C8C`, `#8A8D94` | `fg4` | `#707070`, `#999999` | |
| `accent` | `#2F6FDE`, `#5B96F5` | `grid_selection` in the grid; `brand_bg` for filled buttons; `brand_stroke` for underlines; `brand_fg` for text; `stroke_focus` for focus | see 2.3 | the blue goes |
| `on_accent` | `#FFFFFF`, `#FFFFFF` | `fg_on_brand` | `#FFFFFF`, `#000000` | |
| `selection_bg` | `#E9F0FC`, `#2B3A55` | `grid_selection_fill` | `#00000038` both | drawn over the cells |
| `text` | `#1F1F1F`, `#E6E6E6` | `fg1` | `#242424`, `#FFFFFF` | |
| `muted` | `#5F5F5F`, `#A0A4AB` | `fg3`; `grid_header_text` in headers; `fg_disabled` when it means disabled | `#616161`, `#ADADAD` | |
| `point` | `#1E8E3E`, `#4CC26E` | `point` (kept) | unchanged | formula point mode; not measured |
| `spill` | `#7DA7EA`, `#5F87C9` | `spill` (kept) | unchanged | not measured |
| `point_bg` | `#EAF6EC`, `#243B2C` | `point_bg` (kept) | unchanged | |
| `error` | `#C62828`, `#F07070` | `danger_fg` | `#B10E1C`, `#DE6D77` | Fluent; the dark one lightened (2.3) |
| `warning` | `#9A6700`, `#E0B443` | `warning_fg` | `#BC4B09`, `#FAA06B` | Fluent |
| `text_selection` | `#B4D5FE`, `#3B5F99` | `text_selection` (kept) | `#CDEAD7`, `#0C5E31` | `BRAND_150`, `BRAND_60`; not measured |
| `note_bg` | `#FFFFE1`, `#4A4830` | `note_bg` (kept) | `#FFFFE1`, `#FFFFE1` | a note stays yellow on the white sheet (decision 31) |
| `thread_mark` | `#7B3FD4`, `#A07CF0` | `thread_mark` (kept) | unchanged | not measured |
| `tooltip_bg` | `#FFFBE6`, `#3D3A2A` | `bg1` with `stroke1` and `shadow8` | | Fluent tooltip |
| `split_line` | `#A8A8A8`, `#6A6D74` | `grid_freeze_line` | `#9B9B9B`, `#9B9B9B` | hairline; dark not measured |
| `auto_border` | `#000000`, `#E6E6E6` | `auto_border` (kept) | `#000000`, `#000000` | the sheet is white in both themes |
| `paper` | `#FFFFFF`, `#FFFFFF` | `paper` (kept) | unchanged | |

New tokens with no old field: `bg1_pressed`, `bg2`, `bg3`, `bg_pane`,
`bg_disabled`, `fg2`, `stroke2`, `stroke_control_hover`, `stroke_search`,
`stroke_accessible`, `brand_bg_hover`, `brand_bg_pressed`,
`caption_close_hover`, `caption_hover`, `grid_header_selected_text`,
`grid_header_sep_selected`, `grid_corner`, `scroll_track`, `status_top`,
`status_selected`, `status_hover`, `slider`, `window_edge`, `success_fg`.

The colours of formula references (`formula_aids.rs:19`), of the style
presets, tab colours and conditional-format presets are document
colours, not chrome, and stay where they are.

`Theme::for_appearance` keeps its shape; it gains the contrast case of
section 7 and, in F4, the Office Theme setting (Use system setting,
Light, Dark).

Done in F4: `Theme::for_appearance` now calls `Theme::resolve` with
the Office Theme in force (`settings::office_theme`) and what the
system says about contrast (`system::look`); see 7.1.

### 8.1 As built

The migration was made on 2026-12-14. The ramps and the tokens that do
not change with the theme are in `crates/zcel/src/workbook/tokens.rs`,
the colour tokens in `workbook/theme.rs`. What was decided on the way:

- Colour tokens were added that section 2.3 does not list, for
  values section 3 gives as plain colours: `cell_text` (`#000000` in
  both themes, the text of a cell with no colour on no fill, and the
  caret of an entry typed in a cell), `cell_text_selection` (`#CDEAD7`,
  `BRAND_150`, in both themes: selected text in such an entry),
  `sheet_tab_active_text` (`#242424` in both themes, section 3.8) and
  the status colours `danger_fg`, `warning_fg` and `success_fg`.
  `tooltip_bg` is gone, as the table says.
- `point_bg` is `#EAF6EC` in both themes, where the table above keeps
  the old dark `#243B2C`: it is the background of cells, whose text is
  black on the white sheet in the dark theme too.
- `grid_selection_fill` is drawn as one opaque colour, the fill
  composited over the cell's own fill (or `cell_bg`), because a cell's
  element has one background. The result is what drawing it over would
  give: `#C7C7C7` on white.
- The toolbar stands in for the ribbon body until F1 and is `bg1`; the
  menu bar stands in for the tab strip and is `bg4` with `type_tab`
  text. The formula bar is `bg4`; its three boxes are not built, so the
  name box and the formula text sit on the band.
- A header has one border colour for both of its lines, so the line
  between headers and the line towards the cells are both
  `grid_header_sep`; `grid_header_line`, the gradient between column
  headers and the two-pixel edge of a selected header wait for F3.
- A toggled toolbar button is `bg1_selected` with a `stroke_accessible`
  border; every toolbar button has a transparent border of the same
  width so that nothing moves. A text field with the caret has a
  `stroke_focus` border, a dialog's control with the keyboard a
  `stroke_focus` ring of `stroke_thick` inside its edge.
- The scroll bars are still thin overlays on the grid: the thumb is
  `scroll_thumb` (`fg3` under the pointer) and no track is drawn.
- Dialog buttons are 24 high (`CONTROL_H`) with `stroke_control`; no
  dialog marks a default button, so none is `brand_bg` yet.
- Spacing is written with GPUI's helpers (`gap_2()`, `px_3()`), which
  are the scale under other names while the window's rem is 16 px
  (`_1` is `space_4`, `_2` `space_8`, `_3` `space_12`, `_4` `space_16`).
  A test holds the two together.
- Borders are `stroke_thin`, one logical pixel. `stroke_hairline` is a
  function of the window's scale and no view calls it yet.
- The base text of the window is `type_body`; the grid sets its own
  size back for the cells, which the Grid metrics item of F3 owns.
- Semibold is asked for as weight 600; a family without one is matched
  to its bold by the system's font matching, not by zcel.

### 8.2 Dark, surface by surface (F4)

On 2026-12-14 the debug build was opened with `ZCEL_APPEARANCE=dark`
on a workbook with a table, conditional formats, a chart, a note and a
validation list, and each surface was captured by its window handle and
looked at: every menu of the bar and a submenu, the cell menu, the
toolbar's dropdowns (font colour, chart), the name box list, Format
Cells, Paste Special, the Find, Link, Note and Comment
bars, Calculation Options, Protect Sheet, Protect Workbook, Allow Users
to Edit Ranges, Sort, Data Validation, Create Table, Row Height, Page
Setup, the print preview, Insert PivotTable's message, the filter
dropdown, the validation list and its input message, a note on hover,
function completion and the argument hint, a cell being edited with
part of its text selected (in the cell and in the formula bar), the
question box, the conditional-format rules panel and the rule bar, and
a menu item under the pointer. All read; nothing needed a token
changed except the danger red (2.3). The same surfaces were also seen
with `ZCEL_APPEARANCE=contrast`.

Found, needing a change in a view rather than a token:

- A note's box was `note_bg` with `fg1` text, dark olive in the dark
  theme. Fixed in F3: its text is `cell_text` and `note_bg` is
  `#FFFFE1` in both themes (decision 31).
- A note's mark was `danger_fg`, a chrome colour. Fixed in F3: Excel's
  red, the same in both themes.
- The filter and validation buttons on the sheet were dark squares in
  both themes. Fixed in F3: Excel's light buttons (3.7).
- The label of the Comment bar wrapped ("Comme nt"). Fixed in F3: the
  bars' labels do not wrap.
- In a contrast theme the toolbar's buttons have no border of their
  own (7), and hovered items keep their text colour (7.1).

### 8.3 Controls, flyouts and dialogs as built (F2)

The looks of 3.11 to 3.13 are in three files of
`crates/zcel/src/workbook/`. `controls.rs` draws each control once from
tokens and knows nothing of dialogs: a caller hands it an element and the
states it knows (focused, selected, disabled, open) and GPUI adds hover
and pressed. `widgets.rs` makes the controls a dialog needs of them, each
with its accessibility role, name and state and its stop for the
keyboard. `flyout.rs` holds the menu's measured layout, the table from a
command to its icon, and the mini toolbar; `menu.rs` keeps the menus'
behaviour and draws through it. The dialog frame is `dialog::panel`, so a
dialog has it by being a dialog.

Decisions taken while building, for whoever would take them otherwise:

- The default button is drawn in the brand colour and stands first, OK
  before Cancel, in every dialog. Enter is still handled by each
  dialog's own `Confirm`, so the drawn default and the one Enter presses
  agree by convention, not by construction.
- An access key is written as `&` in a label. A label before a control
  (`dialog::label`) gives its key to the control made next; before a
  list, a grid of swatches or a set of radio buttons the key goes to the
  chosen one. Alt with the letter focuses the control and presses it
  when it is a button, a checkbox or a lone radio button. The letters
  are always underlined.
- A dialog is dragged by its title row and stays whole inside the
  window; where it was dragged to is forgotten when it closes.
- A combo box steps through its options with the arrows while closed,
  as Excel's dialogs do, and opens with Space, Alt+Down's stand-in, or a
  click; Escape closes its list before it closes the dialog. Options
  Excel has and zcel has not are listed disabled and stepped over.
- List rows are 16 high, the line of the body type, where Excel's are
  14: the text is 12 px, not 9 pt Segoe at Excel's 14.
- Format Cells opens with the focus on its tab strip, as Excel's does,
  and Tab goes through each page in Excel's order. Its colour buttons
  are combo boxes that drop the palette with More Colors under it, which
  opens Excel's Colors dialog (`more_colors.rs`) over the one that asked.
  The presets of the Border page are text buttons, not pictures.
- A dialog over a dialog (Fill Effects, Colors) has a `dialog::scope` of
  its own and takes the focus handle and the keys of the one under it,
  which is drawn without them until the upper one closes.
- Format Cells puts on the cells only what was changed in it. Borders are
  compared line by line, as the selection's lines by place, so a line its
  cells do not agree on stays as each has it. OK is one undo step,
  whatever pages it touched.
- Cell Styles is a panel like Table Style, not a list hung from the
  ribbon: six styles to a row, each 100 by 22 in its own look, in
  Excel's groups and order, with New Cell Style and Merge Styles under
  them. A style the cell follows is not stored apart from the cell's
  look: each of the six parts that equals the style's is the style's
  (`book/cell_styles.rs`). The Style dialog stays open under Format
  Cells, and ticks a part that was changed there. Excel's message for a
  name that is taken is in the dialog's error line, not a box.
- The focus ring of a menu is on the item the keyboard chose; an item
  the pointer is over is lit without a ring, and moving the pointer
  takes the ring away.
- The mini toolbar is two rows in a bar 279 by 56, 15 px over the menu.
  Its tools and their order are from memory of Excel's and want checking
  against Excel.

The AutoFilter flyout (`filter.rs`) is a menu and a form in one
surface, so it keeps a keyboard of its own instead of the dialog's
stops: a place (a menu row, the search box, a row of the checked list,
OK or Cancel) that Tab moves between the parts and the arrows move
within, as read from Excel's. Typing reaches the search box only while
the place is there; elsewhere a letter is a row's access key. Find and
Replace and the AutoFilter's two dialogs are not modal: while one has
the keyboard, Alt and a letter is its access key and the ribbon's
KeyTips wait. The message box (`prompt.rs`) is a view of its own and
draws the dialog's frame from the same tokens and the shared button.

## 9. Other scales

Only 175% was measured. What follows is derived and marked so.

- Excel multiplies each logical size by the scale and rounds to whole
  device pixels, element by element. At 150% a 48 title bar is 72 d, a
  30 tab strip 45 d, a 24 control 36 d, a 22 status bar 33 d, a 38
  formula bar 57 d. At 175% positions that are sums of rounded parts
  differ from the rounded sum by a pixel (a 24 row is 42 d and three
  rows with gaps come to 45 d pitch, not 44.6); at 150% and 200% most
  products are whole and this does not arise.
- A 1 px stroke is 2 d at 175% (measured: separators, borders of
  controls, menu borders) and would be 2 d at 150% and 200%.
- Hairlines stay 1 d at every scale (measured at 175% only).
- The selection border was 2 d and the fill handle 7 d at 175%. Whether
  they are 2 and 5 at 100% and 3 and 9 at 200% was not determined.
- Type is set in points, so it scales exactly: 9 pt is 12 px at 100%,
  18 d at 150%, 21 d at 175%, 24 d at 200%.
- Icons are 16 and 32 logical pixels; Excel has separate artwork for
  100%, 125%, 150% and 200%. zcel's SVG icons scale.
- The default column is not a fixed logical width, because the digit
  width is rounded in device pixels before it is multiplied: 64 d at
  100%; by the rule in 3.7, 80 d at 125% (digit 9, padding 6), 96 d at
  150% (digit 11, padding 7), 120 d at 175% (measured), 136 d at 200%
  (digit 15, padding 10). In logical pixels that is 64, 64, 64, 68.6
  and 68. zcel does the same (decision 12).
- The default row was 34 d at 175% (19.4 px); 20 d at 100% is derived.

## 10. Decisions

Each is made here and can be reversed by whoever disagrees.

1. Interface font on Windows is Segoe UI, not Segoe UI Variable (5.1).
2. Excel's sizes win over Fluent's type ramp: 11, 12, 13.33, 14, 15 px
   (2.4).
3. The brand ramp is built around four measured greens; the selection
   green `#217346` stays outside it (2.2).
4. Windows are opaque; Mica is not adopted, because it costs subpixel
   text (6.1).
5. zcel draws its own caption buttons at 48 x 48 and gets snap layouts
   through the hit test (6.2).
6. Linux uses client-side decorations, falling back to the system's
   title bar (6.4).
7. Dialogs keep Excel's layout but are drawn from tokens, where Excel
   uses the system's colours (3.13). No scrim.
8. The single-line ribbon has no oracle in Excel for Windows and should
   be dropped from F1 or postponed (3.4).
9. Contrast colours are read from the registry through
   `windows-registry`, because `unsafe` is denied (7).
10. The sheet stays white in the dark theme, as in Excel (2.3).
11. Menus stay inside the window (6.5).
12. Columns are whole device pixels, counted in the default font's digit
    rounded on the screen they are shown on, as in Excel (9). Changed
    2026-12-27; until then a default column was 64 logical pixels at every
    scale, because the grid is laid out in logical pixels and one width
    for all screens was simpler. That made columns 7% narrower at 175%
    than Excel's while the text was as wide, so amounts that fit in Excel
    were hashes. Measured in Excel at 175% (digit 13 d): a default column
    is 120 d, and stored widths of 9.140625, 8.7109375, 12 and 20 are 119,
    113, 156 and 260 d, by the formula of decision 13 with the digit of
    the screen. What the change costs:
    - A file opened on another screen shows up to 7% more or fewer
      columns, and a window moved between screens is laid out again. The
      stored widths stay as they are: opening and saving writes what was
      read (until this change the writer rounded widths to sevenths of a
      digit and left out those of 64 pixels at 100%), where Excel writes its screen's pixels back (9.140625 comes
      out of Excel at 175% as 9.15234375). Only a column that is resized
      or fitted is stored in the digit of the screen it is done on, as
      in Excel, and so may be a pixel off on another.
    - Pages do not follow the screen: PDF pages have a geometry of
      their own, and Page Layout view and pictures of cells count
      columns as a 100% screen does. Going to Page Layout view at 175%
      therefore narrows the columns a little.
    - Frozen panes and splits need nothing: they are lines, and the
      columns' sums. A split bar kept in twips may stand a few pixels off
      when the file is opened at another scale.
    - A drawing anchored to two cells is stretched with its columns; one
      anchored to one cell keeps its size. Excel does both. An offset into
      a column is a length and no share of it, cut off at the column's end
      on the screen it is shown on (measured at 175%, with default widths
      of 9.14 and 20 and two default fonts). Only a drawing that is moved
      or sized gets offsets of that screen.
    - Widths are no longer whole logical pixels (68.57 at 175%), so tests
      of `GridState` count at a scale of 1, which is the default there;
      a window under test has a scale of 2.
    Rows still are whole logical pixels: 35 d at 175% where Excel has 34.
    Their height is kept in the book in points, so rounding it on the
    screen would change files.
13. The grid's arithmetic is Excel's at 100% (measured through COM on a
    175% screen and reduced; `crates/zcel/src/state/metrics.rs` holds
    the rules and the tables): a row of a font is
    `max(em, ascent) + descent + 1` pixels, with the em, the Windows
    ascent and the descent each rounded to whole pixels; a column of
    `n` stored characters is `trunc((256 n + trunc(128 / digit)) / 256
    x digit)` pixels; the padding of a column is `2 x ceil(digit / 4)
    + 1`; a height from a file is cut down to whole pixels unless it is
    within an eighth of the next one; the row headers are three digits
    wide, or as many as the last row on screen has, plus a column's
    padding. Zoom multiplies the result, and so does the screen's scale
    for rows; for columns the digit is one of the screen (12).
14. Cell text is padded 2 px from the cell's left edge and 2 px from
    the gridline on its right, with no padding above or below: a line
    is as tall as the row Excel gives its font and stands on the cell's
    bottom edge.
15. The fill handle is 7 device pixels with its white edge counted in
    (6 of green), so that it is centred on the 2-pixel border; it takes
    a press within a square of 9 logical pixels around the corner.
16. New books stay Calibri 11 in the model; Aptos Narrow is drawn when
    a file names it and it is installed.
17. Dashed outlines (copy, pointing, fill target) lie where the
    selection's border does, over a line of the sheet's colour.
18. The horizontal scroll bar is in the sheet-tab bar, in the element
    `sheet-tabs-rest` at the end of `render_tabs` (`workbook/tabs.rs`),
    right-aligned and ending under the vertical bar (3.8, 3.9). The tabs
    have `TabRatio` (0.6) of the bar beside the corner, as a new Excel
    window gives them, and the grip between moves it; the ratio is the
    window's and is not saved with the file. With panes side by side the
    bar is cut into one per band of columns, each as wide as its share of
    the cells, where Excel cuts its bar at the split bar's place.
19. The dark danger red is Fluent's lightened to `#DE6D77`, the least
    that reads at 4.5 to 1 on the dark `bg1`; there is no Excel value
    to follow (2.3). F4.
20. File > Office Theme names its choices as Excel's Office Theme does:
    Use system setting, White and Black; `settings.txt` keeps them as
    `system`, `light` and `dark` (1, 2.3). F4.
21. In a contrast theme, a hovered or selected item is Highlight mixed
    into Window as far as WindowText reads on it, not Highlight with
    HighlightText, until the views switch text colour on hover (7.1).
    F4.
22. Reduced motion on Windows is read from `UserPreferencesMask` in the
    registry, because `SystemParametersInfo` needs `unsafe` (2.7). A
    contrast theme turned on while zcel runs is noticed when the window
    is activated, for want of a safe registry watch (7.1). F4.
23. The title bar's search box finds commands only: the actions of the
    menus by name, with the menu each is in beside it (3.1). It does not
    search the sheet, the help or the files, as Excel's does.
24. After the file name the title bar says "Saved to this PC" for a
    saved file ("Saved to my Mac" on macOS), "Edited" for unsaved
    changes and "Saving…" during a save, and nothing for a new book.
    Excel says nothing about unsaved changes there without AutoSave;
    "Edited" is what zcel's window title has always said.
25. F6 goes grid, status bar, title bar, menu bar (the ribbon's place)
    and round, Shift+F6 back. The order is Office's as recalled, not
    checked against Excel on this machine. Inside the title bar and the
    status bar the keyboard's focus stays on the window and the control
    with the ring claims it for a screen reader, as the menu bar does.
26. Normal is the status bar's current view; Page Layout and Page Break
    Preview are drawn disabled, because zcel has neither view (its Page
    Breaks command draws the breaks in the normal view).
27. The zoom slider has 100% at its middle tick, as Excel's has: the
    left half runs evenly from 10% to
    100%, the right half from 100% to 400%.
28. The formula bar's chevron (Ctrl+Shift+U)
    keeps the bar three lines tall; the bar still grows with an entry
    of several lines without it, which Excel's does not.
29. A disabled sheet-tab scroll button is `fg_disabled`, not the
    measured `#979797`, so that no view holds a colour (3.8).
30. The system menu on Windows is asked for with one Win32 call, in a
    module that allows `unsafe` for it as `single_instance.rs` does
    (6.2).
31. What Excel draws on its sheet (3.7, the marks) keeps Excel's colours
    in every theme but a contrast one, as the sheet itself stays white:
    they are constants of `workbook/sheet_look.rs`, like a document's
    colours, not theme tokens. A contrast theme gives them the window's
    colours. A note's box is `note_bg` (`#FFFFE1` in both themes) with
    `cell_text`; a threaded comment's card is the window's (`bg1`,
    `fg1`), light or dark with the theme, as Excel's card is. F3.
32. The row Excel gives the smallest Calibri sizes (7, 10 and 11 pixels
    to the em) is a pixel off the rule of `state/metrics.rs`; zcel keeps
    the rule there rather than a table of exceptions (8 points at 96
    dpi is 15 pixels, Excel's 14). F3.
33. The backstage view covers the window from under zcel's title bar
    down, and the title bar keeps its search box and buttons; Excel
    empties its title bar of all but the caption buttons. The search
    box lists the view's pages and commands, so it stays. F2.
34. The backstage's navigation is one list to the keyboard: the arrows
    move the ring and Enter or Space shows the page or runs the
    command. Excel shows a page as the ring arrives on its item; here
    the ring can pass Save and Close without running them. Tab goes on
    into the page. F2.
35. Save in the backstage writes a workbook that has a file zcel can
    write and otherwise shows Save As, as Excel's does. Save As offers
    the macro-enabled types for any workbook, as Excel does, though zcel
    only keeps macros and makes none, tab-delimited text as `.tsv`,
    and PDF, which goes through the export. F2.
36. The Print page replaces the print preview view: Ctrl+P and every
    "Print Preview" open the backstage on Print. Margins and scaling
    are offered by Excel's names (Normal, Wide, Narrow; No Scaling, Fit
    Sheet, Fit All Columns, Fit All Rows) and anything else reads
    Custom and opens Page Setup. F2.
37. AutoRecover became a setting (`autorecover`, `autorecover-minutes`
    in `settings.txt`), with zcel's every minute as the default rather
    than Excel's 10, so that nobody's recovery copies get rarer by an
    update. `ZCEL_AUTOSAVE_SECS` still overrides it. F2.
38. A task pane is not modal. PivotTable Fields was at first (its
    choices applied by OK, the grid waiting); since 2026-12-14 it is
    Excel's live pane, an ordinary one to `keyboard.rs`. It comes and
    goes with the selection, unless closed, which lasts until Field List
    opens it again. A report filter's items are chosen at its cell, and
    the pivot dialogs, at most one open, share one text field's state
    (`FieldDialogs`). F2, 0.4-I.
39. F6 stops at the task pane straight after the grid (25): grid, task
    pane, status bar, title bar, ribbon. In a pane Tab and the arrows
    move among its controls as in a dialog, the title row's Close and
    the edge coming last, and Escape gives the grid the keyboard and
    leaves the pane open. A width given to a pane is kept for the run,
    for every window; which panes are open is each window's own. F2.
40. One part owns the keyboard in a frame, decided by `keyboard.rs`
    before anything is drawn, in this order: the question box; an open
    menu; the backstage view while it has the focus; a task pane; the
    search box; the Name Box; a ribbon field; then the window's own
    focus, which is the grid, the cell editor, the menu bar, the ribbon
    or the title bar as `RootFocus` says; anything else is a dialog.
    The modal part open (question, dialog, backstage, PivotTable
    Fields, in that order) takes GPUI's focus back when a click, a
    title-bar button or a screen reader puts it behind (the title
    bar's search box under a dialog included), or a dialog closing
    leaves it on the dialog's own handle; a dialog's focus is kept
    under the question box too. Only that
    part's first claim of the screen reader's focus is granted. A press
    of a control behind a modal part waits, as Excel's modal windows
    hold every click behind them: a dialog holds the backstage and the
    panes, the backstage holds the panes. F2.
41. A file a window has open is not read again, however its path is
    spelt: one open function (`document.rs`, `open_file`) serves
    Browse, the system dialog, the recent list, a drop, the command
    line and a launch from Explorer, compares files by the system's
    identity of each (`same-file`), brings the window forward, and,
    when it has changes, asks Excel's question: "X is already open.
    Reopening will cause any changes you made to be discarded. Do you
    want to reopen X?" Yes reads the file again. F2.
42. Save As drops dots and spaces at the end of a name before adding
    the extension, as Windows and Excel do (`foo.` is `foo.xlsx`), and
    refuses a full path over 255 characters, Excel's measured limit
    (it saves 255 and fails at 256). Ctrl+S in the backstage view is
    the navigation's Save: the view closes and the workbook is saved,
    or Save As shows for one with no file. F2.
43. A panic writes each window's unsaved changes, as last drawn, to
    its recovery copy before the process ends, when AutoRecover is on,
    and appends the panic to `crash.log` beside the copies; the next
    launch opens them as it opens AutoRecover's. GPUI's accessibility
    checks (two active descendants, a claim on the focused node) panic
    in debug builds only; a release build logs them. F2.

## 11. Not verified

- Nothing was measured at 100%, 150% or 200%. Logical values are the
  175% values divided by 1.75; the 100% row height and column width are
  derived from font metrics.
- Colorful and Dark Gray themes; any contrast theme; Mica. The
  contrast set of F4 (7.1) was seen only through
  `ZCEL_APPEARANCE=contrast`, never with Windows' own contrast theme on,
  and Windows' Animation effects were never switched off to see the bit
  of `UserPreferencesMask` change (2.7).
- Hover on ribbon tabs, sheet tabs and headers showed no change in the
  captures; a text-only change would have been missed.
- Pressed and hover colours of the brand button, focus rings outside a
  flyout, disabled controls in the ribbon, the checked state of a menu
  item, tooltips, the copy outline, the dark frozen-pane line.
- Line heights of the type ramp, and all of motion.
- Corner radius and shadow of menus, flyouts and dialogs (drawn by the
  system outside the captured window).
- Contextual tabs, KeyTips, galleries. Of the backstage, the Options
  dialog and the right-docked panes (3.15 to 3.17): anything in the
  Black theme, hover and pressed states, the pane's resize zone, and
  the controls inside Format Chart Area's sections.
- That the snap-layouts flyout and Mica work in a gpui-pre window: read
  in the source, not run.
- The macOS statements come from a neighbouring revision of GPUI, not
  from gpui-pre's own macOS crate.
- Carlito's and Liberation's metrics, and every font statement about
  macOS and Linux.
- Whether Excel uses Segoe UI or Segoe UI Variable Text cannot be told
  from widths; the conclusion in 5.1 rests on the 11 px labels and the
  Semibold strings.

## 12. The size of the release program

Since SVG pictures are drawn on a thread whose panics are caught
(`crates/zcel_io/src/raster/svg.rs`), the release build unwinds, and the
Windows program grew from 38 MB to 57 MB. Measured on 2026-12-25 with one
source tree and `[profile.release]` changed in one setting at a time
(sizes in MB of a million bytes; "packed" is LZMA2, as the installer
packs it):

| Build | Program | Code | Read-only data | `.pdata` | Packed |
|---|---|---|---|---|---|
| as it is: unwind, thin LTO, `opt-level` 3 | 57.5 | 43.2 | 12.6 | 1.4 | 14.3 |
| `panic = "abort"` | 38.5 | 30.9 | 6.9 | 0.3 | 11.5 |
| unwind, fat LTO | 55.5 | 42.2 | 11.7 | 1.3 | 14.1 |
| unwind, `opt-level = "s"` | 43.5 | 29.8 | 11.8 | 1.4 | 10.8 |

Unwinding costs 19.1 MB, 2.8 MB of a download. 12.3 MB of it is code,
what drops each function's values when a panic passes through it, and
6.8 MB the tables that say where that code is. All of the program pays,
though only one thread uses it: the panic hook (`workbook/recovery.rs`)
ends zcel on a panic anywhere else. Since 2026-12-25 the image Excel keeps
of an adjusted picture, in JPEG XR, is read the same way
(`raster/guard.rs` holds both), so whatever is done about unwinding has to
serve that thread too; a build that aborts does not compile.

What could be done:

- **Leave it.** Costs nothing more; the installer grows by a quarter.
- **Unwind in one crate only.** Not possible: Cargo has no `panic`
  setting for one package, and a panic in usvg has to pass through the
  standard library and zcel's own code.
- **Abort, with the hook holding the thread.** The hook runs before the
  program ends. On the thread that draws an SVG it could say that the
  picture failed and then wait for ever, so that the program never gets
  to its end. 38.5 MB, and no second process. Each picture that panics
  leaves its thread behind, with what it had allocated and any lock it
  held, so the drawing would have to own its bytes, share no lock with
  the rest and be tried once for each picture. A program of thirty lines
  built with `panic = "abort"` lived through 197 such panics and still
  ended on one elsewhere; zcel was not built this way.
- **Abort, with SVGs drawn in a child process.** Either zcel starts
  itself with an argument (38.5 MB) or a small program goes with it: one
  that only draws SVGs, `examples/fuzz_svg.rs`, is 4.1 MB with
  unwinding. The only one that also survives a stack overflow or running
  out of memory, which nothing in the program can catch, and the child
  could be given fewer rights. It costs a process for each picture or
  one kept waiting, a way to pass bytes and pixels, a time limit, and a
  second file to sign if it is a program of its own.
- **Abort, with checks so strict that nothing panics.** `weigh.rs` and
  `measure.rs` check already, and catching is there for what they miss.
  No list of checks can be shown to be complete for usvg, resvg and
  tiny-skia, and the first miss would end zcel over a picture. As a
  second line only.
- **`opt-level = "s"`.** 14 MB less while still unwinding, and the
  smallest download, but it makes calculation, opening files and drawing
  slower by an amount not measured here; `perf_check` would have to be
  run first. For the crates outside the calculation and the drawing
  alone it would save less.
- **Fat LTO.** 2 MB less. The last step alone took 18 minutes here, on a
  machine shared with other builds, where the whole build with thin
  LTO took 25.
- **`strip`** is on already.

If the size matters, the held thread is the least work and the child
process the most protection. The profile is unchanged until that is
decided.
