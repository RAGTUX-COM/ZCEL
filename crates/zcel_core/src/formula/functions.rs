//! Built-in function table.

pub(super) use super::eval::lifts;

/// Whether `name` (upper-cased) is a built-in function. Any other name
/// called like one, `Fct(5)`, calls the LAMBDA a defined name or a LET or
/// LAMBDA parameter holds.
pub fn is_function(name: &str) -> bool {
    arity(name).is_some() || super::editing::is_function_name(name)
}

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
        | "ISFORMULA" | "TYPE" | "ERROR.TYPE" | "ISOWEEKNUM" | "DATEVALUE" | "TIMEVALUE"
        | "SIN" | "COS" | "TAN" | "ASIN" | "ACOS" | "ATAN" | "SINH" | "COSH" | "TANH" | "ASINH"
        | "ACOSH" | "ATANH" | "ACOT" | "COT" | "CSC" | "SEC" | "ACOTH" | "COTH" | "CSCH"
        | "SECH" | "DEGREES" | "RADIANS" | "SQRTPI" | "ISNONTEXT" | "FORMULATEXT" => (1, Some(1)),
        "ATAN2" | "FREQUENCY" | "ECMA.CEILING" => (2, Some(2)),
        "FACTDOUBLE" | "ENCODEURL" => (1, Some(1)),
        "ISO.CEILING" => (1, Some(2)),
        "MULTINOMIAL" => (1, None),
        "AMORDEGRC" | "AMORLINC" => (6, Some(7)),
        "ASC" | "DBCS" | "LENB" | "PHONETIC" => (1, Some(1)),
        "BAHTTEXT" | "THAIDAYOFWEEK" | "THAIDIGIT" | "THAIMONTHOFYEAR" | "THAINUMSOUND"
        | "THAINUMSTRING" | "THAISTRINGLENGTH" | "THAIYEAR" | "ISTHAIDIGIT" | "ROUNDBAHTDOWN"
        | "ROUNDBAHTUP" => (1, Some(1)),
        "USDOLLAR" => (1, Some(2)),
        "FILTERXML" => (2, Some(2)),
        "GETPIVOTDATA" => (2, None),
        "LEFTB" | "RIGHTB" => (1, Some(2)),
        "MIDB" => (3, Some(3)),
        "FINDB" | "SEARCHB" => (2, Some(3)),
        "REPLACEB" => (4, Some(4)),
        "BESSELI" | "BESSELJ" | "BESSELK" | "BESSELY" => (2, Some(2)),
        "TEXTSPLIT" => (2, Some(6)),
        "VSTACK" | "HSTACK" => (1, None),
        "TAKE" | "DROP" => (2, Some(3)),
        "CHOOSEROWS" | "CHOOSECOLS" => (2, None),
        "EXPAND" => (2, Some(4)),
        "TOCOL" | "TOROW" | "TRIMRANGE" => (1, Some(3)),
        "WRAPROWS" | "WRAPCOLS" => (2, Some(3)),
        "LET" => (3, None),
        "LAMBDA" => (1, None),
        "MAP" => (2, None),
        "REDUCE" | "SCAN" | "MAKEARRAY" => (3, Some(3)),
        "BYROW" | "BYCOL" => (2, Some(2)),
        "GROUPBY" => (3, Some(8)),
        "PIVOTBY" => (4, Some(11)),
        "PERCENTOF" => (2, Some(2)),
        "ISOMITTED" => (1, Some(1)),
        "REGEXTEST" => (2, Some(3)),
        "REGEXEXTRACT" => (2, Some(4)),
        "REGEXREPLACE" => (3, Some(5)),
        "CELL" => (1, Some(2)),
        "INFO" => (1, Some(1)),
        "SUBTOTAL" => (2, None),
        "AGGREGATE" => (3, None),
        "MMULT" | "COMBIN" | "COMBINA" | "PERMUT" | "PERMUTATIONA" | "DECIMAL" | "SUMX2MY2"
        | "SUMX2PY2" | "SUMXMY2" | "CORREL" | "PEARSON" | "RSQ" | "COVARIANCE.S"
        | "COVARIANCE.P" | "COVAR" | "SLOPE" | "INTERCEPT" | "STEYX" => (2, Some(2)),
        "MDETERM" | "MINVERSE" | "MUNIT" | "ARABIC" => (1, Some(1)),
        "ROMAN" => (1, Some(2)),
        "BASE" => (2, Some(3)),
        "SERIESSUM" => (4, Some(4)),
        "FORECAST" | "FORECAST.LINEAR" => (3, Some(3)),
        "FORECAST.ETS" | "FORECAST.ETS.STAT" => (3, Some(6)),
        "FORECAST.ETS.CONFINT" => (3, Some(7)),
        "FORECAST.ETS.SEASONALITY" => (2, Some(4)),
        "TREND" | "GROWTH" | "LINEST" | "LOGEST" => (1, Some(4)),
        "DSUM" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX" | "DMIN" | "DPRODUCT"
        | "DSTDEV" | "DSTDEVP" | "DVAR" | "DVARP" => (3, Some(3)),
        "DEC2BIN" | "DEC2OCT" | "DEC2HEX" | "BIN2OCT" | "BIN2HEX" | "OCT2BIN" | "OCT2HEX"
        | "HEX2BIN" | "HEX2OCT" | "GESTEP" | "DELTA" | "ERF" => (1, Some(2)),
        "BIN2DEC" | "OCT2DEC" | "HEX2DEC" | "ERFC" | "ERF.PRECISE" | "ERFC.PRECISE" | "IMABS"
        | "IMAGINARY" | "IMREAL" | "IMARGUMENT" | "IMCONJUGATE" | "IMSQRT" | "IMEXP" | "IMLN"
        | "IMLOG10" | "IMLOG2" | "IMSIN" | "IMCOS" | "IMTAN" | "IMSINH" | "IMCOSH" | "IMSEC"
        | "IMCSC" | "IMCOT" | "IMSECH" | "IMCSCH" => (1, Some(1)),
        "BITAND" | "BITOR" | "BITXOR" | "BITLSHIFT" | "BITRSHIFT" | "IMSUB" | "IMDIV"
        | "IMPOWER" | "EFFECT" | "NOMINAL" | "FVSCHEDULE" | "DOLLARDE" | "DOLLARFR" => (2, Some(2)),
        "CONVERT" | "MIRR" | "PDURATION" | "RRI" | "TBILLEQ" | "TBILLPRICE" | "TBILLYIELD" => {
            (3, Some(3))
        }
        "COMPLEX" => (2, Some(3)),
        "IMSUM" | "IMPRODUCT" => (1, None),
        "CUMIPMT" | "CUMPRINC" => (6, Some(6)),
        "SYD" => (4, Some(4)),
        "VDB" => (5, Some(7)),
        "ISPMT" => (4, Some(4)),
        "PRICE" | "YIELD" => (6, Some(7)),
        "ODDFPRICE" | "ODDFYIELD" => (8, Some(9)),
        "ODDLPRICE" | "ODDLYIELD" => (7, Some(8)),
        "DURATION" | "MDURATION" => (5, Some(6)),
        "ACCRINT" => (6, Some(8)),
        "ACCRINTM" => (4, Some(5)),
        "COUPDAYBS" | "COUPDAYS" | "COUPDAYSNC" | "COUPNCD" | "COUPNUM" | "COUPPCD" => (3, Some(4)),
        "PRICEDISC" | "YIELDDISC" | "DISC" | "INTRATE" | "RECEIVED" => (4, Some(5)),
        "PRICEMAT" | "YIELDMAT" => (5, Some(6)),
        "NORM.DIST" | "NORMDIST" | "F.DIST" | "BINOM.DIST" | "BINOMDIST" | "NEGBINOM.DIST"
        | "GAMMA.DIST" | "GAMMADIST" | "WEIBULL.DIST" | "WEIBULL" | "T.TEST" | "TTEST" => {
            (4, Some(4))
        }
        "NORM.S.DIST" | "T.DIST.2T" | "T.DIST.RT" | "T.INV" | "T.INV.2T" | "TINV"
        | "CHISQ.DIST.RT" | "CHIDIST" | "CHISQ.INV" | "CHISQ.INV.RT" | "CHIINV" | "CHISQ.TEST"
        | "CHITEST" | "F.TEST" | "FTEST" | "EXPON.DIST" | "EXPONDIST" | "POISSON.DIST"
        | "POISSON" => (2, Some(3)),
        "NORMSDIST" | "PHI" | "GAUSS" | "NORM.S.INV" | "NORMSINV" | "GAMMA" | "GAMMALN"
        | "GAMMALN.PRECISE" | "FISHER" | "FISHERINV" => (1, Some(1)),
        "NORM.INV" | "NORMINV" | "STANDARDIZE" | "T.DIST" | "TDIST" | "CHISQ.DIST"
        | "F.DIST.RT" | "FDIST" | "F.INV" | "F.INV.RT" | "FINV" | "NEGBINOMDIST" | "GAMMA.INV"
        | "GAMMAINV" | "LOGNORM.INV" | "LOGINV" | "LOGNORMDIST" | "CONFIDENCE.NORM"
        | "CONFIDENCE" | "CONFIDENCE.T" | "BINOM.INV" | "CRITBINOM" => (3, Some(3)),
        "BINOM.DIST.RANGE" | "LOGNORM.DIST" | "PROB" => (3, Some(4)),
        "Z.TEST" | "ZTEST" => (2, Some(3)),
        "BETA.DIST" => (4, Some(6)),
        "BETADIST" | "BETA.INV" | "BETAINV" => (3, Some(5)),
        "HYPGEOM.DIST" => (4, Some(5)),
        "HYPGEOMDIST" => (4, Some(4)),
        "TEXTBEFORE" | "TEXTAFTER" => (2, Some(6)),
        "XMATCH" => (2, Some(4)),
        "VALUETOTEXT" | "ARRAYTOTEXT" => (1, Some(2)),
        "SHEET" | "SHEETS" => (0, Some(1)),
        "DAYS360" | "TRIMMEAN" => (2, Some(3)),
        "NETWORKDAYS.INTL" => (2, Some(4)),
        "WORKDAY.INTL" => (2, Some(4)),
        "PERCENTRANK" | "PERCENTRANK.INC" | "PERCENTRANK.EXC" => (2, Some(3)),
        "GEOMEAN" | "HARMEAN" | "AVEDEV" | "DEVSQ" | "KURT" | "SKEW" | "SKEW.P" | "STDEVA"
        | "STDEVPA" | "VARA" | "VARPA" | "MODE.MULT" => (1, None),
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
