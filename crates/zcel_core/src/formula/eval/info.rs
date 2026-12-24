//! CELL and INFO: what a cell is formatted, aligned and protected like,
//! and the few facts about the application Excel exposes.

use super::array::Array;
use super::{Arg, Eval, Expr, Result, Value};
use crate::style::HAlign;
use crate::{CellError, CellRange, CellRef};

/// Excel's code for a number format, as CELL("format") reports it: the
/// kind and decimal places (`F2`, `,0`, `P0`, `S2`, `G`, `D1`…`D9`), with
/// `-` when negatives are coloured and `()` when positives are bracketed.
/// Excel 16.114 reports its currency formats as thousands formats (`,0`
/// for `$#,##0_);($#,##0)`), so there is no `C` code here.
fn format_code(code: Option<&str>) -> String {
    let Some(code) = code else {
        return "G".to_owned();
    };
    let sections: Vec<&str> = code.split(';').collect();
    let positive = sections[0];
    let negative = sections.get(1).copied().unwrap_or("");
    let lower = positive.to_ascii_lowercase();
    // Text between quotes or after a backslash is a literal, not a code.
    let bare: String = strip_literals(&lower);
    let decimals = || -> usize {
        bare.find('.')
            .map(|i| bare[i + 1..].chars().take_while(|c| *c == '0').count())
            .unwrap_or(0)
    };
    let has = |c: char| bare.contains(c);
    let mut out = if bare.is_empty() || bare == "general" || bare == "@" {
        "G".to_owned()
    } else if bare.contains("am/pm") || bare.contains("a/p") {
        if has('s') { "D6" } else { "D7" }.to_owned()
    } else if has('h') || bare.contains("ss") {
        if has('y') || has('d') {
            "D4"
        } else if has('s') {
            "D8"
        } else {
            "D9"
        }
        .to_owned()
    } else if has('y') || has('d') || bare.contains("mmm") {
        if bare.contains("mmm") {
            if has('d') && has('y') {
                "D1"
            } else if has('d') {
                "D2"
            } else {
                "D3"
            }
        } else if has('y') {
            "D4"
        } else {
            "D5"
        }
        .to_owned()
    } else if has('/') {
        // Fractions report as General.
        "G".to_owned()
    } else if has('%') {
        format!("P{}", decimals())
    } else if bare.contains("e+") || bare.contains("e-") {
        format!("S{}", decimals())
    } else if bare.contains(',') {
        format!(",{}", decimals())
    } else if has('0') || has('#') || has('?') {
        format!("F{}", decimals())
    } else {
        "G".to_owned()
    };
    if negative.contains('[') && negative.contains(']') {
        out.push('-');
    }
    if positive.contains('(') && positive.contains(')') {
        out.push_str("()");
    }
    out
}

fn strip_literals(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                for ch in chars.by_ref() {
                    if ch == '"' {
                        break;
                    }
                }
            }
            '\\' | '_' | '*' => {
                chars.next();
            }
            '[' => {
                // Colours and conditions, kept for the suffix checks only.
                for ch in chars.by_ref() {
                    if ch == ']' {
                        break;
                    }
                }
            }
            c => out.push(c),
        }
    }
    out
}

impl Eval<'_> {
    /// CELL(info_type, [reference]): about the top-left cell of the
    /// reference, or the formula's own cell.
    pub(super) fn cell_info(&self, args: &[Expr]) -> Result<Value> {
        self.volatile.set(true);
        let kind = self.value(&args[0]).to_text()?.to_ascii_lowercase();
        let (sheet, at) = match args.get(1) {
            None => (self.sheet.get(), self.origin.ok_or(CellError::Value)?),
            Some(e) => match self.arg(e) {
                Arg::Range(sheet, r) => (sheet, r.start),
                Arg::Union(areas) => (areas[0].0, areas[0].1.start),
                Arg::Value(Value::Error(e)) => return Err(e),
                Arg::Value(_) => return Err(CellError::Value),
            },
        };
        let value = || -> Value { self.cells.value(sheet, at).into() };
        Ok(match kind.as_str() {
            "address" => {
                let mut text = String::new();
                if sheet != self.sheet.get()
                    && let Some(name) = self.cells.sheet_name(sheet)
                {
                    text.push_str(&super::super::quote_sheet_name(&name));
                    text.push('!');
                }
                text.push_str(&absolute(at));
                Value::Text(text)
            }
            "col" => Value::Number(f64::from(at.col) + 1.),
            "row" => Value::Number(f64::from(at.row) + 1.),
            "contents" => match value() {
                Value::Blank => Value::Number(0.),
                v => v,
            },
            "type" => Value::Text(
                match value() {
                    Value::Blank => "b",
                    Value::Text(_) => "l",
                    _ => "v",
                }
                .to_owned(),
            ),
            "format" => Value::Text(format_code(
                self.cells.number_format_code(sheet, at).as_deref(),
            )),
            // Only text typed into the cell has a prefix: a formula's
            // text has none. Justified and distributed text count as
            // left-aligned, and only Fill has the backslash.
            "prefix" => Value::Text(
                match (
                    (!self.cells.is_formula(sheet, at)).then(value),
                    self.cells.h_align(sheet, at),
                ) {
                    (Some(Value::Text(_)), HAlign::Right) => "\"",
                    (Some(Value::Text(_)), HAlign::Center | HAlign::CenterAcross) => "^",
                    (Some(Value::Text(_)), HAlign::Fill) => "\\",
                    (Some(Value::Text(_)), _) => "'",
                    _ => "",
                }
                .to_owned(),
            ),
            "protect" => Value::Number(if self.cells.is_unlocked(sheet, at) {
                0.
            } else {
                1.
            }),
            // The width in whole characters, and whether it is the default.
            "width" => {
                let (width, default) = match self.cells.col_width(sheet, at.col) {
                    Some(w) => (f64::from(w).trunc(), false),
                    None => (8., true),
                };
                Array::new(1, 2, vec![Value::Number(width), Value::Bool(default)]).into_value()
            }
            "color" => Value::Number(
                self.cells
                    .number_format_code(sheet, at)
                    .is_some_and(|c| c.split(';').nth(1).is_some_and(|n| n.contains('[')))
                    .into(),
            ),
            "parentheses" => Value::Number(
                self.cells
                    .number_format_code(sheet, at)
                    .is_some_and(|c| c.split(';').next().is_some_and(|p| p.contains('(')))
                    .into(),
            ),
            // The book has no file until it is saved; Excel gives "" then.
            "filename" => Value::Text(String::new()),
            _ => return Err(CellError::Value),
        })
    }

    /// INFO(type_text): about the application.
    pub(super) fn info(&self, args: &[Arg]) -> Result<Value> {
        self.volatile.set(true);
        let kind = self.arg_scalar(&args[0]).to_text()?.to_ascii_lowercase();
        Ok(match kind.as_str() {
            "directory" => Value::Text(String::new()),
            "numfile" => Value::Number(f64::from(self.cells.sheet_count())),
            "origin" => Value::Text("$A:$A$1".to_owned()),
            "recalc" => Value::Text(
                if self.cells.calc_automatic() {
                    "Automatic"
                } else {
                    "Manual"
                }
                .to_owned(),
            ),
            "release" => Value::Text(env!("CARGO_PKG_VERSION").to_owned()),
            "system" => Value::Text(
                if cfg!(target_os = "windows") {
                    "pcdos"
                } else {
                    "mac"
                }
                .to_owned(),
            ),
            "osversion" => Value::Text(format!(
                "{} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            )),
            _ => return Err(CellError::Value),
        })
    }
}

/// `$B$2` for a cell.
fn absolute(at: CellRef) -> String {
    let plain = CellRange::single(at).to_string();
    let letters: String = plain
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    format!("${letters}${}", at.row + 1)
}

#[cfg(test)]
mod tests {
    use super::format_code;

    /// The codes Excel's CELL("format") gives for its built-in formats.
    #[test]
    fn format_codes_follow_excels_table() {
        for (format, code) in [
            (None, "G"),
            (Some("General"), "G"),
            (Some("0"), "F0"),
            (Some("#,##0"), ",0"),
            (Some("0.00"), "F2"),
            (Some("#,##0.00"), ",2"),
            (Some("$#,##0_);($#,##0)"), ",0"),
            (Some("$#,##0_);[Red]($#,##0)"), ",0-"),
            (Some("$#,##0.00_);($#,##0.00)"), ",2"),
            (Some("$#,##0.00_);[Red]($#,##0.00)"), ",2-"),
            (Some("0%"), "P0"),
            (Some("0.00%"), "P2"),
            (Some("0.00E+00"), "S2"),
            (Some("# ?/?"), "G"),
            (Some("m/d/yy"), "D4"),
            (Some("m/d/yy h:mm"), "D4"),
            (Some("mm/dd/yy"), "D4"),
            (Some("d-mmm-yy"), "D1"),
            (Some("dd-mmm-yy"), "D1"),
            (Some("d-mmm"), "D2"),
            (Some("mmm-yy"), "D3"),
            (Some("mm/dd"), "D5"),
            (Some("h:mm AM/PM"), "D7"),
            (Some("h:mm:ss AM/PM"), "D6"),
            (Some("h:mm:ss"), "D8"),
            (Some("h:mm"), "D9"),
            (Some("@"), "G"),
            (Some("#,##0.00;(#,##0.00)"), ",2"),
            (Some("(#,##0.00);[Red](#,##0.00)"), ",2-()"),
        ] {
            assert_eq!(format_code(format), code, "{format:?}");
        }
    }
}
