//! Built-in function table.

/// Argument count bounds `(min, max)` for a known function; `None` max means
/// unlimited. Unknown names return `None` and evaluate to `#NAME?`.
pub fn arity(name: &str) -> Option<(usize, Option<usize>)> {
    Some(match name {
        "PI" | "NA" | "TODAY" | "NOW" | "TRUE" | "FALSE" => (0, Some(0)),
        "ABS" | "INT" | "SQRT" | "SIGN" | "NOT" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER"
        | "VALUE" | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISERR"
        | "ISLOGICAL" | "COUNTBLANK" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND" => {
            (1, Some(1))
        }
        "ROUND" | "TRUNC" | "LEFT" | "RIGHT" | "WEEKDAY" => (1, Some(2)),
        "MOD" | "POWER" | "ROUNDUP" | "ROUNDDOWN" | "IFERROR" | "IFNA" | "EXACT" | "REPT"
        | "TEXT" | "COUNTIF" | "EDATE" | "EOMONTH" | "DAYS" => (2, Some(2)),
        "IF" | "INDEX" | "MATCH" | "FIND" | "SEARCH" | "SUMIF" | "AVERAGEIF" => (2, Some(3)),
        "DATE" | "TIME" | "MID" | "DATEDIF" => (3, Some(3)),
        "VLOOKUP" | "HLOOKUP" | "SUBSTITUTE" => (3, Some(4)),
        "REPLACE" => (4, Some(4)),
        "XLOOKUP" => (3, Some(6)),
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "PRODUCT" | "SUMPRODUCT" | "COUNT"
        | "COUNTA" | "AND" | "OR" | "CONCAT" | "CONCATENATE" => (1, None),
        "IFS" | "COUNTIFS" => (2, None),
        "SUMIFS" | "AVERAGEIFS" | "SWITCH" | "TEXTJOIN" => (3, None),
        _ => return None,
    })
}
