//! Built-in function table.

/// Argument count bounds `(min, max)` for a known function; `None` max means
/// unlimited. Unknown names return `None` and evaluate to `#NAME?`.
pub fn arity(name: &str) -> Option<(usize, Option<usize>)> {
    Some(match name {
        "PI" | "NA" | "TODAY" | "NOW" => (0, Some(0)),
        "ABS" | "INT" | "SQRT" | "NOT" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "ISBLANK"
        | "ISNUMBER" | "ISTEXT" | "ISERROR" | "YEAR" | "MONTH" | "DAY" => (1, Some(1)),
        "DATE" => (3, Some(3)),
        "MOD" | "POWER" | "IFERROR" => (2, Some(2)),
        "ROUND" => (1, Some(2)),
        "IF" => (2, Some(3)),
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "COUNT" | "COUNTA" | "AND" | "OR" | "CONCAT"
        | "CONCATENATE" => (1, None),
        _ => return None,
    })
}
