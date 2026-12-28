//! The letters Excel gives the items of the menus its ribbon controls
//! open, which a KeyTip opens with their letters showing (Alt, H, E
//! opens Clear, whose Clear All is A). Read from Excel 365 for Windows
//! over UI Automation (each item's access key), Home tab, 2026-12.
//!
//! A menu's items not listed here, and the menus of other controls, take
//! the letters the menus choose for themselves (`workbook/menu.rs`).

/// Excel's letters for the items of the menus of each control, by the
/// control's id and the item's name (without a trailing ellipsis).
const LETTERS: &[(&str, &[(&str, char)])] = &[
    (
        "home.clipboard.copy",
        &[("Copy", 'c'), ("Copy as Picture", 'p')],
    ),
    (
        "home.font.underline",
        &[("Underline", 'u'), ("Double Underline", 'd')],
    ),
    (
        "home.font.borders",
        &[
            ("Bottom Border", 'o'),
            ("Top Border", 'p'),
            ("Left Border", 'l'),
            ("Right Border", 'r'),
            ("No Border", 'n'),
            ("All Borders", 'a'),
            ("Outside Borders", 's'),
            ("Thick Outside Borders", 't'),
            ("Bottom Double Border", 'b'),
            ("Thick Bottom Border", 'h'),
            ("Top and Bottom Border", 'd'),
            ("Top and Thick Bottom Border", 'c'),
            ("Top and Double Bottom Border", 'u'),
            ("Draw Border", 'w'),
            ("Draw Border Grid", 'g'),
            ("Erase Border", 'e'),
            ("Line Color", 'i'),
            ("Line Style", 'y'),
            ("More Borders", 'm'),
        ],
    ),
    (
        "home.alignment.orientation",
        &[
            ("Angle Counterclockwise", 'o'),
            ("Angle Clockwise", 'l'),
            ("Vertical Text", 'v'),
            ("Rotate Text Up", 'u'),
            ("Rotate Text Down", 'd'),
            ("Format Cell Alignment", 'm'),
        ],
    ),
    (
        "home.alignment.merge_center",
        &[
            ("Merge & Center", 'c'),
            ("Merge Across", 'a'),
            ("Merge Cells", 'm'),
            ("Unmerge Cells", 'u'),
            ("Center Across Selection", 's'),
        ],
    ),
    ("home.number.number_format", &[("More Number Formats", 'm')]),
    (
        "home.styles.conditional_formatting",
        &[
            ("Highlight Cells Rules", 'h'),
            ("Top/Bottom Rules", 't'),
            ("Data Bars", 'd'),
            ("Color Scales", 's'),
            ("Icon Sets", 'i'),
            ("New Rule", 'n'),
            ("Clear Rules", 'c'),
            ("Manage Rules", 'r'),
            ("Greater Than", 'g'),
            ("Less Than", 'l'),
            ("Between", 'b'),
            ("Equal To", 'e'),
            ("Text that Contains", 't'),
            ("A Date Occurring", 'a'),
            ("Duplicate Values", 'd'),
            ("More Rules", 'm'),
            ("Top 10 Items", 't'),
            ("Top 10 %", 'p'),
            ("Bottom 10 Items", 'b'),
            ("Bottom 10 %", 'o'),
            ("Above Average", 'a'),
            ("Below Average", 'v'),
            ("Clear Rules from Selected Cells", 's'),
            ("Clear Rules from Entire Sheet", 'e'),
            ("Clear Rules from This Table", 't'),
            ("Clear Rules from This PivotTable", 'p'),
        ],
    ),
    (
        "home.cells.insert",
        &[
            ("Insert Cells", 'i'),
            ("Insert Copied Cells", 'e'),
            ("Insert Sheet Rows", 'r'),
            ("Insert Sheet Columns", 'c'),
            ("Insert Table Rows Above", 'a'),
            ("Insert Table Columns to the Left", 'l'),
            ("Insert Sheet", 's'),
        ],
    ),
    (
        "home.cells.delete",
        &[
            ("Delete Cells", 'd'),
            ("Delete Sheet Rows", 'r'),
            ("Delete Sheet Columns", 'c'),
            ("Delete Table Rows", 'l'),
            ("Delete Table Columns", 'm'),
            ("Delete Sheet", 's'),
        ],
    ),
    (
        "home.cells.format",
        &[
            ("Row Height", 'h'),
            ("AutoFit Row Height", 'a'),
            ("Column Width", 'w'),
            ("AutoFit Column Width", 'i'),
            ("Default Width", 'd'),
            ("Hide & Unhide", 'u'),
            ("Rename Sheet", 'r'),
            ("Move or Copy Sheet", 'm'),
            ("Tab Color", 't'),
            ("Protect Sheet", 'p'),
            ("Unprotect Sheet", 'p'),
            ("Lock Cell", 'l'),
            ("Format Cells", 'e'),
            ("Hide Rows", 'r'),
            ("Hide Columns", 'c'),
            ("Hide Sheet", 's'),
            ("Unhide Rows", 'o'),
            ("Unhide Columns", 'l'),
            ("Unhide Sheet", 'h'),
        ],
    ),
    (
        "home.editing.autosum",
        &[
            ("Sum", 's'),
            ("Average", 'a'),
            ("Count Numbers", 'c'),
            ("Max", 'm'),
            ("Min", 'i'),
            ("More Functions", 'f'),
        ],
    ),
    (
        "home.editing.fill",
        &[
            ("Down", 'd'),
            ("Right", 'r'),
            ("Up", 'u'),
            ("Left", 'l'),
            ("Across Worksheets", 'a'),
            ("Series", 's'),
            ("Justify", 'j'),
            ("Flash Fill", 'f'),
        ],
    ),
    (
        "home.editing.clear",
        &[
            ("Clear All", 'a'),
            ("Clear Formats", 'f'),
            ("Clear Contents", 'c'),
            ("Clear Comments and Notes", 'm'),
            ("Clear Hyperlinks", 'l'),
            ("Remove Hyperlinks", 'r'),
        ],
    ),
    (
        "home.editing.sort_filter",
        &[
            ("Sort A to Z", 's'),
            ("Sort Z to A", 'o'),
            ("Custom Sort", 'u'),
            ("Filter", 'f'),
            ("Clear", 'c'),
            ("Reapply", 'y'),
        ],
    ),
    (
        "home.editing.find_select",
        &[
            ("Find", 'f'),
            ("Replace", 'r'),
            ("Go To", 'g'),
            ("Go To Special", 's'),
            ("Formulas", 'u'),
            ("Notes", 'n'),
            ("Conditional Formatting", 'c'),
            ("Constants", 'n'),
            ("Data Validation", 'v'),
            ("Select Objects", 'o'),
            ("Selection Pane", 'p'),
        ],
    ),
    // The menu of a field in an area of the PivotTable Fields pane. Its
    // other items (Move to Report Filter and the like) have none there.
    (
        CHIP_MENU,
        &[
            ("Move Up", 'u'),
            ("Move Down", 'd'),
            ("Move to Beginning", 'g'),
            ("Move to End", 'e'),
            ("Field Settings", 'n'),
            ("Value Field Settings", 'n'),
        ],
    ),
    // From memory: the menu takes a paste, which no probe may make.
    (
        PASTE_OPTIONS,
        &[
            ("Paste", 'p'),
            ("Formulas", 'f'),
            ("Formulas & Number Formatting", 'o'),
            ("Keep Source Formatting", 'k'),
            ("No Borders", 'b'),
            ("Keep Source Column Widths", 'w'),
            ("Transpose", 't'),
            ("Merge Conditional Formatting", 'g'),
            ("Values", 'v'),
            ("Values & Number Formatting", 'a'),
            ("Values & Source Formatting", 'e'),
            ("Formatting", 'r'),
            ("Paste Link", 'n'),
            ("Picture", 'u'),
            ("Linked Picture", 'i'),
        ],
    ),
    (AUTOFILL_OPTIONS, FILL_LETTERS),
    (FILL_MENU, FILL_LETTERS),
    (
        DROP_MENU,
        &[
            ("Move Here", 'm'),
            ("Copy Here", 'c'),
            ("Copy Here as Values Only", 'v'),
            ("Copy Here as Formats Only", 'f'),
            ("Link Here", 'l'),
            ("Create Hyperlink Here", 'h'),
            ("Shift Down and Copy", 's'),
            ("Shift Right and Copy", 't'),
            ("Shift Down and Move", 'd'),
            ("Shift Right and Move", 'r'),
            ("Cancel", 'a'),
        ],
    ),
];

/// Those of the menu a drag of the fill handle with the right button ends
/// in. Excel's Flash Fill has F as Fill Formatting Only does; here it is
/// given one that is free.
const FILL_LETTERS: &[(&str, char)] = &[
    ("Copy Cells", 'c'),
    ("Fill Series", 's'),
    ("Fill Formatting Only", 'f'),
    ("Fill Without Formatting", 'o'),
    ("Fill Days", 'd'),
    ("Fill Weekdays", 'w'),
    ("Fill Months", 'm'),
    ("Fill Years", 'y'),
    ("Linear Trend", 'l'),
    ("Growth Trend", 'g'),
    ("Series", 'e'),
];

/// The owner of the menu of a field of the PivotTable Fields pane, which
/// is not a control of the ribbon.
pub const CHIP_MENU: &str = "pivot-fields-chip";

/// The owners of the menus of the buttons that come up at the cells, and
/// of those a drag with the right button ends in.
pub const PASTE_OPTIONS: &str = "paste-options";
pub const AUTOFILL_OPTIONS: &str = "autofill-options";
pub const INSERT_OPTIONS: &str = "insert-options";
pub const FILL_MENU: &str = "fill-menu";
pub const DROP_MENU: &str = "drop-menu";

/// The letter Excel gives `item` in the menu of the control `owner`, if
/// it was read.
pub fn excel_letter(owner: &str, item: &str) -> Option<char> {
    // Without the mark of the choice in force.
    let item = item.strip_prefix("\u{2713} ").unwrap_or(item);
    let bare = item.trim_end_matches(['\u{2026}', '.']);
    LETTERS
        .iter()
        .find(|(id, _)| *id == owner)?
        .1
        .iter()
        .find(|(name, _)| *name == bare)
        .map(|&(_, letter)| letter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ribbon::content;

    #[test]
    fn every_control_named_is_one_of_the_ribbons() {
        for (id, _) in LETTERS {
            let others = [
                CHIP_MENU,
                PASTE_OPTIONS,
                AUTOFILL_OPTIONS,
                FILL_MENU,
                DROP_MENU,
            ];
            assert!(
                others.contains(id) || content::control(id).is_some(),
                "{id}"
            );
        }
    }

    #[test]
    fn a_letter_is_found_by_the_control_and_the_items_name() {
        assert_eq!(excel_letter("home.editing.clear", "Clear All"), Some('a'));
        assert_eq!(
            excel_letter("home.cells.format", "Format Cells\u{2026}"),
            Some('e')
        );
        assert_eq!(excel_letter("home.editing.clear", "Bold"), None);
        assert_eq!(excel_letter("view.window.new_window", "Clear All"), None);
    }
}
