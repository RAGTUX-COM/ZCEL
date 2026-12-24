//! The Picture Format tab, shown while a picture is selected. Left out:
//! Adjust, Picture Styles and Crop (zcel shows pictures as their files
//! crop and colour them, and does not change that yet).

use super::*;

pub const PICTURE_FORMAT: Tab = Tab {
    id: "picture_format",
    label: "Picture Format",
    keytip: "JP",
    context: Some(Context::Picture),
    steps: steps::PICTURE_FORMAT,
    groups: &[
        alt_text!("picture_format"),
        arrange!("picture_format"),
        size!("picture_format"),
    ],
};
