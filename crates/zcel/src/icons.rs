//! The icons of the ribbon, compiled into the program: Fluent UI System
//! Icons (`assets/icons/fluent/`, MIT, unmodified; see `SOURCE` and
//! `LICENSE` there) and the icons zcel composes or draws itself
//! (`assets/icons/zcel/`). [`Assets`] serves them to GPUI, whose `svg()`
//! element paints a file as a mask in the element's text colour, so one
//! set of files serves every theme. [`file()`] finds the file to draw for
//! an icon's name at a size.

use std::borrow::Cow;

use gpui::{AssetSource, SharedString};

/// The asset source of the app: the embedded icon files, by path
/// (`icons/fluent/ic_fluent_text_bold_16_regular.svg`).
pub struct Assets;

/// Every file under `assets/icons/`, sorted by path. Written by
/// `tools/icons/table.sh`; a test holds it to the folder.
static FILES: &[(&str, &[u8])] = &[
    // table: begin
    (
        "icons/fluent/ic_fluent_accessibility_checkmark_20_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_accessibility_checkmark_20_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_accessibility_checkmark_32_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_accessibility_checkmark_32_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_add_12_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_add_12_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_add_square_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_add_square_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_add_subtract_circle_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_add_subtract_circle_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_add_subtract_circle_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_add_subtract_circle_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_bottom_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_bottom_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_bottom_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_bottom_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_center_vertical_16_filled.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_align_center_vertical_16_filled.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_align_center_vertical_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_align_center_vertical_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_align_left_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_left_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_left_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_left_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_top_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_top_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_align_top_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_align_top_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_down_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_down_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_down_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_down_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_export_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_export_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_export_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_export_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_move_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_move_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_move_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_move_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_redo_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_redo_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_reset_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_reset_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_reset_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_reset_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_rotate_clockwise_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_arrow_rotate_clockwise_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_arrow_rotate_clockwise_32_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_arrow_rotate_clockwise_32_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_arrow_sort_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_sort_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_sort_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_sort_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_swap_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_swap_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_swap_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_swap_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_sync_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_sync_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_sync_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_sync_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_undo_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_undo_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_up_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_up_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_arrow_up_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_arrow_up_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_autosum_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_autosum_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_autosum_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_autosum_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_open_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_open_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_open_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_open_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_search_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_search_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_book_search_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_book_search_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_border_bottom_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_border_bottom_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_calculator_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_calculator_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_calculator_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_calculator_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_calculator_arrow_clockwise_20_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_calculator_arrow_clockwise_20_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_calendar_clock_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_calendar_clock_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_calendar_clock_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_calendar_clock_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chart_multiple_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chart_multiple_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chart_multiple_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chart_multiple_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_checkbox_checked_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_checkbox_checked_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_checkbox_checked_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_checkbox_checked_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_checkmark_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_checkmark_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chevron_down_12_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chevron_down_12_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chevron_down_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chevron_down_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chevron_left_12_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chevron_left_12_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chevron_right_12_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chevron_right_12_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_chevron_up_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_chevron_up_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_clipboard_paste_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_clipboard_paste_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_clipboard_paste_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_clipboard_paste_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_fill_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_fill_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_fill_accent_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_fill_accent_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_line_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_line_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_color_line_accent_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_color_line_accent_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comma_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comma_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_add_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_add_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_arrow_left_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_arrow_left_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_arrow_left_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_arrow_left_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_arrow_right_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_arrow_right_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_arrow_right_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_arrow_right_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_dismiss_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_dismiss_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_dismiss_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_dismiss_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_multiple_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_multiple_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_multiple_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_multiple_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_multiple_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_multiple_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_comment_multiple_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_comment_multiple_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_copy_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_copy_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_crop_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_crop_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_crop_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_crop_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_cut_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_cut_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_bar_vertical_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_bar_vertical_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_bar_vertical_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_bar_vertical_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_bar_vertical_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_bar_vertical_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_bar_vertical_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_bar_vertical_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_histogram_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_histogram_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_histogram_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_histogram_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_line_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_line_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_line_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_line_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_line_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_line_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_line_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_line_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_pie_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_pie_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_pie_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_pie_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_scatter_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_scatter_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_treemap_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_treemap_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_trending_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_trending_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_trending_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_trending_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_data_waterfall_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_data_waterfall_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_database_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_database_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_database_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_database_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_database_arrow_right_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_database_arrow_right_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_database_arrow_right_32_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_database_arrow_right_32_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_database_link_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_database_link_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_database_link_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_database_link_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_decimal_arrow_left_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_decimal_arrow_left_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_decimal_arrow_right_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_decimal_arrow_right_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_dismiss_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_dismiss_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_add_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_add_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_header_footer_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_document_header_footer_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_document_header_footer_32_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_document_header_footer_32_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_document_margins_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_margins_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_margins_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_margins_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_one_page_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_one_page_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_one_page_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_one_page_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_one_page_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_one_page_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_one_page_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_one_page_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_page_break_20_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_page_break_20_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_page_break_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_page_break_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_page_break_24_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_page_break_24_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_page_break_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_page_break_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_settings_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_settings_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_settings_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_settings_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_text_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_text_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_document_text_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_document_text_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_eraser_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_eraser_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_eraser_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_eraser_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_error_circle_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_error_circle_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_error_circle_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_error_circle_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_eye_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_eye_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_eye_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_eye_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_eye_off_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_eye_off_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_add_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_add_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_dismiss_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_dismiss_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_filter_sync_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_filter_sync_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_flash_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_flash_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_flash_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_flash_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_flowchart_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_flowchart_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_flowchart_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_flowchart_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_font_decrease_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_font_decrease_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_font_increase_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_font_increase_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_glasses_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_glasses_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_glasses_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_glasses_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_grid_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_grid_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_grid_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_grid_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_group_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_group_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_group_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_group_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_group_dismiss_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_group_dismiss_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_group_list_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_group_list_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_alt_text_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_alt_text_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_alt_text_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_alt_text_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_alt_text_24_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_alt_text_24_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_alt_text_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_alt_text_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_arrow_counterclockwise_20_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_image_arrow_counterclockwise_20_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_image_arrow_forward_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_arrow_forward_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_border_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_border_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_edit_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_edit_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_edit_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_edit_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_edit_24_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_edit_24_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_edit_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_edit_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_shadow_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_shadow_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_sparkle_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_sparkle_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_image_sparkle_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_image_sparkle_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_layer_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_layer_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_layout_column_two_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_layout_column_two_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_layout_column_two_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_layout_column_two_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_layout_row_two_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_layout_row_two_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_layout_row_two_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_layout_row_two_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_link_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_link_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_link_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_link_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_link_dismiss_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_link_dismiss_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_link_multiple_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_link_multiple_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_list_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_list_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_list_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_list_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_lock_closed_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_lock_closed_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_math_formula_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_math_formula_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_math_formula_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_math_formula_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_math_symbols_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_math_symbols_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_math_symbols_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_math_symbols_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_money_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_money_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_money_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_money_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_note_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_note_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_note_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_note_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_number_symbol_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_number_symbol_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_orientation_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_orientation_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_orientation_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_orientation_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_page_fit_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_page_fit_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_paint_brush_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_paint_brush_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_paint_brush_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_paint_brush_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_paint_brush_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_paint_brush_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_left_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_left_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_left_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_left_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_left_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_left_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_left_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_left_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_right_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_right_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_right_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_right_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_right_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_right_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_panel_right_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_panel_right_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_resize_image_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_resize_image_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_save_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_save_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_search_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_search_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_search_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_search_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_select_all_on_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_select_all_on_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_select_all_on_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_select_all_on_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_settings_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_settings_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_shapes_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_shapes_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_shapes_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_shapes_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_signature_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_signature_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_signature_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_signature_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_split_horizontal_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_split_horizontal_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_split_horizontal_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_split_horizontal_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_split_vertical_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_split_vertical_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_split_vertical_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_split_vertical_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_subtract_12_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_subtract_12_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_subtract_square_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_subtract_square_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cell_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cell_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cell_add_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cell_add_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cell_cross_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cell_cross_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cell_cross_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cell_cross_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cells_merge_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cells_merge_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_cells_merge_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_cells_merge_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_dismiss_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_dismiss_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_dismiss_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_dismiss_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_edit_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_edit_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_freeze_column_and_row_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_table_freeze_column_and_row_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_table_freeze_column_and_row_28_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_table_freeze_column_and_row_28_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_table_freeze_row_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_freeze_row_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_freeze_row_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_freeze_row_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_lightning_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_lightning_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_lightning_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_lightning_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_resize_column_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_resize_column_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_settings_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_settings_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_settings_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_settings_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_settings_28_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_settings_28_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_table_simple_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_table_simple_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_tag_add_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_tag_add_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_tag_multiple_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_tag_multiple_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_tag_multiple_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_tag_multiple_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_center_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_center_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_center_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_center_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_left_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_left_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_left_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_left_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_left_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_left_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_right_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_right_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_align_right_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_align_right_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_bold_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_bold_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_bold_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_bold_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_color_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_color_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_color_accent_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_color_accent_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_direction_rotate_315_right_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_direction_rotate_315_right_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_effects_20_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_effects_20_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_effects_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_effects_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_font_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_font_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_font_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_font_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_grammar_checkmark_20_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_grammar_checkmark_20_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_grammar_checkmark_24_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_grammar_checkmark_24_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_indent_decrease_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_indent_decrease_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_indent_increase_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_indent_increase_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_italic_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_italic_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_italic_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_italic_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_percent_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_percent_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_sort_ascending_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_sort_ascending_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_sort_descending_16_regular.svg",
        include_bytes!(
            "../../../assets/icons/fluent/ic_fluent_text_sort_descending_16_regular.svg"
        ),
    ),
    (
        "icons/fluent/ic_fluent_text_underline_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_underline_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_wrap_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_wrap_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_text_wrap_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_text_wrap_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_textbox_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_textbox_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_textbox_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_textbox_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_textbox_32_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_textbox_32_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_textbox_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_textbox_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_window_multiple_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_window_multiple_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_window_multiple_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_window_multiple_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_window_new_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_window_new_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_window_new_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_window_new_32_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_fit_16_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_fit_16_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_fit_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_fit_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_fit_24_filled.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_fit_24_filled.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_fit_24_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_fit_24_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_in_16_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_in_16_regular.svg"),
    ),
    (
        "icons/fluent/ic_fluent_zoom_in_32_regular.svg",
        include_bytes!("../../../assets/icons/fluent/ic_fluent_zoom_in_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_allow_edit_ranges_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_allow_edit_ranges_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_allow_edit_ranges_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_allow_edit_ranges_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_calculate_sheet_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_calculate_sheet_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_change_chart_type_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_change_chart_type_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_change_chart_type_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_change_chart_type_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_chart_element_add_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_chart_element_add_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_chart_element_add_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_chart_element_add_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_check_performance_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_check_performance_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_check_performance_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_check_performance_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_conditional_formatting_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_conditional_formatting_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_conditional_formatting_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_conditional_formatting_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_custom_views_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_custom_views_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_custom_views_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_custom_views_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_data_validation_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_data_validation_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_data_validation_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_data_validation_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_focus_cell_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_focus_cell_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_fx_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_fx_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_launcher_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_launcher_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_corrections_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_corrections_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_corrections_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_corrections_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_in_cell_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_in_cell_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_in_cell_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_in_cell_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_transparency_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_transparency_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_picture_transparency_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_picture_transparency_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_blank_rows_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_blank_rows_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_blank_rows_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_blank_rows_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_field_settings_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_field_settings_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_grand_totals_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_grand_totals_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_grand_totals_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_grand_totals_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_report_layout_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_report_layout_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_report_layout_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_report_layout_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_subtotals_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_subtotals_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_subtotals_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_subtotals_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_table_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_table_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_pivot_table_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_pivot_table_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_print_area_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_print_area_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_print_area_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_print_area_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_print_titles_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_print_titles_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_print_titles_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_print_titles_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_protect_sheet_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_protect_sheet_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_protect_sheet_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_protect_sheet_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_protect_workbook_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_protect_workbook_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_protect_workbook_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_protect_workbook_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_remove_arrows_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_remove_arrows_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_select_data_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_select_data_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_select_data_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_select_data_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_slicer_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_slicer_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_slicer_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_slicer_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_axis_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_axis_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_axis_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_axis_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_column_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_column_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_column_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_column_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_edit_data_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_edit_data_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_edit_data_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_edit_data_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_line_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_line_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_line_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_line_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_win_loss_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_win_loss_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_sparkline_win_loss_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_sparkline_win_loss_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_trace_dependents_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_trace_dependents_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_trace_precedents_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_trace_precedents_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_what_if_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_what_if_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_what_if_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_what_if_32_regular.svg"),
    ),
    (
        "icons/zcel/zcel_zoom_100_16_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_zoom_100_16_regular.svg"),
    ),
    (
        "icons/zcel/zcel_zoom_100_32_regular.svg",
        include_bytes!("../../../assets/icons/zcel/zcel_zoom_100_32_regular.svg"),
    ),
    // table: end
];

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(FILES
            .binary_search_by_key(&path, |(p, _)| p)
            .ok()
            .map(|i| Cow::Borrowed(FILES[i].1)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(FILES
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| (*p).into())
            .collect())
    }
}

/// Whose an icon is, which says where its files are and how they are
/// named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Set {
    /// Fluent UI System Icons: `icons/fluent/ic_fluent_<name>_<size>_<variant>.svg`.
    Fluent,
    /// zcel's own: `icons/zcel/zcel_<name>_<size>_<variant>.svg`.
    Zcel,
}

impl Set {
    fn prefix(self) -> &'static str {
        match self {
            Self::Fluent => "icons/fluent/ic_fluent_",
            Self::Zcel => "icons/zcel/zcel_",
        }
    }
}

/// The size and whether it is the filled variant, for a file of the icon
/// `name` of `set`: `path` less the set's prefix must be `name`, a size
/// and a variant.
fn parse(set: Set, name: &str, path: &str) -> Option<(u32, bool)> {
    let rest = path
        .strip_prefix(set.prefix())?
        .strip_prefix(name)?
        .strip_prefix('_')?
        .strip_suffix(".svg")?;
    let (size, variant) = rest.split_once('_')?;
    let filled = match variant {
        "regular" => false,
        "filled" => true,
        _ => return None,
    };
    Some((size.parse().ok()?, filled))
}

/// The path of the file to draw the icon `name` of `set` from in a box
/// `size` pixels wide: the file of that size, else of the nearest size
/// there is (the larger of two as near), since not every icon comes in
/// every size. `filled` asks for the filled variant, which a toggle shows
/// while it is on; the other variant is given where the size chosen has
/// only one (a colour bar comes filled alone). `None` when no file has
/// the name.
pub fn file(set: Set, name: &str, size: u32, filled: bool) -> Option<&'static str> {
    let start = FILES.partition_point(|(p, _)| *p < set.prefix());
    let of_icon = || {
        FILES[start..]
            .iter()
            .take_while(|(p, _)| p.starts_with(set.prefix()))
            .filter_map(|(p, _)| parse(set, name, p).map(|(s, f)| (*p, s, f)))
    };
    let nearest = of_icon()
        .map(|(_, s, _)| s)
        .min_by_key(|s| (s.abs_diff(size), std::cmp::Reverse(*s)))?;
    of_icon()
        .filter(|(_, s, _)| *s == nearest)
        .max_by_key(|(_, _, f)| *f == filled)
        .map(|(p, _, _)| p)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use gpui::{TestAppContext, prelude::*, px, svg};

    use super::*;

    /// The paths of the SVG files under `assets/icons/`, as the table
    /// names them.
    fn on_disk() -> BTreeSet<String> {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let mut found = BTreeSet::new();
        for set in ["fluent", "zcel"] {
            for entry in std::fs::read_dir(assets.join("icons").join(set)).unwrap() {
                let name = entry.unwrap().file_name().into_string().unwrap();
                if name.ends_with(".svg") {
                    found.insert(format!("icons/{set}/{name}"));
                }
            }
        }
        found
    }

    #[test]
    fn the_table_lists_the_files_of_the_folder_sorted() {
        let table: Vec<&str> = FILES.iter().map(|(p, _)| *p).collect();
        assert!(
            table.windows(2).all(|w| w[0] < w[1]),
            "the table is sorted, which the lookup relies on; run tools/icons/table.sh"
        );
        let table: BTreeSet<String> = table.into_iter().map(str::to_owned).collect();
        assert_eq!(
            table,
            on_disk(),
            "the table and assets/icons/ differ; run tools/icons/table.sh"
        );
        assert!(table.len() > 200);
    }

    /// The values of `attribute` in `svg`.
    fn values<'a>(svg: &'a str, attribute: &str) -> Vec<&'a str> {
        let pattern = format!(" {attribute}=\"");
        svg.match_indices(&pattern)
            .map(|(i, _)| {
                let rest = &svg[i + pattern.len()..];
                &rest[..rest.find('"').unwrap()]
            })
            .collect()
    }

    #[test]
    fn every_file_loads_as_a_square_svg_of_one_colour() {
        for (path, _) in FILES {
            let bytes = Assets.load(path).unwrap().unwrap();
            let svg = std::str::from_utf8(&bytes).unwrap();
            assert!(svg.starts_with("<svg "), "{path} is an svg element");
            let size = parse_size(path);
            assert_eq!(
                values(svg, "viewBox"),
                [format!("0 0 {size} {size}")],
                "{path} has a square view box of its size"
            );
            // GPUI draws the file's alpha in the theme's colour, so a
            // second colour would be lost: there must be none.
            let paints: Vec<&str> = values(svg, "fill")
                .into_iter()
                .chain(values(svg, "stroke"))
                .filter(|v| *v != "none")
                .collect();
            assert!(!paints.is_empty(), "{path} paints something");
            assert!(
                paints.iter().all(|v| *v == "#212121"),
                "{path} has a colour other than #212121: {paints:?}"
            );
            assert!(!svg.contains("style="), "{path} sets no colour by a style");
        }
        assert_eq!(Assets.load("icons/fluent/none.svg").unwrap(), None);
    }

    /// The size in a file's name.
    fn parse_size(path: &str) -> u32 {
        let stem = path.strip_suffix(".svg").unwrap();
        let mut parts = stem.rsplit('_');
        let _variant = parts.next().unwrap();
        parts.next().unwrap().parse().unwrap()
    }

    #[test]
    fn list_gives_the_files_under_a_folder() {
        let fluent = Assets.list("icons/fluent/").unwrap();
        let zcel = Assets.list("icons/zcel/").unwrap();
        assert_eq!(fluent.len() + zcel.len(), FILES.len());
        assert!(fluent.iter().all(|p| p.starts_with("icons/fluent/")));
        assert!(zcel.iter().any(|p| p.contains("zcel_launcher_16")));
    }

    #[test]
    fn an_icon_is_found_at_its_size_or_the_nearest_and_filled_when_there_is_one() {
        let fluent = |name, size, filled| file(Set::Fluent, name, size, filled);
        assert_eq!(
            fluent("text_bold", 16, false),
            Some("icons/fluent/ic_fluent_text_bold_16_regular.svg")
        );
        assert_eq!(
            fluent("text_bold", 16, true),
            Some("icons/fluent/ic_fluent_text_bold_16_filled.svg")
        );
        // No filled file: the regular one.
        assert_eq!(
            fluent("cut", 16, true),
            Some("icons/fluent/ic_fluent_cut_16_regular.svg")
        );
        // `table` is not `table_settings`, and each has its own sizes.
        assert_eq!(
            fluent("table", 32, false),
            Some("icons/fluent/ic_fluent_table_32_regular.svg")
        );
        assert_eq!(
            fluent("table_settings", 32, false),
            Some("icons/fluent/ic_fluent_table_settings_28_regular.svg")
        );
        // 24 drawn at 32, 20 drawn at 16.
        assert_eq!(
            fluent("calculator", 32, false),
            Some("icons/fluent/ic_fluent_calculator_24_regular.svg")
        );
        assert_eq!(
            fluent("border_bottom", 16, false),
            Some("icons/fluent/ic_fluent_border_bottom_20_regular.svg")
        );
        assert_eq!(fluent("no_such_icon", 16, false), None);
        assert_eq!(
            file(Set::Zcel, "launcher", 16, false),
            Some("icons/zcel/zcel_launcher_16_regular.svg")
        );
        assert_eq!(
            file(Set::Zcel, "fx", 32, false),
            Some("icons/zcel/zcel_fx_16_regular.svg")
        );
        assert_eq!(file(Set::Zcel, "text_bold", 16, false), None);
    }

    #[test]
    fn gpui_draws_every_file() {
        // The renderer GPUI paints `svg()` elements with, over these
        // assets: each file must parse and leave pixels.
        let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(Assets));
        for (path, bytes) in FILES {
            let image = renderer
                .render_single_frame(bytes, 1.)
                .unwrap_or_else(|e| panic!("{path} does not draw: {e}"));
            let pixels = image.as_bytes(0).unwrap();
            assert!(
                pixels.iter().skip(3).step_by(4).any(|alpha| *alpha > 0),
                "{path} draws nothing"
            );
        }
    }

    /// A view that draws one icon.
    struct OneIcon;

    impl Render for OneIcon {
        fn render(
            &mut self,
            _: &mut gpui::Window,
            _: &mut gpui::Context<Self>,
        ) -> impl IntoElement {
            svg()
                .path("icons/fluent/ic_fluent_text_bold_16_regular.svg")
                .size(px(16.))
                .text_color(gpui::black())
        }
    }

    #[gpui::test]
    fn a_window_lays_out_an_icon(cx: &mut TestAppContext) {
        // A test app has no asset source (GPUI gives it `()`), so the
        // element is laid out and painted here without its pixels; the
        // pixels are `gpui_draws_every_file`'s, and `main` registers
        // `Assets` for the real app.
        let (_, vcx) = cx.add_window_view(|_, _| OneIcon);
        vcx.run_until_parked();
    }
}
