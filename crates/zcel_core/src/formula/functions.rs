//! Built-in function table.

pub(super) use super::eval::lifts;

/// Argument count bounds `(min, max)` for a known function; `None` max means
/// unlimited. Unknown names return `None` and evaluate to `#NAME?`.
pub fn arity(name: &str) -> Option<(usize, Option<usize>)> {
    Some(match name {
        "PI" | "NA" | "TODAY" | "NOW" | "TRUE" | "FALSE" | "RAND" => (0, Some(0)),
        "ROW" | "COLUMN" => (0, Some(1)),
        "ABS" | "INT" | "SQRT" | "SIGN" | "NOT" | "LEN" | "UPPER" | "LOWER" | "TRIM" | "PROPER"
        | "VALUE" | "ISBLANK" | "ISNUMBER" | "ISTEXT" | "ISERROR" | "ISNA" | "ISERR"
        | "ISLOGICAL" | "COUNTBLANK" | "YEAR" | "MONTH" | "DAY" | "HOUR" | "MINUTE" | "SECOND"
        | "ROWS" | "COLUMNS" | "EVEN" | "ODD" | "LOG10" | "LN" | "EXP" | "FACT" | "CHAR"
        | "CODE" | "UNICHAR" | "UNICODE" | "CLEAN" | "T" | "N" | "ISEVEN" | "ISODD" | "ISREF"
        | "ISFORMULA" | "TYPE" | "ERROR.TYPE" | "ISOWEEKNUM" | "DATEVALUE" | "TIMEVALUE" => {
            (1, Some(1))
        }
        "ROUND" | "TRUNC" | "LEFT" | "RIGHT" | "WEEKDAY" | "LOG" | "DOLLAR" | "WEEKNUM"
        | "INDIRECT" | "FLOOR.PRECISE" | "CEILING.PRECISE" => (1, Some(2)),
        "CEILING.MATH" | "FLOOR.MATH" | "FIXED" | "NUMBERVALUE" => (1, Some(3)),
        "MOD" | "POWER" | "ROUNDUP" | "ROUNDDOWN" | "IFERROR" | "IFNA" | "EXACT" | "REPT"
        | "TEXT" | "COUNTIF" | "EDATE" | "EOMONTH" | "DAYS" | "CEILING" | "FLOOR" | "MROUND"
        | "QUOTIENT" | "RANDBETWEEN" | "LARGE" | "SMALL" | "PERCENTILE" | "PERCENTILE.INC"
        | "PERCENTILE.EXC" | "QUARTILE" | "QUARTILE.INC" | "QUARTILE.EXC" => (2, Some(2)),
        "IF" | "MATCH" | "FIND" | "SEARCH" | "SUMIF" | "AVERAGEIF" | "LOOKUP" | "RANK"
        | "RANK.EQ" | "RANK.AVG" | "NETWORKDAYS" | "WORKDAY" | "YEARFRAC" => (2, Some(3)),
        "INDEX" => (2, Some(4)),
        "IRR" | "HYPERLINK" => (1, Some(2)),
        "TRANSPOSE" | "ANCHORARRAY" | "SINGLE" | "AREAS" => (1, Some(1)),
        "UNIQUE" => (1, Some(3)),
        "FILTER" => (2, Some(3)),
        "SORT" | "SEQUENCE" => (1, Some(4)),
        "SORTBY" => (2, None),
        "RANDARRAY" => (0, Some(5)),
        "XIRR" => (2, Some(3)),
        "DATE" | "TIME" | "MID" | "DATEDIF" | "SLN" | "XNPV" => (3, Some(3)),
        "VLOOKUP" | "HLOOKUP" | "SUBSTITUTE" => (3, Some(4)),
        "PMT" | "PV" | "FV" => (3, Some(5)),
        "NPER" => (3, Some(5)),
        "RATE" => (3, Some(6)),
        "OFFSET" => (3, Some(5)),
        "REPLACE" => (4, Some(4)),
        "IPMT" | "PPMT" => (4, Some(6)),
        "DB" | "DDB" => (4, Some(5)),
        "ADDRESS" => (2, Some(5)),
        "XLOOKUP" => (3, Some(6)),
        "SUM" | "AVERAGE" | "MIN" | "MAX" | "MEDIAN" | "PRODUCT" | "SUMPRODUCT" | "COUNT"
        | "COUNTA" | "AND" | "OR" | "XOR" | "CONCAT" | "CONCATENATE" | "STDEV" | "STDEV.S"
        | "STDEV.P" | "STDEVP" | "VAR" | "VAR.S" | "VAR.P" | "VARP" | "MODE" | "MODE.SNGL"
        | "SUMSQ" | "AVERAGEA" | "MAXA" | "MINA" | "GCD" | "LCM" => (1, None),
        "IFS" | "COUNTIFS" | "CHOOSE" | "NPV" => (2, None),
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" | "SWITCH" | "TEXTJOIN" => (3, None),
        _ => return None,
    })
}
