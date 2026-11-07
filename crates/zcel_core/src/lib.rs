//! Core spreadsheet engine for zcel.
//!
//! This crate is UI-agnostic: it knows nothing about GPUI and can be tested
//! and benchmarked in isolation.

mod address;
mod book;
pub mod delimited;
mod editor;
pub mod format;
pub mod formula;
mod lines;
mod range;
mod sheet_id;
pub mod style;
mod value;

pub use address::{CellRef, Direction, MAX_COLS, MAX_ROWS, ParseCellRefError, column_name};
pub use book::{Book, LinesUndo, SheetError};
pub use editor::TextBuffer;
pub use format::NumberFormat;
pub use formula::FormulaError;
pub use lines::{Axis, LineEdit, LinesError};
pub use range::CellRange;
pub use sheet_id::SheetId;
pub use style::{Border, BorderStyle, Borders, CellStyle, Color, HAlign, Side, StylePatch, VAlign};
pub use value::{CellError, CellValue, format_general};
