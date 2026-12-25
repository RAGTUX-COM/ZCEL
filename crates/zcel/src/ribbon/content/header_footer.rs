//! The Header & Footer tab, shown while a header or footer is typed in
//! Page Layout view.

use super::*;
use crate::state::{HeaderElement, HeaderOption};

/// The ready-made headers or footers, as a menu.
fn presets(f: &Facts, footer: bool) -> Vec<MenuItem> {
    let named = f.header_footer.as_ref().map(|h| h.presets.as_slice());
    (0..ra::HEADER_PRESETS)
        .map(|index| {
            let name = named
                .and_then(|names| names.get(index))
                .map_or_else(|| ra::header_preset_name(index), Clone::clone);
            MenuItem::action(name, ra::SetHeaderPreset { footer, index })
        })
        .collect()
}

macro_rules! element {
    ($id:literal, $label:literal, $tip:literal, $icon:literal, $element:ident, $says:literal) => {
        button(
            concat!("header_footer.elements.", $id),
            $label,
            $tip,
            fluent($icon),
            act!(ra::InsertHeaderElement {
                element: HeaderElement::$element
            }),
        )
        .with(st::header_footer)
        .says($says)
    };
}

macro_rules! option {
    ($id:literal, $label:literal, $tip:literal, $option:ident, $state:ident, $says:literal) => {
        check(
            concat!("header_footer.options.", $id),
            $label,
            $tip,
            act!(ra::ToggleHeaderOption {
                option: HeaderOption::$option
            }),
        )
        .with(st::$state)
        .says($says)
    };
}

pub const HEADER_FOOTER: Tab = Tab {
    id: "header_footer",
    label: "Header & Footer",
    keytip: "JH",
    context: Some(Context::HeaderFooter),
    steps: steps::HEADER_FOOTER,
    groups: &[
        Group {
            id: "header_footer.header_footer",
            label: "Header & Footer",
            keytip: "ZH",
            icon: fluent("document_header_footer"),
            controls: &[
                dropdown(
                    "header_footer.header_footer.header",
                    "Header",
                    "H",
                    fluent("document_header_footer"),
                    |f| presets(f, false),
                )
                .with(st::header_footer)
                .says("Choose a ready-made header."),
                dropdown(
                    "header_footer.header_footer.footer",
                    "Footer",
                    "O",
                    fluent("document_header_footer"),
                    |f| presets(f, true),
                )
                .with(st::header_footer)
                .says("Choose a ready-made footer."),
            ],
            launcher: None,
            templates: &[Template(&[Large("header"), Large("footer")])],
        },
        Group {
            id: "header_footer.elements",
            label: "Header & Footer Elements",
            keytip: "ZF",
            icon: fluent("number_symbol"),
            controls: &[
                element!(
                    "page_number",
                    "Page Number",
                    "P",
                    "number_symbol",
                    Page,
                    "Put the page's number where the cursor is."
                ),
                element!(
                    "number_of_pages",
                    "Number of Pages",
                    "U",
                    "document_page_break",
                    Pages,
                    "Put the number of pages where the cursor is."
                ),
                element!(
                    "current_date",
                    "Current Date",
                    "D",
                    "calendar_clock",
                    Date,
                    "Put the date of printing where the cursor is."
                ),
                element!(
                    "current_time",
                    "Current Time",
                    "R",
                    "calendar_clock",
                    Time,
                    "Put the time of printing where the cursor is."
                ),
                element!(
                    "file_path",
                    "File Path",
                    "T",
                    "link",
                    Path,
                    "Put the workbook's folder and name where the cursor is."
                ),
                element!(
                    "file_name",
                    "File Name",
                    "N",
                    "document_text",
                    File,
                    "Put the workbook's name where the cursor is."
                ),
                element!(
                    "sheet_name",
                    "Sheet Name",
                    "S",
                    "table_simple",
                    Tab,
                    "Put the sheet's name where the cursor is."
                ),
                button(
                    "header_footer.elements.picture",
                    "Picture",
                    "I",
                    fluent("image"),
                    act!(ra::InsertHeaderPicture),
                )
                .with(st::header_footer)
                .says("Put a picture from a file in this section of the header or footer."),
                button(
                    "header_footer.elements.format_picture",
                    "Format Picture",
                    "C",
                    fluent("image_edit"),
                    act!(ra::FormatHeaderPicture),
                )
                .with(st::format_header_picture)
                .says("Change the size, crop and colors of this section's picture."),
            ],
            launcher: None,
            templates: &[
                Template(&[
                    Large("page_number"),
                    Large("number_of_pages"),
                    Large("current_date"),
                    Large("current_time"),
                    Large("file_path"),
                    Large("file_name"),
                    Large("sheet_name"),
                    Large("picture"),
                    Large("format_picture"),
                ]),
                Template(&[Stack(
                    3,
                    &[
                        Lab("page_number"),
                        Lab("number_of_pages"),
                        Lab("current_date"),
                        Lab("current_time"),
                        Lab("file_path"),
                        Lab("file_name"),
                        Lab("sheet_name"),
                        Lab("picture"),
                        Lab("format_picture"),
                    ],
                )]),
            ],
        },
        Group {
            id: "header_footer.navigation",
            label: "Navigation",
            keytip: "ZN",
            icon: fluent("arrow_up"),
            controls: &[
                button(
                    "header_footer.navigation.go_to_header",
                    "Go to Header",
                    "E",
                    fluent("arrow_up"),
                    act!(ra::GoToHeader),
                )
                .with(st::go_to_header)
                .says("Type in the page's header."),
                button(
                    "header_footer.navigation.go_to_footer",
                    "Go to Footer",
                    "G",
                    fluent("arrow_down"),
                    act!(ra::GoToFooter),
                )
                .with(st::go_to_footer)
                .says("Type in the page's footer."),
            ],
            launcher: None,
            templates: &[Template(&[Large("go_to_header"), Large("go_to_footer")])],
        },
        Group {
            id: "header_footer.options",
            label: "Options",
            keytip: "ZO",
            icon: fluent("settings"),
            controls: &[
                option!(
                    "different_first_page",
                    "Different First Page",
                    "F",
                    DifferentFirst,
                    header_different_first,
                    "Give the first page a header and footer of its own."
                ),
                option!(
                    "different_odd_even_pages",
                    "Different Odd & Even Pages",
                    "V",
                    DifferentOddEven,
                    header_different_odd_even,
                    "Give the even pages a header and footer of their own."
                ),
                option!(
                    "scale_with_document",
                    "Scale with Document",
                    "A",
                    ScaleWithDocument,
                    header_scales,
                    "Size the header and footer with the sheet's print scale."
                ),
                option!(
                    "align_with_page_margins",
                    "Align with Page Margins",
                    "L",
                    AlignWithMargins,
                    header_aligns,
                    "Line the header and footer up with the left and right margins."
                ),
            ],
            launcher: None,
            templates: &[Template(&[Stack(
                2,
                &[
                    Lab("different_first_page"),
                    Lab("different_odd_even_pages"),
                    Lab("scale_with_document"),
                    Lab("align_with_page_margins"),
                ],
            )])],
        },
    ],
};
