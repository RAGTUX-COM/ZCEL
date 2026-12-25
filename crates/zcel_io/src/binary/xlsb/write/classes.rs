//! What each function takes, as the tokens of a formula say it: whether an
//! argument is wanted as a reference, as one value or as many.
//!
//! Read from files Excel 365 saved as .xlsb with each function given an
//! area, a sum of one, a value of a function and a reference of a
//! function, in a formula and in an array formula.

/// What becomes of an argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Takes {
    /// `R`: a reference as it is; what is worked out one value in a
    /// formula and many in an array formula.
    Reference,
    /// `V`: one value, also of an area.
    Value,
    /// `O`: one value in an array formula too: what is looked for.
    One,
    /// `N`: as `R`, but not many where the function gives many: what `LET`
    /// names.
    Named,
    /// `A`: many values, also of an area.
    Array,
    /// `P`: a reference as it is, and one value of what is worked out.
    PlainReference,
    /// `B`: a reference as it is, and many values of what is worked out.
    ReferenceOrArray,
    /// `X`: one value in a formula and many in an array formula.
    Either,
}

/// What a function's arguments become.
#[derive(Debug, Clone, Copy)]
pub(super) struct Class {
    /// It always has the same number of arguments, which its token then
    /// does not say.
    pub fixed: bool,
    /// A letter for each argument, those after `|` again and again; the
    /// last without that.
    letters: &'static str,
}

impl Class {
    /// The class of the function `name`, without a prefix. One not in the
    /// list, a macro's, takes what it is given.
    pub(super) fn of(name: &str) -> Self {
        let mut words = CLASSES.split_ascii_whitespace();
        while let (Some(found), Some(letters)) = (words.next(), words.next()) {
            let own = found.trim_end_matches('!');
            if own == name {
                return Self {
                    fixed: own.len() < found.len(),
                    letters,
                };
            }
        }
        Self {
            fixed: false,
            letters: "R",
        }
    }

    /// What becomes of the argument `index` of `count`.
    pub(super) fn argument(&self, index: usize, count: usize) -> Takes {
        // What `SWITCH` gives when nothing fits is no value to compare.
        if self.letters == "X|XR" && index + 1 == count && count.is_multiple_of(2) {
            return Takes::Reference;
        }
        let (first, again) = self
            .letters
            .split_once('|')
            .unwrap_or_else(|| self.letters.split_at(self.letters.len() - 1));
        let letter = first.as_bytes().get(index).copied().or_else(|| {
            let left = index - first.len();
            again.as_bytes().get(left % again.len().max(1)).copied()
        });
        match letter {
            Some(b'V') => Takes::Value,
            Some(b'O') => Takes::One,
            Some(b'N') => Takes::Named,
            Some(b'A') => Takes::Array,
            Some(b'P') => Takes::PlainReference,
            Some(b'B') => Takes::ReferenceOrArray,
            Some(b'X') => Takes::Either,
            _ => Takes::Reference,
        }
    }
}

/// Each function with its letters, `!` after the name of one that always
/// has the same number of arguments.
const CLASSES: &str = "\
    ABS! V  ACCRINT P  ACCRINTM P  ACOS! V  ACOSH! V  ACOT V  ACOTH V  ADDRESS V \
    AGGREGATE VVBPR  AMORDEGRC P  AMORLINC P  ANCHORARRAY R  AND R  ARABIC V  AREAS! R \
    ARRAYTOTEXT AV  ASC! V  ASIN! V  ASINH! V  ATAN! V  ATAN2! V  ATANH! V  AVEDEV R  AVERAGE R \
    AVERAGEA R  AVERAGEIF RVR  AVERAGEIFS R|RV  BAHTTEXT! V  BASE V  BESSELI! P  BESSELJ! P \
    BESSELK! P  BESSELY! P  BETA.DIST V  BETA.INV V  BETADIST V  BETAINV V  BIN2DEC! P \
    BIN2HEX P  BIN2OCT P  BINOM.DIST V  BINOM.DIST.RANGE V  BINOM.INV V  BINOMDIST! V  BITAND V \
    BITLSHIFT V  BITOR V  BITRSHIFT V  BITXOR V  BYCOL BV  BYROW BV  CEILING! V  CEILING.MATH V \
    CEILING.PRECISE V  CELL VR  CHAR! V  CHIDIST! V  CHIINV! V  CHISQ.DIST V  CHISQ.DIST.RT V \
    CHISQ.INV V  CHISQ.INV.RT V  CHISQ.TEST A  CHITEST! A  CHOOSE XR  CHOOSECOLS BX \
    CHOOSEROWS BX  CLEAN! V  CODE! V  COLUMN R  COLUMNS! B  COMBIN! V  COMBINA V  COMPLEX P \
    CONCAT R  CONCATENATE V  CONFIDENCE! V  CONFIDENCE.NORM V  CONFIDENCE.T V  CONVERT! P \
    CORREL! A  COS! V  COSH! V  COT V  COTH V  COUNT R  COUNTA R  COUNTBLANK! R  COUNTIF! RV \
    COUNTIFS |RV  COUPDAYBS P  COUPDAYS P  COUPDAYSNC P  COUPNCD P  COUPNUM P  COUPPCD P \
    COVAR! A  COVARIANCE.P A  COVARIANCE.S A  CRITBINOM! V  CSC V  CSCH V  CUMIPMT! P \
    CUMPRINC! P  DATE! V  DATEDIF! V  DATEVALUE! V  DAVERAGE! RP  DAY! V  DAYS V  DAYS360 V \
    DB V  DBCS! V  DCOUNT! RP  DCOUNTA! RP  DDB V  DEC2BIN P  DEC2HEX P  DEC2OCT P  DECIMAL V \
    DEGREES! V  DELTA P  DEVSQ R  DGET! RP  DISC P  DMAX! RP  DMIN! RP  DOLLAR V  DOLLARDE! P \
    DOLLARFR! P  DPRODUCT! RP  DROP BV  DSTDEV! RP  DSTDEVP! RP  DSUM! RP  DURATION P  DVAR! RP \
    DVARP! RP  ECMA.CEILING V  EDATE! P  EFFECT! P  ENCODEURL V  EOMONTH! P  ERF P \
    ERF.PRECISE P  ERFC! P  ERFC.PRECISE P  ERROR.TYPE! V  EVEN! V  EXACT! V  EXP! V \
    EXPAND AVVX  EXPON.DIST V  EXPONDIST! V  F.DIST V  F.DIST.RT V  F.INV V  F.INV.RT V \
    F.TEST A  FACT! V  FACTDOUBLE! P  FALSE! R  FDIST! V  FILTER BBX  FILTERXML V  FIND V \
    FINDB V  FINV! V  FISHER! V  FISHERINV! V  FIXED V  FLOOR! V  FLOOR.MATH V  FLOOR.PRECISE V \
    FORECAST! VA  FORECAST.ETS VBBV  FORECAST.ETS.CONFINT VBBV  FORECAST.ETS.SEASONALITY BBV \
    FORECAST.ETS.STAT BBV  FORECAST.LINEAR VA  FORMULATEXT R  FREQUENCY! B  FTEST! A  FV V \
    FVSCHEDULE! PR  GAMMA V  GAMMA.DIST V  GAMMA.INV V  GAMMADIST! V  GAMMAINV! V  GAMMALN! V \
    GAMMALN.PRECISE V  GAUSS V  GCD R  GEOMEAN R  GESTEP P  GETPIVOTDATA PPV  GROUPBY BAAVVAAV \
    GROWTH BBBP  HARMEAN R  HEX2BIN P  HEX2DEC! P  HEX2OCT P  HLOOKUP ORRO  HOUR! V  HSTACK B \
    HYPERLINK VX  HYPGEOM.DIST V  HYPGEOMDIST! V  IF XR  IFERROR! XR  IFNA XR  IFS |XR  IMABS! P \
    IMAGE P  IMAGINARY! P  IMARGUMENT! P  IMCONJUGATE! P  IMCOS! P  IMCOSH P  IMCOT P  IMCSC P \
    IMCSCH P  IMDIV! P  IMEXP! P  IMLN! P  IMLOG10! P  IMLOG2! P  IMPOWER! P  IMPRODUCT R \
    IMREAL! P  IMSEC P  IMSECH P  IMSIN! P  IMSINH P  IMSQRT! P  IMSUB! P  IMSUM R  IMTAN P \
    INDEX BO  INDIRECT V  INFO! V  INT! V  INTERCEPT! A  INTRATE P  IPMT V  IRR BV  ISBLANK! V \
    ISERR! V  ISERROR! V  ISEVEN! P  ISFORMULA R  ISLOGICAL! V  ISNA! V  ISNONTEXT! V \
    ISNUMBER! V  ISO.CEILING V  ISODD! P  ISOMITTED R  ISOWEEKNUM V  ISPMT! V  ISREF! R \
    ISTEXT! V  ISTHAIDIGIT! V  KURT R  LARGE! RV  LCM R  LAMBDA N  LEFT V  LEFTB V  LEN! V  LENB! V \
    LET N  LINEST BBP  LN! V  LOG V  LOG10! V  LOGEST BBP  LOGINV! V  LOGNORM.DIST V  LOGNORM.INV V \
    LOGNORMDIST! V  LOOKUP VB  LOWER! V  MAKEARRAY VVR  MAP BR  MATCH VRP  MAX R  MAXA R \
    MAXIFS R|RV  MDETERM! A  MDURATION P  MEDIAN R  MID! V  MIDB! V  MIN R  MINA R  MINIFS R|RV \
    MINUTE! V  MINVERSE! A  MIRR! BV  MMULT! A  MOD! V  MODE A  MODE.MULT A  MODE.SNGL A \
    MONTH! V  MROUND! P  MULTINOMIAL R  MUNIT V  N! P  NA! R  NEGBINOM.DIST V  NEGBINOMDIST! V \
    NETWORKDAYS PPR  NETWORKDAYS.INTL PPVR  NOMINAL! P  NORM.DIST V  NORM.INV V  NORM.S.DIST V \
    NORM.S.INV V  NORMDIST! V  NORMINV! V  NORMSDIST! V  NORMSINV! V  NOT! V  NOW! R  NPER V \
    NPV VR  NUMBERVALUE V  OCT2BIN P  OCT2DEC! P  OCT2HEX P  ODD! V  ODDFPRICE P  ODDFYIELD P \
    ODDLPRICE P  ODDLYIELD P  OFFSET RO  OR R  PDURATION V  PEARSON! A  PERCENTILE! RV \
    PERCENTILE.EXC RV  PERCENTILE.INC RV  PERCENTOF R  PERCENTRANK RV  PERCENTRANK.EXC RV \
    PERCENTRANK.INC RV  PERMUT! V  PERMUTATIONA V  PHI V  PHONETIC! R  PI! R \
    PIVOTBY BBAAVVAVAAV  PMT V  POISSON! V  POISSON.DIST V  POWER! V  PPMT V  PRICE P \
    PRICEDISC P  PRICEMAT P  PROB AAV  PRODUCT R  PROPER! V  PV V  QUARTILE! RV  QUARTILE.EXC RV \
    QUARTILE.INC RV  QUOTIENT! P  RADIANS! V  RAND! R  RANDARRAY V  RANDBETWEEN! P  RANK VRV \
    RANK.AVG VRV  RANK.EQ VRV  RATE V  RECEIVED P  REDUCE RBV  REGEXEXTRACT V  REGEXREPLACE V \
    REGEXTEST V  REPLACE! V  REPLACEB! V  REPT! V  RIGHT V  RIGHTB V  ROMAN V  ROUND! V \
    ROUNDBAHTDOWN! V  ROUNDBAHTUP! V  ROUNDDOWN! V  ROUNDUP! V  ROW R  ROWS! B  RRI V  RSQ! A \
    RTD R  SCAN RBV  SEARCH V  SEARCHB V  SEC V  SECH V  SECOND! V  SEQUENCE V  SERIESSUM! PPPR \
    SHEET R  SHEETS B  SIGN! V  SIN! V  SINGLE R  SINH! V  SKEW R  SKEW.P R  SLN! V  SLOPE! A \
    SMALL! RV  SORT AAAV  SORTBY A|AV  SQRT! V  SQRTPI! P  STANDARDIZE! V  STDEV R  STDEV.P R \
    STDEV.S R  STDEVA R  STDEVP R  STDEVPA R  STEYX! A  STOCKHISTORY P  SUBSTITUTE V \
    SUBTOTAL VR  SUM R  SUMIF RVR  SUMIFS R|RV  SUMPRODUCT A  SUMSQ R  SUMX2MY2! A  SUMX2PY2! A \
    SUMXMY2! A  SWITCH X|XR  SYD! V  T! P  T.DIST V  T.DIST.2T V  T.DIST.RT V  T.INV V \
    T.INV.2T V  T.TEST AAV  TAKE BV  TAN! V  TANH! V  TBILLEQ! P  TBILLPRICE! P  TBILLYIELD! P \
    TDIST! V  TEXT! V  TEXTAFTER VXV  TEXTBEFORE VXV  TEXTJOIN RVR  TEXTSPLIT VXXVVX \
    THAIDAYOFWEEK! V  THAIDIGIT! V  THAIMONTHOFYEAR! V  THAINUMSOUND! V  THAINUMSTRING! V \
    THAISTRINGLENGTH! V  THAIYEAR! V  TIME! V  TIMEVALUE! V  TINV! V  TOCOL BV  TODAY! R \
    TOROW BV  TRANSPOSE! X  TREND BBBP  TRIM! V  TRIMMEAN! RV  TRIMRANGE BV  TRUE! R  TRUNC V \
    TTEST! AAV  TYPE! X  UNICHAR V  UNICODE V  UNIQUE AV  UPPER! V  USDOLLAR V  VALUE! V \
    VALUETOTEXT V  VAR R  VAR.P R  VAR.S R  VARA R  VARP R  VARPA R  VDB V  VLOOKUP ORRO \
    VSTACK B  WEBSERVICE V  WEEKDAY V  WEEKNUM P  WEIBULL! V  WEIBULL.DIST V  WORKDAY PPR \
    WORKDAY.INTL PPVR  WRAPCOLS AV  WRAPROWS AV  XIRR RRP  XLOOKUP OBBRO  XMATCH VBV  XNPV! PR \
    XOR R  YEAR! V  YEARFRAC P  YIELD P  YIELDDISC P  YIELDMAT P  Z.TEST RV  ZTEST RV";
