//! The Picture Format tab, shown while a picture is selected. Left out:
//! every group but Accessibility and Arrange (zcel shows pictures and does not change
//! them yet).

use super::*;

pub const PICTURE_FORMAT: Tab = Tab {
    id: "picture_format",
    label: "Picture Format",
    keytip: "JP",
    context: Some(Context::Picture),
    steps: steps::PICTURE_FORMAT,
    groups: &[alt_text!("picture_format"), arrange!("picture_format")],
};
