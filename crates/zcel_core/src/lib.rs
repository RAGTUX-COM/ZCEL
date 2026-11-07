//! Core spreadsheet engine for zcel.
//!
//! This crate is UI-agnostic: it knows nothing about GPUI and can be tested
//! and benchmarked in isolation.

mod address;
mod sheet;

pub use address::{CellRef, ParseCellRefError, column_name};
pub use sheet::{CellValue, Sheet};
