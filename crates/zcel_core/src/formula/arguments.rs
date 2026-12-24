//! Writing a function call argument by argument, for the Function
//! Arguments dialog: which call of a formula it opens on, the call's
//! arguments taken apart and put together again, the boxes a function
//! has, and the kind of value each takes.

use std::ops::Range;

use super::catalog::{FunctionInfo, function_info};
use super::editing::tokens_lenient;
use super::parse::Token;

/// A function call in formula text (without its `=`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallText {
    /// The function's name, upper-cased.
    pub name: String,
    /// Where the call is, from its name to its closing parenthesis, or to
    /// the end of the text when it is not closed yet.
    pub span: Range<usize>,
    /// Its arguments as written, without the spaces around them.
    pub args: Vec<String>,
}

/// The call of a known function that Function Arguments opens on: the
/// innermost one `caret` is in, or without a caret in one the last call
/// that is in no other.
pub fn call_to_edit(src: &str, caret: Option<usize>) -> Option<CallText> {
    struct Open {
        /// The call's name and where it starts, or `None` for a bare
        /// parenthesis or an array constant.
        call: Option<(String, usize)>,
        from: usize,
        args: Vec<String>,
    }
    let close = |open: Open, at: usize, end: usize| {
        let (name, start) = open.call?;
        let mut args = open.args;
        let last = src[open.from..at].trim();
        if !args.is_empty() || !last.is_empty() {
            args.push(last.to_owned());
        }
        function_info(&name).is_some().then_some(CallText {
            name,
            span: start..end,
            args,
        })
    };
    let tokens = tokens_lenient(src);
    let mut stack: Vec<Open> = Vec::new();
    // The innermost call around the caret closes first, so the first one
    // found stays.
    let mut around: Option<CallText> = None;
    let mut last: Option<CallText> = None;
    let mut note = |call: Option<CallText>, nested: bool| {
        let Some(call) = call else { return };
        let inside = caret.is_some_and(|c| c >= call.span.start && c <= call.span.end);
        if inside && around.is_none() {
            around = Some(call.clone());
        }
        if !nested {
            last = Some(call);
        }
    };
    for (i, (token, start, end)) in tokens.iter().enumerate() {
        match token {
            Token::LParen | Token::LBrace => {
                let call = match i.checked_sub(1).map(|j| &tokens[j]) {
                    Some((Token::Ident(name), at, _)) if *token == Token::LParen => {
                        Some((name.to_ascii_uppercase(), *at))
                    }
                    _ => None,
                };
                stack.push(Open {
                    call,
                    from: *end,
                    args: Vec::new(),
                });
            }
            Token::Comma => {
                if let Some(open) = stack.last_mut() {
                    open.args.push(src[open.from..*start].trim().to_owned());
                    open.from = *end;
                }
            }
            Token::RParen | Token::RBrace => {
                if let Some(open) = stack.pop() {
                    let nested = stack.iter().any(|o| o.call.is_some());
                    note(close(open, *start, *end), nested);
                }
            }
            _ => {}
        }
    }
    while let Some(open) = stack.pop() {
        let nested = stack.iter().any(|o| o.call.is_some());
        note(close(open, src.len(), src.len()), nested);
    }
    around.or(last)
}

/// A call written from its arguments: those left empty at the end are
/// left out.
pub fn call_text(name: &str, args: &[String]) -> String {
    let used = args
        .iter()
        .rposition(|a| !a.trim().is_empty())
        .map_or(0, |i| i + 1);
    let args: Vec<&str> = args[..used].iter().map(|a| a.trim()).collect();
    format!("{name}({})", args.join(","))
}

/// `name` without the number it ends in.
fn stem(name: &str) -> &str {
    name.trim_end_matches(|c: char| c.is_ascii_digit())
}

impl FunctionInfo {
    /// The names of the boxes Function Arguments shows, `shown` at least:
    /// every argument, and for a function that takes any number as many
    /// of the repeating ones as are asked for.
    pub fn argument_boxes(&self, shown: usize) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut last: Vec<String> = Vec::new();
        let mut more = false;
        for arg in self.box_arguments() {
            let arg = bare(&arg);
            if arg == "…" {
                more = true;
            } else if more {
                last.push(capitalised(arg));
            } else {
                names.push(capitalised(arg));
            }
        }
        if !more {
            return names;
        }
        // The arguments that repeat end in a number: `criteria_range1,
        // criteria1` and so on.
        let first = names.iter().position(|n| stem(n) != n);
        let Some(first) = first else {
            names.extend(last);
            return names;
        };
        let group: Vec<String> = names[first..]
            .iter()
            .filter_map(|name| name.strip_suffix('1'))
            .map(str::to_owned)
            .collect();
        // An argument of a name of its own after the first group, such as
        // SWITCH's default, is the next group's first.
        let end = shown.clamp(names.len(), MAX_ARGS.saturating_sub(last.len()));
        names.truncate(first + group.len());
        for i in names.len()..end {
            let at = i - first;
            names.push(format!(
                "{}{}",
                group[at % group.len()],
                at / group.len() + 1
            ));
        }
        names.extend(last);
        names
    }

    /// Whether more boxes can be shown than there are arguments listed.
    pub fn arguments_repeat(&self) -> bool {
        self.args.contains('…')
    }

    /// The kind of value box `index` takes.
    pub fn argument_kind(&self, index: usize) -> ArgumentKind {
        let mut words = KINDS.split_whitespace();
        let Some(kinds) = words.find(|w| *w == self.name).and_then(|_| words.next()) else {
            return ArgumentKind::Any;
        };
        let letter = kinds.chars().nth(index).or_else(|| {
            // Excel was asked for the first of the arguments that repeat.
            let group = self.repeating()?;
            let at = group.start + (index.checked_sub(group.start)?) % group.len();
            kinds.chars().nth(at)
        });
        match letter {
            Some('n') => ArgumentKind::Number,
            Some('t') => ArgumentKind::Text,
            Some('l') => ArgumentKind::Logical,
            Some('r') => ArgumentKind::Reference,
            Some('y') => ArgumentKind::Array,
            _ => ArgumentKind::Any,
        }
    }

    /// Which of the boxes are the first group of those that repeat.
    fn repeating(&self) -> Option<Range<usize>> {
        let args = self.box_arguments();
        let more = args.iter().position(|a| a == "…")?;
        let names: Vec<&str> = args[..more].iter().map(|a| bare(a)).collect();
        let first = names.iter().position(|n| stem(n) != *n)?;
        let ones = names[first..].iter().filter(|n| n.ends_with('1')).count();
        (ones > 0).then(|| first..first + ones)
    }

    /// The arguments, one to a box: a LAMBDA to be given is one argument,
    /// which Excel calls Function.
    fn box_arguments(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut open = false;
        for arg in self.arg_list() {
            if open {
                open = !arg.contains(')');
            } else if arg.starts_with("lambda(") {
                out.push("function".to_owned());
                open = !arg.contains(')');
            } else {
                out.push(arg.to_owned());
            }
        }
        out
    }

    /// Whether the argument in box `index` must be given.
    pub fn argument_required(&self, index: usize) -> bool {
        self.box_arguments()
            .get(index)
            .is_some_and(|a| !a.starts_with('[') && a != "…")
    }
}

/// The kind of value an argument takes, as far as Function Arguments
/// says: the word beside an empty box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgumentKind {
    Any,
    Number,
    Text,
    Logical,
    Reference,
    Array,
}

impl ArgumentKind {
    /// The word Excel shows beside the box while it is empty.
    pub fn word(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Number => "number",
            Self::Text => "text",
            Self::Logical => "logical",
            Self::Reference => "reference",
            Self::Array => "array",
        }
    }

    /// What can be written in the box.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Any => "A value of any kind, a formula, or the cells that hold it.",
            Self::Number => "A number, a formula that gives one, or the cells that hold it.",
            Self::Text => "Text, a formula that gives it, or the cells that hold it.",
            Self::Logical => "TRUE or FALSE, or a condition that gives one of them.",
            Self::Reference => "The cells to work on, or a name for them.",
            Self::Array => "Cells, or a formula or list that gives several values.",
        }
    }
}

/// How many arguments a function takes at most.
const MAX_ARGS: usize = 255;

/// The kind of value each function's arguments take, where any is not
/// `a`ny: `n`umber, `t`ext, `l`ogical, `r`eference or arra`y`. These are
/// the words Excel's Function Arguments showed beside the empty boxes of
/// each function. It shows five boxes at once, so a sixth argument on, and
/// the functions it first asks the form of (AGGREGATE, INDEX, LOOKUP), are
/// given by what the argument is.
const KINDS: &str = "\
    ABS n  ACOS n  ACOSH n  ACOT n  ACOTH n  ADDRESS nnnlt  AGGREGATE nnr  AND ll  ARABIC t \
    AREAS r  ARRAYTOTEXT yn  ASIN n  ASINH n  ATAN n  ATAN2 nn  ATANH n  AVEDEV nn \
    AVERAGE nn  AVERAGEA nn  AVERAGEIF rar  AVERAGEIFS rr  BAHTTEXT n  BASE nnn \
    BETA.DIST nnnlnn  BETA.INV nnnnn  BETADIST nnnnn  BETAINV nnnnn  BINOM.DIST nnnl \
    BINOM.DIST.RANGE nnnn  BINOM.INV nnn  BINOMDIST nnnl  BITAND nn  BITLSHIFT nn  BITOR nn \
    BITRSHIFT nn  BITXOR nn  BYCOL ra  BYROW ra  CEILING nn  CEILING.MATH nnn  CELL tr \
    CHAR n  CHIDIST nn  CHIINV nn  CHISQ.DIST nnl  CHISQ.DIST.RT nn  CHISQ.INV nn \
    CHISQ.INV.RT nn  CHISQ.TEST yy  CHITEST yy  CHOOSE naa  CHOOSECOLS rnn  CHOOSEROWS rnn \
    CLEAN t  CODE t  COLUMN r  COLUMNS r  COMBIN nn  COMBINA nn  CONCAT tt  CONCATENATE tt \
    CONFIDENCE nnn  CONFIDENCE.NORM nnn  CONFIDENCE.T nnn  CORREL yy  COS n  COSH n  COT n \
    COTH n  COUNT nn  COUNTA nn  COUNTBLANK r  COUNTIF ra  COUNTIFS ra  COVAR yy \
    COVARIANCE.P yy  COVARIANCE.S yy  CRITBINOM nnn  CSC n  CSCH n  DATE nnn  DATEVALUE n \
    DAVERAGE rnt  DAY n  DAYS nn  DAYS360 nnl  DB nnnnn  DCOUNT rnt  DCOUNTA rnt  DDB nnnnn \
    DECIMAL tn  DEGREES n  DEVSQ nn  DGET rnt  DMAX rnt  DMIN rnt  DOLLAR nn  DPRODUCT rnt \
    DROP rnn  DSTDEV rnt  DSTDEVP rnt  DSUM rnt  DVAR rnt  DVARP rnt  ENCODEURL t  EVEN n \
    EXACT tt  EXP n  EXPAND ynna  EXPON.DIST nnl  EXPONDIST nnl  F.DIST nnnl  F.DIST.RT nnn \
    F.INV nnn  F.INV.RT nnn  F.TEST yy  FACT n  FDIST nnn  FILTER rra  FILTERXML tt \
    FIND ttn  FINV nnn  FISHER n  FISHERINV n  FIXED nnl  FLOOR nn  FLOOR.MATH nnn \
    FORECAST nyy  FORECAST.ETS nyynnn  FORECAST.ETS.CONFINT nyynnnn \
    FORECAST.ETS.SEASONALITY yynn  FORECAST.ETS.STAT yynnnn  FORECAST.LINEAR nyy \
    FORMULATEXT r  FREQUENCY rr  FTEST yy  FV nnnnn \
    GAMMA n  GAMMA.DIST nnnl  GAMMA.INV nnn  GAMMADIST nnnl  GAMMAINV nnn  GAMMALN n \
    GAMMALN.PRECISE n  GAUSS n  GEOMEAN nn  GETPIVOTDATA tt  GROUPBY ryynnnrn  GROWTH rrrl \
    HARMEAN nn  HLOOKUP annl  HOUR n  HSTACK rr  HYPERLINK ta  HYPGEOM.DIST nnnnl \
    HYPGEOMDIST nnnn  IF laa  IFS la  INDEX rnnn  INDIRECT tl  INFO t  INT n  INTERCEPT yy \
    IPMT nnnnnn  IRR rn  ISFORMULA r  ISOWEEKNUM n  ISPMT nnnn  KURT nn  LARGE nn  LEFT tn \
    LEN t  LINEST rrll  LN n  LOG nn  LOG10 n  LOGEST rrll  LOGINV nnn  LOGNORM.DIST nnnl \
    LOGNORM.INV nnn  LOGNORMDIST nnn  LOOKUP arr  LOWER t  MAKEARRAY nna  MAP ra  MATCH ann \
    MAX nn  MAXA nn  MAXIFS rr  MDETERM y  MEDIAN nn  MID tnn  MIN nn  MINA nn  MINIFS rr \
    MINUTE n  MINVERSE y  MIRR rnn  MMULT yy  MOD nn  MODE yy  MODE.MULT yy  MODE.SNGL yy \
    MONTH n  MUNIT n  NEGBINOM.DIST nnnl  NEGBINOMDIST nnn  NETWORKDAYS.INTL aana \
    NORM.DIST nnnl  NORM.INV nnn  NORM.S.DIST nl  NORM.S.INV n  NORMDIST nnnl  NORMINV nnn \
    NORMSDIST n  NORMSINV n  NOT l  NPER nnnnn  NPV nnn  NUMBERVALUE ttt  ODD n \
    OFFSET rnnnn  OR ll  PDURATION nnn  PEARSON yy  PERCENTILE nn  PERCENTILE.EXC nn \
    PERCENTILE.INC nn  PERCENTOF nn  PERCENTRANK nnn  PERCENTRANK.EXC nnn \
    PERCENTRANK.INC nnn  PERMUT nn  PERMUTATIONA nn  PHI n  PIVOTBY rryynnnnnrn  PMT nnnnn \
    POISSON nnl  POISSON.DIST nnl  POWER nn  PPMT nnnnnn  PROB yynn  PRODUCT nn  PROPER t \
    PV nnnnn  QUARTILE nn  QUARTILE.EXC nn  QUARTILE.INC nn  RADIANS n  RANDARRAY nnnnl \
    RANK nrl  RANK.AVG nrl  RANK.EQ nrl  RATE nnnnnn  REDUCE ara  REGEXEXTRACT ttnn \
    REGEXREPLACE tttnn  REGEXTEST ttn  REPLACE tnnt  REPT tn  RIGHT tn  ROMAN nn  ROUND nn \
    ROUNDDOWN nn  ROUNDUP nn  ROW r  ROWS r  RRI nnn  RSQ yy  SCAN ara  SEARCH ttn  SEC n \
    SECH n  SECOND n  SEQUENCE nnnn  SHEET t  SHEETS r  SIGN n  SIN n  SINH n  SKEW nn \
    SKEW.P nn  SLN nnn  SLOPE yy  SMALL nn  SORT yyyl  SORTBY yy  SQRT n  STANDARDIZE nnn \
    STDEV nn  STDEV.P nn  STDEV.S nn  STDEVA nn  STDEVP nn  STDEVPA nn  STEYX yy \
    SUBSTITUTE tttt  SUBTOTAL nr  SUM nn  SUMIF rar  SUMIFS rr  SUMPRODUCT yyy  SUMSQ nn \
    SUMX2MY2 yy  SUMX2PY2 yy  SUMXMY2 yy  SYD nnnn  T.DIST nnl  T.DIST.2T nn  T.DIST.RT nn \
    T.INV nn  T.INV.2T nn  T.TEST yynn  TAKE rnn  TAN n  TANH n  TDIST nnn  TEXT at \
    TEXTAFTER ttnnn  TEXTBEFORE ttnnn  TEXTJOIN tlt  TEXTSPLIT tttln  TIME nnn  TIMEVALUE n \
    TINV nn  TOCOL rnl  TOROW rnl  TREND rrrl  TRIM t  TRIMMEAN nn  TRIMRANGE rnn  TRUNC nn \
    TTEST yynn  UNICHAR n  UNICODE t  UNIQUE yll  UPPER t  VALUETOTEXT an  VAR nn  VAR.P nn \
    VAR.S nn  VARA nn  VARP nn  VARPA nn  VDB nnnnnnl  VLOOKUP annl  VSTACK rr  WEEKDAY nn \
    WEIBULL nnnl  WEIBULL.DIST nnnl  WORKDAY.INTL aana  WRAPCOLS yna  WRAPROWS yna \
    XLOOKUP arrann  XMATCH arnn  XOR ll  YEAR n  Z.TEST nnn  ZTEST nnn \
";

/// An argument's name without what marks it as optional.
fn bare(arg: &str) -> &str {
    arg.trim_matches(['[', ']', ','])
}

fn capitalised(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(src: &str, caret: Option<usize>) -> Option<(String, String, Vec<String>)> {
        call_to_edit(src, caret).map(|c| (c.name, src[c.span].to_owned(), c.args))
    }

    #[test]
    fn the_call_opened_is_the_one_at_the_caret_or_the_last() {
        let src = "SUM(1,2)+COUNT(B1:B5)";
        let (name, text, args) = call(src, None).unwrap();
        assert_eq!((name.as_str(), text.as_str()), ("COUNT", "COUNT(B1:B5)"));
        assert_eq!(args, ["B1:B5"]);
        assert_eq!(call(src, Some(4)).unwrap().2, ["1", "2"]);
        let src = "IF(SUM(A1,{1,2})>1, \"a,b\",)";
        assert_eq!(
            call(src, None).unwrap().2,
            ["SUM(A1,{1,2})>1", "\"a,b\"", ""]
        );
        assert_eq!(call(src, Some(8)).unwrap().2, ["A1", "{1,2}"]);
        // Not closed yet, and no call at all.
        assert_eq!(call("1+SUM(", Some(6)).unwrap().1, "SUM(");
        assert_eq!(call("1+2", None), None);
        assert_eq!(call("(1,2)", Some(2)), None);
        assert_eq!(call("NOW()", None).unwrap().2, Vec::<String>::new());
    }

    #[test]
    fn the_boxes_are_the_arguments_and_repeat_where_they_may() {
        let boxes = |name: &str, shown| function_info(name).unwrap().argument_boxes(shown);
        assert_eq!(
            boxes("IF", 9),
            ["Logical_test", "Value_if_true", "Value_if_false"]
        );
        assert_eq!(boxes("SUM", 1), ["Number1", "Number2"]);
        assert_eq!(
            boxes("CHOOSE", 4),
            ["Index_num", "Value1", "Value2", "Value3"]
        );
        assert_eq!(
            boxes("SUMIFS", 5),
            [
                "Sum_range",
                "Criteria_range1",
                "Criteria1",
                "Criteria_range2",
                "Criteria2"
            ]
        );
        assert_eq!(boxes("NOW", 3), Vec::<String>::new());
        // Every function's boxes are told apart by name.
        for f in super::super::functions() {
            let names = f.argument_boxes(12);
            let mut unique = names.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), names.len(), "{}: {names:?}", f.name);
        }
    }

    /// The words beside the empty boxes of Excel's dialog.
    #[test]
    fn arguments_take_the_kinds_excels_dialog_says() {
        let kinds = |name: &str, n: usize| {
            let f = function_info(name).unwrap();
            (0..n)
                .map(|i| f.argument_kind(i).word())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(kinds("IF", 3), "logical any any");
        assert_eq!(kinds("VLOOKUP", 4), "any number number logical");
        assert_eq!(kinds("LEFT", 2), "text number");
        assert_eq!(kinds("SUBTOTAL", 4), "number reference reference reference");
        assert_eq!(kinds("SUM", 30), ["number"; 30].join(" "));
        assert_eq!(kinds("SUMPRODUCT", 4), "array array array array");
        assert_eq!(kinds("TEXTJOIN", 5), "text logical text text text");
        assert_eq!(kinds("COUNTIFS", 4), "reference any reference any");
        assert_eq!(kinds("IFS", 4), "logical any logical any");
        assert_eq!(
            kinds("FORECAST.ETS.CONFINT", 7),
            "number array array number number number number"
        );
        assert_eq!(kinds("FORECAST.ETS.STAT", 3), "array array number");
        assert_eq!(kinds("FORECAST.ETS.SEASONALITY", 2), "array array");
        // Every function in the table is one zcel has, with no more kinds
        // than it has arguments.
        let words: Vec<&str> = KINDS.split_whitespace().collect();
        for pair in words.chunks(2) {
            let f = function_info(pair[0]).unwrap_or_else(|| panic!("no {}", pair[0]));
            let boxes = f.argument_boxes(pair[1].len()).len();
            assert!(pair[1].len() <= boxes, "{}", pair[0]);
        }
    }

    #[test]
    fn a_lambda_to_be_given_has_one_box() {
        let boxes = |name: &str| function_info(name).unwrap().argument_boxes(1);
        assert_eq!(boxes("REDUCE"), ["Initial_value", "Array", "Function"]);
        assert_eq!(boxes("MAKEARRAY"), ["Rows", "Columns", "Function"]);
        assert_eq!(boxes("BYROW"), ["Array", "Function"]);
    }

    #[test]
    fn a_call_is_written_without_the_boxes_left_empty_at_its_end() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            call_text("PMT", &args(&["B1", " 10 ", "", "5", "", ""])),
            "PMT(B1,10,,5)"
        );
        assert_eq!(call_text("NOW", &[]), "NOW()");
    }
}
