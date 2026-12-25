//! The worksheet functions as binary formulas number them ([MS-XLS]
//! 2.5.198.17, [MS-XLSB] 2.5.97.10), each with the arguments it takes when
//! a formula does not say how many: only a function with a fixed number
//! is written so. The numbers up to 484 are the same in both formats.

/// The function numbered `index`: its name, and how many arguments it
/// takes. `None` for a number without a function.
pub(super) fn function(index: u16) -> Option<(&'static str, usize)> {
    let mut left = FUNCTIONS
        .split_ascii_whitespace()
        .skip(usize::from(index) * 2);
    let name = left.next().filter(|n| *n != "-")?;
    Some((name, left.next()?.parse().ok()?))
}

/// The number of the function `name`, in capitals; `None` for one the
/// formats do not number.
pub(super) fn function_number(name: &str) -> Option<u16> {
    // Between them are the entries without a function.
    if matches!(name, "-" | "User") {
        return None;
    }
    let place = FUNCTIONS
        .split_ascii_whitespace()
        .step_by(2)
        .position(|n| n == name)?;
    u16::try_from(place).ok()
}

/// A name and a count for each number, from 0; `-` where there is none.
const FUNCTIONS: &str = "\
    COUNT 0  IF 3  ISNA 1  ISERROR 1  SUM 0  AVERAGE 0  MIN 0  MAX 0  ROW 1  COLUMN 1  NA 0 \
    NPV 0  STDEV 0  DOLLAR 2  FIXED 3  SIN 1  COS 1  TAN 1  ATAN 1  PI 0  SQRT 1  EXP 1  LN 1 \
    LOG10 1  ABS 1  INT 1  SIGN 1  ROUND 2  LOOKUP 3  INDEX 4  REPT 2  MID 3  LEN 1  VALUE 1 \
    TRUE 0  FALSE 0  AND 0  OR 0  NOT 1  MOD 2  DCOUNT 3  DSUM 3  DAVERAGE 3  DMIN 3  DMAX 3 \
    DSTDEV 3  VAR 0  DVAR 3  TEXT 2  LINEST 4  TREND 4  LOGEST 4  GROWTH 4  GOTO 1  HALT 1 \
    RETURN 1  PV 5  FV 5  NPER 5  PMT 5  RATE 6  MIRR 3  IRR 2  RAND 0  MATCH 3  DATE 3  TIME 3 \
    DAY 1  MONTH 1  YEAR 1  WEEKDAY 2  HOUR 1  MINUTE 1  SECOND 1  NOW 0  AREAS 1  ROWS 1 \
    COLUMNS 1  OFFSET 5  ABSREF 2  RELREF 2  ARGUMENT 3  SEARCH 3  TRANSPOSE 1  ERROR 2  STEP 0 \
    TYPE 1  ECHO 1  SET.NAME 2  CALLER 0  DEREF 1  WINDOWS 2  SERIES 2  DOCUMENTS 2 \
    ACTIVE.CELL 0  SELECTION 0  RESULT 1  ATAN2 2  ASIN 1  ACOS 1  CHOOSE 0  HLOOKUP 4 \
    VLOOKUP 4  LINKS 2  INPUT 7  ISREF 1  GET.FORMULA 1  GET.NAME 2  SET.VALUE 2  LOG 2  EXEC 4 \
    CHAR 1  LOWER 1  UPPER 1  PROPER 1  LEFT 2  RIGHT 2  EXACT 2  TRIM 1  REPLACE 4 \
    SUBSTITUTE 4  CODE 1  NAMES 3  DIRECTORY 1  FIND 3  CELL 2  ISERR 1  ISTEXT 1  ISNUMBER 1 \
    ISBLANK 1  T 1  N 1  FOPEN 2  FCLOSE 1  FSIZE 1  FREADLN 1  FREAD 2  FWRITELN 2  FWRITE 2 \
    FPOS 2  DATEVALUE 1  TIMEVALUE 1  SLN 3  SYD 4  DDB 5  GET.DEF 3  REFTEXT 2  TEXTREF 2 \
    INDIRECT 2  REGISTER 0  CALL 0  ADD.BAR 1  ADD.MENU 4  ADD.COMMAND 5  ENABLE.COMMAND 5 \
    CHECK.COMMAND 5  RENAME.COMMAND 5  SHOW.BAR 1  DELETE.MENU 3  DELETE.COMMAND 4 \
    GET.CHART.ITEM 3  DIALOG.BOX 1  CLEAN 1  MDETERM 1  MINVERSE 1  MMULT 2  FILES 2  IPMT 6 \
    PPMT 6  COUNTA 0  CANCEL.KEY 2  FOR 4  WHILE 1  BREAK 0  NEXT 0  INITIATE 2  REQUEST 2 \
    POKE 3  EXECUTE 2  TERMINATE 1  RESTART 1  HELP 1  GET.BAR 4  PRODUCT 0  FACT 1  GET.CELL 2 \
    GET.WORKSPACE 1  GET.WINDOW 2  GET.DOCUMENT 2  DPRODUCT 3  ISNONTEXT 1  GET.NOTE 3  NOTE 4 \
    STDEVP 0  VARP 0  DSTDEVP 3  DVARP 3  TRUNC 2  ISLOGICAL 1  DCOUNTA 3  DELETE.BAR 1 \
    UNREGISTER 1  - 0  - 0  USDOLLAR 2  FINDB 3  SEARCHB 3  REPLACEB 4  LEFTB 2  RIGHTB 2 \
    MIDB 3  LENB 1  ROUNDUP 2  ROUNDDOWN 2  ASC 1  DBCS 1  RANK 3  - 0  - 0  ADDRESS 5 \
    DAYS360 3  TODAY 0  VDB 7  ELSE 0  ELSE.IF 1  END.IF 0  FOR.CELL 3  MEDIAN 0  SUMPRODUCT 0 \
    SINH 1  COSH 1  TANH 1  ASINH 1  ACOSH 1  ATANH 1  DGET 3  CREATE.OBJECT 11  VOLATILE 1 \
    LAST.ERROR 0  CUSTOM.UNDO 2  CUSTOM.REPEAT 3  FORMULA.CONVERT 5  GET.LINK.INFO 4  TEXT.BOX 4 \
    INFO 1  GROUP 0  GET.OBJECT 5  DB 5  PAUSE 1  - 0  - 0  RESUME 1  FREQUENCY 2  ADD.TOOLBAR 2 \
    DELETE.TOOLBAR 1  User 0  RESET.TOOLBAR 1  EVALUATE 1  GET.TOOLBAR 2  GET.TOOL 3 \
    SPELLING.CHECK 3  ERROR.TYPE 1  APP.TITLE 1  WINDOW.TITLE 1  SAVE.TOOLBAR 2  ENABLE.TOOL 3 \
    PRESS.TOOL 3  REGISTER.ID 3  GET.WORKBOOK 2  AVEDEV 0  BETADIST 5  GAMMALN 1  BETAINV 5 \
    BINOMDIST 4  CHIDIST 2  CHIINV 2  COMBIN 2  CONFIDENCE 3  CRITBINOM 3  EVEN 1  EXPONDIST 3 \
    FDIST 3  FINV 3  FISHER 1  FISHERINV 1  FLOOR 2  GAMMADIST 4  GAMMAINV 3  CEILING 2 \
    HYPGEOMDIST 4  LOGNORMDIST 3  LOGINV 3  NEGBINOMDIST 3  NORMDIST 4  NORMSDIST 1  NORMINV 3 \
    NORMSINV 1  STANDARDIZE 3  ODD 1  PERMUT 2  POISSON 3  TDIST 3  WEIBULL 4  SUMXMY2 2 \
    SUMX2MY2 2  SUMX2PY2 2  CHITEST 2  CORREL 2  COVAR 2  FORECAST 3  FTEST 2  INTERCEPT 2 \
    PEARSON 2  RSQ 2  STEYX 2  SLOPE 2  TTEST 4  PROB 4  DEVSQ 0  GEOMEAN 0  HARMEAN 0  SUMSQ 0 \
    KURT 0  SKEW 0  ZTEST 3  LARGE 2  SMALL 2  QUARTILE 2  PERCENTILE 2  PERCENTRANK 3  MODE 0 \
    TRIMMEAN 2  TINV 2  - 4  MOVIE.COMMAND 4  GET.MOVIE 3  CONCATENATE 0  POWER 2 \
    PIVOT.ADD.DATA 9  GET.PIVOT.TABLE 2  GET.PIVOT.FIELD 3  GET.PIVOT.ITEM 4  RADIANS 1 \
    DEGREES 1  SUBTOTAL 0  SUMIF 3  COUNTIF 2  COUNTBLANK 1  SCENARIO.GET 2  OPTIONS.LISTS.GET 1 \
    ISPMT 4  DATEDIF 3  DATESTRING 1  NUMBERSTRING 2  ROMAN 2  OPEN.DIALOG 4  SAVE.DIALOG 5 \
    VIEW.GET 2  GETPIVOTDATA 0  HYPERLINK 2  PHONETIC 1  AVERAGEA 0  MAXA 0  MINA 0  STDEVPA 0 \
    VARPA 0  STDEVA 0  VARA 0  BAHTTEXT 1  THAIDAYOFWEEK 1  THAIDIGIT 1  THAIMONTHOFYEAR 1 \
    THAINUMSOUND 1  THAINUMSTRING 1  THAISTRINGLENGTH 1  ISTHAIDIGIT 1  ROUNDBAHTDOWN 1 \
    ROUNDBAHTUP 1  THAIYEAR 1  RTD 0  CUBEVALUE 0  CUBEMEMBER 3  CUBEMEMBERPROPERTY 3 \
    CUBERANKEDMEMBER 4  HEX2BIN 2  HEX2DEC 1  HEX2OCT 2  DEC2BIN 2  DEC2HEX 2  DEC2OCT 2 \
    OCT2BIN 2  OCT2HEX 2  OCT2DEC 1  BIN2DEC 1  BIN2OCT 2  BIN2HEX 2  IMSUB 2  IMDIV 2 \
    IMPOWER 2  IMABS 1  IMSQRT 1  IMLN 1  IMLOG2 1  IMLOG10 1  IMSIN 1  IMCOS 1  IMEXP 1 \
    IMARGUMENT 1  IMCONJUGATE 1  IMAGINARY 1  IMREAL 1  COMPLEX 3  IMSUM 0  IMPRODUCT 0 \
    SERIESSUM 4  FACTDOUBLE 1  SQRTPI 1  QUOTIENT 2  DELTA 2  GESTEP 2  ISEVEN 1  ISODD 1 \
    MROUND 2  ERF 2  ERFC 1  BESSELJ 2  BESSELK 2  BESSELY 2  BESSELI 2  XIRR 3  XNPV 3 \
    PRICEMAT 6  YIELDMAT 6  INTRATE 5  RECEIVED 5  DISC 5  PRICEDISC 5  YIELDDISC 5  TBILLEQ 3 \
    TBILLPRICE 3  TBILLYIELD 3  PRICE 7  YIELD 7  DOLLARDE 2  DOLLARFR 2  NOMINAL 2  EFFECT 2 \
    CUMPRINC 6  CUMIPMT 6  EDATE 2  EOMONTH 2  YEARFRAC 3  COUPDAYBS 4  COUPDAYS 4  COUPDAYSNC 4 \
    COUPNCD 4  COUPNUM 4  COUPPCD 4  DURATION 6  MDURATION 6  ODDLPRICE 8  ODDLYIELD 8 \
    ODDFPRICE 8  ODDFYIELD 8  RANDBETWEEN 2  WEEKNUM 2  AMORDEGRC 7  AMORLINC 7  CONVERT 3 \
    ACCRINT 8  ACCRINTM 5  WORKDAY 3  NETWORKDAYS 3  GCD 0  MULTINOMIAL 0  LCM 0  FVSCHEDULE 2 \
    CUBEKPIMEMBER 4  CUBESET 5  CUBESETCOUNT 1  IFERROR 2  COUNTIFS 0  SUMIFS 0  AVERAGEIF 3 \
    AVERAGEIFS 0";

#[cfg(test)]
mod tests {
    use zcel_core::formula::function_info;

    use super::*;

    #[test]
    fn the_numbers_are_the_formats() {
        for (index, name) in [
            (0, "COUNT"),
            (1, "IF"),
            (4, "SUM"),
            (102, "VLOOKUP"),
            (148, "INDIRECT"),
            (255, "User"),
            (269, "AVEDEV"),
            (346, "COUNTIF"),
            (480, "IFERROR"),
            (484, "AVERAGEIFS"),
        ] {
            assert_eq!(function(index).unwrap().0, name);
        }
        assert!(function(485).is_none());
    }

    /// The table's fixed counts are what zcel's own catalogue says of the
    /// functions that take one number of arguments.
    #[test]
    fn fixed_counts_agree_with_the_catalogue() {
        let mut checked = 0;
        let mut wrong = Vec::new();
        for index in 0..485 {
            let Some((name, count)) = function(index) else {
                continue;
            };
            let Some(info) = function_info(name) else {
                continue;
            };
            let args = info.arg_list();
            if args
                .iter()
                .any(|a| a.contains('[') || a.contains("...") || a.contains('\u{2026}'))
            {
                continue;
            }
            if args.len() != count {
                wrong.push(format!("{index} {name} {count} {args:?}"));
            }
            checked += 1;
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        assert!(checked > 150, "{checked}");
    }
}
