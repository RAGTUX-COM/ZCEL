//! What each worksheet function is: its category, its arguments and a
//! one-line description. The completion list, the argument hint and
//! `docs/functions.md` all read this table, and tests fail when a
//! function in the dispatch table (`functions::arity`) is missing from
//! it or its arguments disagree with the argument count.

use std::sync::LazyLock;

/// The groups Excel's Insert Function dialog sorts functions into, in its
/// order. Older names kept beside newer ones (`STDEV` beside `STDEV.S`)
/// are under [`Category::Compatibility`], as in Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Financial,
    DateTime,
    MathTrig,
    Statistical,
    LookupReference,
    Database,
    Text,
    Logical,
    Information,
    Engineering,
    Compatibility,
    Web,
}

impl Category {
    /// Every category, in the order the docs list them.
    pub const ALL: [Category; 12] = [
        Category::Financial,
        Category::DateTime,
        Category::MathTrig,
        Category::Statistical,
        Category::LookupReference,
        Category::Database,
        Category::Text,
        Category::Logical,
        Category::Information,
        Category::Engineering,
        Category::Compatibility,
        Category::Web,
    ];

    /// The category's name as Excel's dialog shows it.
    pub fn label(self) -> &'static str {
        match self {
            Category::Financial => "Financial",
            Category::DateTime => "Date & Time",
            Category::MathTrig => "Math & Trig",
            Category::Statistical => "Statistical",
            Category::LookupReference => "Lookup & Reference",
            Category::Database => "Database",
            Category::Text => "Text",
            Category::Logical => "Logical",
            Category::Information => "Information",
            Category::Engineering => "Engineering",
            Category::Compatibility => "Compatibility",
            Category::Web => "Web",
        }
    }
}

/// One worksheet function as the hint and the docs describe it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FunctionInfo {
    /// The English name, upper case.
    pub name: &'static str,
    pub category: Category,
    /// The arguments as a hint shows them, separated by `", "`, optional
    /// ones in brackets and `…` where more may follow.
    pub args: &'static str,
    /// What the function gives, in one sentence.
    pub description: &'static str,
}

impl FunctionInfo {
    /// The arguments one by one; empty for a function that takes none.
    pub fn arg_list(&self) -> Vec<&'static str> {
        if self.args.is_empty() {
            Vec::new()
        } else {
            self.args.split(", ").collect()
        }
    }
}

/// Every worksheet function zcel knows, sorted by name.
pub fn functions() -> &'static [FunctionInfo] {
    FUNCTIONS
}

/// The entry for a function by its English name, in any case.
pub fn function_info(name: &str) -> Option<&'static FunctionInfo> {
    let upper = name.to_ascii_uppercase();
    FUNCTIONS
        .binary_search_by(|f| f.name.cmp(upper.as_str()))
        .ok()
        .map(|i| &FUNCTIONS[i])
}

/// The names of [`functions`], in the same order.
pub(super) fn names() -> &'static [&'static str] {
    static NAMES: LazyLock<Vec<&'static str>> =
        LazyLock::new(|| FUNCTIONS.iter().map(|f| f.name).collect());
    &NAMES
}

const fn f(
    name: &'static str,
    category: Category,
    args: &'static str,
    description: &'static str,
) -> FunctionInfo {
    FunctionInfo {
        name,
        category,
        args,
        description,
    }
}

use Category::*;

const FUNCTIONS: &[FunctionInfo] = &[
    f(
        "ABS",
        MathTrig,
        "number",
        "The number with its sign removed.",
    ),
    f(
        "ACCRINT",
        Financial,
        "issue, first_interest, settlement, rate, par, frequency, [basis], [calc_method]",
        "Interest accrued on a security that pays interest periodically.",
    ),
    f(
        "ACCRINTM",
        Financial,
        "issue, settlement, rate, par, [basis]",
        "Interest accrued on a security that pays interest at maturity.",
    ),
    f(
        "ACOS",
        MathTrig,
        "number",
        "The angle, in radians, whose cosine is the number.",
    ),
    f(
        "ACOSH",
        MathTrig,
        "number",
        "The inverse hyperbolic cosine of a number.",
    ),
    f(
        "ACOT",
        MathTrig,
        "number",
        "The angle, in radians, whose cotangent is the number.",
    ),
    f(
        "ACOTH",
        MathTrig,
        "number",
        "The inverse hyperbolic cotangent of a number.",
    ),
    f(
        "ADDRESS",
        LookupReference,
        "row_num, column_num, [abs_num], [a1], [sheet_text]",
        "A cell reference, as text, built from a row and column number.",
    ),
    f(
        "AGGREGATE",
        MathTrig,
        "function_num, options, ref1, [ref2], …",
        "One of 19 summaries of a list, optionally skipping errors and hidden rows.",
    ),
    f(
        "AMORDEGRC",
        Financial,
        "cost, date_purchased, first_period, salvage, period, rate, [basis]",
        "Depreciation in an accounting period, with a coefficient that goes by the life of the asset.",
    ),
    f(
        "AMORLINC",
        Financial,
        "cost, date_purchased, first_period, salvage, period, rate, [basis]",
        "Depreciation in an accounting period, the same in each full period.",
    ),
    f(
        "ANCHORARRAY",
        LookupReference,
        "reference",
        "The whole spilled range that starts at a cell, as A1# writes it.",
    ),
    f(
        "AND",
        Logical,
        "logical1, [logical2], …",
        "TRUE when every argument is TRUE.",
    ),
    f(
        "ARABIC",
        MathTrig,
        "text",
        "Converts a Roman numeral to a number.",
    ),
    f(
        "AREAS",
        LookupReference,
        "reference",
        "Counts the areas in a reference.",
    ),
    f(
        "ARRAYTOTEXT",
        Text,
        "array, [format]",
        "An array turned into one piece of text.",
    ),
    f(
        "ASC",
        Text,
        "text",
        "Text as it is; Excel narrows full-width characters only in a double-byte language.",
    ),
    f(
        "ASIN",
        MathTrig,
        "number",
        "The angle, in radians, whose sine is the number.",
    ),
    f(
        "ASINH",
        MathTrig,
        "number",
        "The inverse hyperbolic sine of a number.",
    ),
    f(
        "ATAN",
        MathTrig,
        "number",
        "The angle, in radians, whose tangent is the number.",
    ),
    f(
        "ATAN2",
        MathTrig,
        "x_num, y_num",
        "The angle, in radians, from the x-axis to the point (x, y).",
    ),
    f(
        "ATANH",
        MathTrig,
        "number",
        "The inverse hyperbolic tangent of a number.",
    ),
    f(
        "AVEDEV",
        Statistical,
        "number1, [number2], …",
        "The mean of the absolute deviations of values from their mean.",
    ),
    f(
        "AVERAGE",
        Statistical,
        "number1, [number2], …",
        "The arithmetic mean of the numbers.",
    ),
    f(
        "AVERAGEA",
        Statistical,
        "value1, [value2], …",
        "The mean of the values, counting text as 0 and TRUE as 1.",
    ),
    f(
        "AVERAGEIF",
        Statistical,
        "range, criteria, [average_range]",
        "The mean of the cells that meet one condition.",
    ),
    f(
        "AVERAGEIFS",
        Statistical,
        "average_range, criteria_range1, criteria1, …",
        "The mean of the cells that meet every condition.",
    ),
    f(
        "BAHTTEXT",
        Text,
        "number",
        "Amount in Thai words, in baht and satang.",
    ),
    f(
        "BASE",
        MathTrig,
        "number, radix, [min_length]",
        "A number written as text in another base.",
    ),
    f(
        "BESSELI",
        Engineering,
        "x, n",
        "Modified Bessel function In(x), as Excel approximates it.",
    ),
    f(
        "BESSELJ",
        Engineering,
        "x, n",
        "Bessel function Jn(x), as Excel approximates it.",
    ),
    f(
        "BESSELK",
        Engineering,
        "x, n",
        "Modified Bessel function Kn(x), as Excel approximates it.",
    ),
    f(
        "BESSELY",
        Engineering,
        "x, n",
        "Bessel function Yn(x), as Excel approximates it.",
    ),
    f(
        "BETA.DIST",
        Statistical,
        "x, alpha, beta, cumulative, [A], [B]",
        "The beta distribution, cumulative or as a density.",
    ),
    f(
        "BETA.INV",
        Statistical,
        "probability, alpha, beta, [A], [B]",
        "The inverse of the cumulative beta distribution.",
    ),
    f(
        "BETADIST",
        Compatibility,
        "x, alpha, beta, [A], [B]",
        "The cumulative beta distribution.",
    ),
    f(
        "BETAINV",
        Compatibility,
        "probability, alpha, beta, [A], [B]",
        "The inverse of the cumulative beta distribution.",
    ),
    f(
        "BIN2DEC",
        Engineering,
        "number",
        "Converts a binary number to decimal.",
    ),
    f(
        "BIN2HEX",
        Engineering,
        "number, [places]",
        "Converts a binary number to hexadecimal.",
    ),
    f(
        "BIN2OCT",
        Engineering,
        "number, [places]",
        "Converts a binary number to octal.",
    ),
    f(
        "BINOM.DIST",
        Statistical,
        "number_s, trials, probability_s, cumulative",
        "The binomial probability of a number of successes.",
    ),
    f(
        "BINOM.DIST.RANGE",
        Statistical,
        "trials, probability_s, number_s, [number_s2]",
        "The binomial probability that the successes fall in a range.",
    ),
    f(
        "BINOM.INV",
        Statistical,
        "trials, probability_s, alpha",
        "The fewest successes whose cumulative binomial probability reaches a criterion.",
    ),
    f(
        "BINOMDIST",
        Compatibility,
        "number_s, trials, probability_s, cumulative",
        "The binomial probability of a number of successes.",
    ),
    f(
        "BITAND",
        Engineering,
        "number1, number2",
        "The bitwise AND of two numbers.",
    ),
    f(
        "BITLSHIFT",
        Engineering,
        "number, shift_amount",
        "A number with its bits shifted left.",
    ),
    f(
        "BITOR",
        Engineering,
        "number1, number2",
        "The bitwise OR of two numbers.",
    ),
    f(
        "BITRSHIFT",
        Engineering,
        "number, shift_amount",
        "A number with its bits shifted right.",
    ),
    f(
        "BITXOR",
        Engineering,
        "number1, number2",
        "The bitwise exclusive OR of two numbers.",
    ),
    f(
        "BYCOL",
        Logical,
        "array, lambda(column)",
        "Applies a LAMBDA to each column of an array, one result per column.",
    ),
    f(
        "BYROW",
        Logical,
        "array, lambda(row)",
        "Applies a LAMBDA to each row of an array, one result per row.",
    ),
    f(
        "CEILING",
        Compatibility,
        "number, significance",
        "Rounds a number up to a multiple of significance.",
    ),
    f(
        "CEILING.MATH",
        MathTrig,
        "number, [significance], [mode]",
        "Rounds a number up to an integer or multiple, with a choice for negatives.",
    ),
    f(
        "CEILING.PRECISE",
        MathTrig,
        "number, [significance]",
        "Rounds a number up to a multiple, whatever its sign.",
    ),
    f(
        "CELL",
        Information,
        "info_type, [reference]",
        "Information about a cell's format, position or contents.",
    ),
    f(
        "CHAR",
        Text,
        "number",
        "The character with a given code number.",
    ),
    f(
        "CHIDIST",
        Compatibility,
        "x, deg_freedom",
        "The right-tailed probability of the chi-squared distribution.",
    ),
    f(
        "CHIINV",
        Compatibility,
        "probability, deg_freedom",
        "The inverse of the right-tailed chi-squared distribution.",
    ),
    f(
        "CHISQ.DIST",
        Statistical,
        "x, deg_freedom, cumulative",
        "The chi-squared distribution, cumulative or as a density.",
    ),
    f(
        "CHISQ.DIST.RT",
        Statistical,
        "x, deg_freedom",
        "The right-tailed probability of the chi-squared distribution.",
    ),
    f(
        "CHISQ.INV",
        Statistical,
        "probability, deg_freedom",
        "The inverse of the left-tailed chi-squared distribution.",
    ),
    f(
        "CHISQ.INV.RT",
        Statistical,
        "probability, deg_freedom",
        "The inverse of the right-tailed chi-squared distribution.",
    ),
    f(
        "CHISQ.TEST",
        Statistical,
        "actual_range, expected_range",
        "The chi-squared test of independence on observed and expected values.",
    ),
    f(
        "CHITEST",
        Compatibility,
        "actual_range, expected_range",
        "The chi-squared test of independence on observed and expected values.",
    ),
    f(
        "CHOOSE",
        LookupReference,
        "index_num, value1, [value2], …",
        "The value at a given position in the list of arguments.",
    ),
    f(
        "CHOOSECOLS",
        LookupReference,
        "array, col_num1, [col_num2], …",
        "The chosen columns of an array.",
    ),
    f(
        "CHOOSEROWS",
        LookupReference,
        "array, row_num1, [row_num2], …",
        "The chosen rows of an array.",
    ),
    f(
        "CLEAN",
        Text,
        "text",
        "Text with its non-printing characters removed.",
    ),
    f(
        "CODE",
        Text,
        "text",
        "The code number of the first character of text.",
    ),
    f(
        "COLUMN",
        LookupReference,
        "[reference]",
        "The column number of a reference.",
    ),
    f(
        "COLUMNS",
        LookupReference,
        "array",
        "The number of columns in an array or reference.",
    ),
    f(
        "COMBIN",
        MathTrig,
        "number, number_chosen",
        "The number of ways to choose items without repetition.",
    ),
    f(
        "COMBINA",
        MathTrig,
        "number, number_chosen",
        "The number of ways to choose items with repetition.",
    ),
    f(
        "COMPLEX",
        Engineering,
        "real_num, i_num, [suffix]",
        "A complex number built from its real and imaginary parts.",
    ),
    f(
        "CONCAT",
        Text,
        "text1, [text2], …",
        "Joins the text of values and ranges.",
    ),
    f(
        "CONCATENATE",
        Text,
        "text1, [text2], …",
        "Joins text items into one.",
    ),
    f(
        "CONFIDENCE",
        Compatibility,
        "alpha, standard_dev, size",
        "Half the width of a confidence interval for a mean, by the normal distribution.",
    ),
    f(
        "CONFIDENCE.NORM",
        Statistical,
        "alpha, standard_dev, size",
        "Half the width of a confidence interval for a mean, by the normal distribution.",
    ),
    f(
        "CONFIDENCE.T",
        Statistical,
        "alpha, standard_dev, size",
        "Half the width of a confidence interval for a mean, by Student's t distribution.",
    ),
    f(
        "CONVERT",
        Engineering,
        "number, from_unit, to_unit",
        "Converts a number from one unit of measure to another.",
    ),
    f(
        "CORREL",
        Statistical,
        "array1, array2",
        "The correlation coefficient of two data sets.",
    ),
    f(
        "COS",
        MathTrig,
        "number",
        "The cosine of an angle in radians.",
    ),
    f(
        "COSH",
        MathTrig,
        "number",
        "The hyperbolic cosine of a number.",
    ),
    f(
        "COT",
        MathTrig,
        "number",
        "The cotangent of an angle in radians.",
    ),
    f(
        "COTH",
        MathTrig,
        "number",
        "The hyperbolic cotangent of a number.",
    ),
    f(
        "COUNT",
        Statistical,
        "value1, [value2], …",
        "Counts the numbers among the values.",
    ),
    f(
        "COUNTA",
        Statistical,
        "value1, [value2], …",
        "Counts the values that are not empty.",
    ),
    f(
        "COUNTBLANK",
        Statistical,
        "range",
        "Counts the empty cells in a range.",
    ),
    f(
        "COUNTIF",
        Statistical,
        "range, criteria",
        "Counts the cells that meet one condition.",
    ),
    f(
        "COUNTIFS",
        Statistical,
        "criteria_range1, criteria1, …",
        "Counts the cells that meet every condition.",
    ),
    f(
        "COUPDAYBS",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "Days from the start of the coupon period to settlement.",
    ),
    f(
        "COUPDAYS",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "Days in the coupon period that holds settlement.",
    ),
    f(
        "COUPDAYSNC",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "Days from settlement to the next coupon date.",
    ),
    f(
        "COUPNCD",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "The first coupon date after settlement.",
    ),
    f(
        "COUPNUM",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "The number of coupons payable from settlement to maturity.",
    ),
    f(
        "COUPPCD",
        Financial,
        "settlement, maturity, frequency, [basis]",
        "The last coupon date before settlement.",
    ),
    f(
        "COVAR",
        Compatibility,
        "array1, array2",
        "The population covariance of two data sets.",
    ),
    f(
        "COVARIANCE.P",
        Statistical,
        "array1, array2",
        "The population covariance of two data sets.",
    ),
    f(
        "COVARIANCE.S",
        Statistical,
        "array1, array2",
        "The sample covariance of two data sets.",
    ),
    f(
        "CRITBINOM",
        Compatibility,
        "trials, probability_s, alpha",
        "The fewest successes whose cumulative binomial probability reaches a criterion.",
    ),
    f(
        "CSC",
        MathTrig,
        "number",
        "The cosecant of an angle in radians.",
    ),
    f(
        "CSCH",
        MathTrig,
        "number",
        "The hyperbolic cosecant of a number.",
    ),
    f(
        "CUMIPMT",
        Financial,
        "rate, nper, pv, start_period, end_period, type",
        "The interest paid on a loan between two periods.",
    ),
    f(
        "CUMPRINC",
        Financial,
        "rate, nper, pv, start_period, end_period, type",
        "The principal repaid on a loan between two periods.",
    ),
    f(
        "DATE",
        DateTime,
        "year, month, day",
        "The date serial number for a year, month and day.",
    ),
    f(
        "DATEDIF",
        DateTime,
        "start_date, end_date, unit",
        "Whole days, months or years between two dates.",
    ),
    f(
        "DATEVALUE",
        DateTime,
        "text",
        "Converts a date written as text to a serial number.",
    ),
    f(
        "DAVERAGE",
        Database,
        "database, field, criteria",
        "The mean of a field over the records that match the criteria.",
    ),
    f(
        "DAY",
        DateTime,
        "serial_number",
        "The day of the month of a date.",
    ),
    f(
        "DAYS",
        DateTime,
        "end_date, start_date",
        "The number of days between two dates.",
    ),
    f(
        "DAYS360",
        DateTime,
        "start_date, end_date, [method]",
        "The days between two dates on a 360-day year.",
    ),
    f(
        "DB",
        Financial,
        "cost, salvage, life, period, [month]",
        "Depreciation for a period by the fixed-declining-balance method.",
    ),
    f(
        "DBCS",
        Text,
        "text",
        "Text as it is; Excel widens half-width characters only in a double-byte language.",
    ),
    f(
        "DCOUNT",
        Database,
        "database, field, criteria",
        "Counts the numbers in a field over the records that match the criteria.",
    ),
    f(
        "DCOUNTA",
        Database,
        "database, field, criteria",
        "Counts the non-empty cells in a field over the records that match the criteria.",
    ),
    f(
        "DDB",
        Financial,
        "cost, salvage, life, period, [factor]",
        "Depreciation for a period by double-declining balance or another factor.",
    ),
    f(
        "DEC2BIN",
        Engineering,
        "number, [places]",
        "Converts a decimal number to binary.",
    ),
    f(
        "DEC2HEX",
        Engineering,
        "number, [places]",
        "Converts a decimal number to hexadecimal.",
    ),
    f(
        "DEC2OCT",
        Engineering,
        "number, [places]",
        "Converts a decimal number to octal.",
    ),
    f(
        "DECIMAL",
        MathTrig,
        "text, radix",
        "Converts text written in a given base to a decimal number.",
    ),
    f("DEGREES", MathTrig, "angle", "Converts radians to degrees."),
    f(
        "DELTA",
        Engineering,
        "number1, [number2]",
        "1 when two numbers are equal, otherwise 0.",
    ),
    f(
        "DEVSQ",
        Statistical,
        "number1, [number2], …",
        "The sum of the squared deviations from the mean.",
    ),
    f(
        "DGET",
        Database,
        "database, field, criteria",
        "The value of a field in the one record that matches the criteria.",
    ),
    f(
        "DISC",
        Financial,
        "settlement, maturity, pr, redemption, [basis]",
        "The discount rate of a security.",
    ),
    f(
        "DMAX",
        Database,
        "database, field, criteria",
        "The largest value of a field over the records that match the criteria.",
    ),
    f(
        "DMIN",
        Database,
        "database, field, criteria",
        "The smallest value of a field over the records that match the criteria.",
    ),
    f(
        "DOLLAR",
        Text,
        "number, [decimals]",
        "A number formatted as currency text.",
    ),
    f(
        "DOLLARDE",
        Financial,
        "fractional_dollar, fraction",
        "Converts a price written as a fraction to a decimal number.",
    ),
    f(
        "DOLLARFR",
        Financial,
        "fractional_dollar, fraction",
        "Converts a decimal price to one written as a fraction.",
    ),
    f(
        "DPRODUCT",
        Database,
        "database, field, criteria",
        "Multiplies a field over the records that match the criteria.",
    ),
    f(
        "DROP",
        LookupReference,
        "array, rows, [columns]",
        "An array without some rows or columns at its start or end.",
    ),
    f(
        "DSTDEV",
        Database,
        "database, field, criteria",
        "The sample standard deviation of a field over the records that match the criteria.",
    ),
    f(
        "DSTDEVP",
        Database,
        "database, field, criteria",
        "The population standard deviation of a field over the records that match the criteria.",
    ),
    f(
        "DSUM",
        Database,
        "database, field, criteria",
        "Adds a field over the records that match the criteria.",
    ),
    f(
        "DURATION",
        Financial,
        "settlement, maturity, coupon, yld, frequency, [basis]",
        "The Macaulay duration of a security that pays interest periodically.",
    ),
    f(
        "DVAR",
        Database,
        "database, field, criteria",
        "The sample variance of a field over the records that match the criteria.",
    ),
    f(
        "DVARP",
        Database,
        "database, field, criteria",
        "The population variance of a field over the records that match the criteria.",
    ),
    f(
        "ECMA.CEILING",
        MathTrig,
        "number, significance",
        "Rounds a number away from zero to a multiple, as CEILING does.",
    ),
    f(
        "EDATE",
        DateTime,
        "start_date, months",
        "The date a number of months before or after a start date.",
    ),
    f(
        "EFFECT",
        Financial,
        "nominal_rate, npery",
        "The effective annual interest rate for a nominal rate.",
    ),
    f(
        "ENCODEURL",
        Web,
        "text",
        "Text with the characters a URL cannot hold written as percent codes.",
    ),
    f(
        "EOMONTH",
        DateTime,
        "start_date, months",
        "The last day of the month a number of months away.",
    ),
    f(
        "ERF",
        Engineering,
        "lower_limit, [upper_limit]",
        "The error function integrated between two limits.",
    ),
    f(
        "ERF.PRECISE",
        Engineering,
        "x",
        "The error function integrated from 0 to x.",
    ),
    f(
        "ERFC",
        Engineering,
        "x",
        "The complementary error function.",
    ),
    f(
        "ERFC.PRECISE",
        Engineering,
        "x",
        "The complementary error function.",
    ),
    f(
        "ERROR.TYPE",
        Information,
        "error_val",
        "A number for the kind of error a value is.",
    ),
    f(
        "EVEN",
        MathTrig,
        "number",
        "Rounds a number away from zero to an even integer.",
    ),
    f(
        "EXACT",
        Text,
        "text1, text2",
        "TRUE when two texts are the same, case included.",
    ),
    f("EXP", MathTrig, "number", "e raised to a power."),
    f(
        "EXPAND",
        LookupReference,
        "array, rows, [columns], [pad_with]",
        "An array padded out to the given rows and columns.",
    ),
    f(
        "EXPON.DIST",
        Statistical,
        "x, lambda, cumulative",
        "The exponential distribution.",
    ),
    f(
        "EXPONDIST",
        Compatibility,
        "x, lambda, cumulative",
        "The exponential distribution.",
    ),
    f(
        "F.DIST",
        Statistical,
        "x, deg_freedom1, deg_freedom2, cumulative",
        "The F distribution, cumulative or as a density.",
    ),
    f(
        "F.DIST.RT",
        Statistical,
        "x, deg_freedom1, deg_freedom2",
        "The right-tailed F distribution.",
    ),
    f(
        "F.INV",
        Statistical,
        "probability, deg_freedom1, deg_freedom2",
        "The inverse of the left-tailed F distribution.",
    ),
    f(
        "F.INV.RT",
        Statistical,
        "probability, deg_freedom1, deg_freedom2",
        "The inverse of the right-tailed F distribution.",
    ),
    f(
        "F.TEST",
        Statistical,
        "array1, array2",
        "The two-tailed probability from an F-test on the variances of two data sets.",
    ),
    f("FACT", MathTrig, "number", "The factorial of a number."),
    f(
        "FACTDOUBLE",
        MathTrig,
        "number",
        "The product of every second whole number from a number down.",
    ),
    f("FALSE", Logical, "", "The logical value FALSE."),
    f(
        "FDIST",
        Compatibility,
        "x, deg_freedom1, deg_freedom2",
        "The right-tailed F distribution.",
    ),
    f(
        "FILTER",
        LookupReference,
        "array, include, [if_empty]",
        "The rows or columns of an array that meet a condition.",
    ),
    f(
        "FILTERXML",
        Web,
        "xml, xpath",
        "Values of the nodes an XPath expression selects from XML text.",
    ),
    f(
        "FIND",
        Text,
        "find_text, within_text, [start_num]",
        "Where one text starts inside another, case-sensitive.",
    ),
    f(
        "FINDB",
        Text,
        "find_text, within_text, [start_num]",
        "Position of one text within another, case-sensitive, counted in bytes.",
    ),
    f(
        "FINV",
        Compatibility,
        "probability, deg_freedom1, deg_freedom2",
        "The inverse of the right-tailed F distribution.",
    ),
    f("FISHER", Statistical, "x", "The Fisher transformation."),
    f(
        "FISHERINV",
        Statistical,
        "y",
        "The inverse of the Fisher transformation.",
    ),
    f(
        "FIXED",
        Text,
        "number, [decimals], [no_commas]",
        "A number formatted as text with a fixed number of decimals.",
    ),
    f(
        "FLOOR",
        Compatibility,
        "number, significance",
        "Rounds a number toward zero to a multiple of significance.",
    ),
    f(
        "FLOOR.MATH",
        MathTrig,
        "number, [significance], [mode]",
        "Rounds a number down to an integer or multiple, with a choice for negatives.",
    ),
    f(
        "FLOOR.PRECISE",
        MathTrig,
        "number, [significance]",
        "Rounds a number down to a multiple, whatever its sign.",
    ),
    f(
        "FORECAST",
        Statistical,
        "x, known_ys, known_xs",
        "A value predicted on a linear trend.",
    ),
    f(
        "FORECAST.ETS",
        Statistical,
        "target_date, values, timeline, [seasonality], [data_completion], [aggregation]",
        "A value predicted by exponential smoothing with a trend and a season.",
    ),
    f(
        "FORECAST.ETS.CONFINT",
        Statistical,
        "target_date, values, timeline, [confidence_level], [seasonality], [data_completion], [aggregation]",
        "How far a value predicted by FORECAST.ETS may be off at a confidence.",
    ),
    f(
        "FORECAST.ETS.SEASONALITY",
        Statistical,
        "values, timeline, [data_completion], [aggregation]",
        "The length of the repeating pattern FORECAST.ETS finds in a series.",
    ),
    f(
        "FORECAST.ETS.STAT",
        Statistical,
        "values, timeline, statistic_type, [seasonality], [data_completion], [aggregation]",
        "A statistic of the smoothing FORECAST.ETS fits to a series.",
    ),
    f(
        "FORECAST.LINEAR",
        Statistical,
        "x, known_ys, known_xs",
        "A value predicted on a linear trend.",
    ),
    f(
        "FORMULATEXT",
        LookupReference,
        "reference",
        "The formula in a cell, as text.",
    ),
    f(
        "FREQUENCY",
        Statistical,
        "data_array, bins_array",
        "Counts how many values fall in each bin.",
    ),
    f(
        "FTEST",
        Compatibility,
        "array1, array2",
        "The two-tailed probability from an F-test on the variances of two data sets.",
    ),
    f(
        "FV",
        Financial,
        "rate, nper, pmt, [pv], [type]",
        "The future value of an investment with constant payments and rate.",
    ),
    f(
        "FVSCHEDULE",
        Financial,
        "principal, schedule",
        "The future value of a principal after a series of compound rates.",
    ),
    f("GAMMA", Statistical, "number", "The gamma function."),
    f(
        "GAMMA.DIST",
        Statistical,
        "x, alpha, beta, cumulative",
        "The gamma distribution, cumulative or as a density.",
    ),
    f(
        "GAMMA.INV",
        Statistical,
        "probability, alpha, beta",
        "The inverse of the cumulative gamma distribution.",
    ),
    f(
        "GAMMADIST",
        Compatibility,
        "x, alpha, beta, cumulative",
        "The gamma distribution, cumulative or as a density.",
    ),
    f(
        "GAMMAINV",
        Compatibility,
        "probability, alpha, beta",
        "The inverse of the cumulative gamma distribution.",
    ),
    f(
        "GAMMALN",
        Statistical,
        "number",
        "The natural logarithm of the gamma function.",
    ),
    f(
        "GAMMALN.PRECISE",
        Statistical,
        "number",
        "The natural logarithm of the gamma function.",
    ),
    f(
        "GAUSS",
        Statistical,
        "z",
        "The chance that a standard normal value lies between the mean and z deviations from it.",
    ),
    f(
        "GCD",
        MathTrig,
        "number1, [number2], …",
        "The greatest common divisor.",
    ),
    f(
        "GEOMEAN",
        Statistical,
        "number1, [number2], …",
        "The geometric mean.",
    ),
    f(
        "GESTEP",
        Engineering,
        "number, [step]",
        "1 when a number is at least the step, otherwise 0.",
    ),
    f(
        "GETPIVOTDATA",
        LookupReference,
        "data_field, pivot_table, [field1], [item1], …",
        "Returns the value a PivotTable shows for a value field and items of its fields.",
    ),
    f(
        "GROUPBY",
        LookupReference,
        "row_fields, values, function, [field_headers], [total_depth], [sort_order], [filter_array], [field_relationship]",
        "Groups rows by fields and summarises the values of each group.",
    ),
    f(
        "GROWTH",
        Statistical,
        "known_ys, [known_xs], [new_xs], [const]",
        "Values along an exponential trend fitted to known data.",
    ),
    f(
        "HARMEAN",
        Statistical,
        "number1, [number2], …",
        "The harmonic mean.",
    ),
    f(
        "HEX2BIN",
        Engineering,
        "number, [places]",
        "Converts a hexadecimal number to binary.",
    ),
    f(
        "HEX2DEC",
        Engineering,
        "number",
        "Converts a hexadecimal number to decimal.",
    ),
    f(
        "HEX2OCT",
        Engineering,
        "number, [places]",
        "Converts a hexadecimal number to octal.",
    ),
    f(
        "HLOOKUP",
        LookupReference,
        "lookup_value, table_array, row_index_num, [range_lookup]",
        "Finds a value in a table's top row and returns one from the same column.",
    ),
    f(
        "HOUR",
        DateTime,
        "serial_number",
        "The hour of a time, 0 to 23.",
    ),
    f(
        "HSTACK",
        LookupReference,
        "array1, [array2], …",
        "Joins arrays side by side.",
    ),
    f(
        "HYPERLINK",
        LookupReference,
        "link_location, [friendly_name]",
        "A link that opens a location, shown with optional friendly text.",
    ),
    f(
        "HYPGEOM.DIST",
        Statistical,
        "sample_s, number_sample, population_s, number_pop, cumulative",
        "The hypergeometric distribution.",
    ),
    f(
        "HYPGEOMDIST",
        Compatibility,
        "sample_s, number_sample, population_s, number_pop",
        "The hypergeometric distribution.",
    ),
    f(
        "IF",
        Logical,
        "logical_test, value_if_true, [value_if_false]",
        "One value when a condition is TRUE and another when it is FALSE.",
    ),
    f(
        "IFERROR",
        Logical,
        "value, value_if_error",
        "The value, or another when it is an error.",
    ),
    f(
        "IFNA",
        Logical,
        "value, value_if_na",
        "The value, or another when it is #N/A.",
    ),
    f(
        "IFS",
        Logical,
        "logical_test1, value_if_true1, …",
        "The value for the first condition that is TRUE.",
    ),
    f(
        "IMABS",
        Engineering,
        "inumber",
        "The modulus of a complex number.",
    ),
    f(
        "IMAGINARY",
        Engineering,
        "inumber",
        "The imaginary part of a complex number.",
    ),
    f(
        "IMARGUMENT",
        Engineering,
        "inumber",
        "The angle, in radians, of a complex number.",
    ),
    f(
        "IMCONJUGATE",
        Engineering,
        "inumber",
        "The conjugate of a complex number.",
    ),
    f(
        "IMCOS",
        Engineering,
        "inumber",
        "The cosine of a complex number.",
    ),
    f(
        "IMCOSH",
        Engineering,
        "inumber",
        "The hyperbolic cosine of a complex number.",
    ),
    f(
        "IMCOT",
        Engineering,
        "inumber",
        "The cotangent of a complex number.",
    ),
    f(
        "IMCSC",
        Engineering,
        "inumber",
        "The cosecant of a complex number.",
    ),
    f(
        "IMCSCH",
        Engineering,
        "inumber",
        "The hyperbolic cosecant of a complex number.",
    ),
    f(
        "IMDIV",
        Engineering,
        "inumber1, inumber2",
        "The quotient of two complex numbers.",
    ),
    f(
        "IMEXP",
        Engineering,
        "inumber",
        "e raised to a complex power.",
    ),
    f(
        "IMLN",
        Engineering,
        "inumber",
        "The natural logarithm of a complex number.",
    ),
    f(
        "IMLOG10",
        Engineering,
        "inumber",
        "The base-10 logarithm of a complex number.",
    ),
    f(
        "IMLOG2",
        Engineering,
        "inumber",
        "The base-2 logarithm of a complex number.",
    ),
    f(
        "IMPOWER",
        Engineering,
        "inumber, number",
        "A complex number raised to a power.",
    ),
    f(
        "IMPRODUCT",
        Engineering,
        "inumber1, [inumber2], …",
        "The product of complex numbers.",
    ),
    f(
        "IMREAL",
        Engineering,
        "inumber",
        "The real part of a complex number.",
    ),
    f(
        "IMSEC",
        Engineering,
        "inumber",
        "The secant of a complex number.",
    ),
    f(
        "IMSECH",
        Engineering,
        "inumber",
        "The hyperbolic secant of a complex number.",
    ),
    f(
        "IMSIN",
        Engineering,
        "inumber",
        "The sine of a complex number.",
    ),
    f(
        "IMSINH",
        Engineering,
        "inumber",
        "The hyperbolic sine of a complex number.",
    ),
    f(
        "IMSQRT",
        Engineering,
        "inumber",
        "The square root of a complex number.",
    ),
    f(
        "IMSUB",
        Engineering,
        "inumber1, inumber2",
        "The difference of two complex numbers.",
    ),
    f(
        "IMSUM",
        Engineering,
        "inumber1, [inumber2], …",
        "The sum of complex numbers.",
    ),
    f(
        "IMTAN",
        Engineering,
        "inumber",
        "The tangent of a complex number.",
    ),
    f(
        "INDEX",
        LookupReference,
        "array, row_num, [column_num], [area_num]",
        "The value at a row and column of an array or reference.",
    ),
    f(
        "INDIRECT",
        LookupReference,
        "ref_text, [a1]",
        "The reference a text names.",
    ),
    f(
        "INFO",
        Information,
        "type_text",
        "Information about the environment zcel runs in.",
    ),
    f(
        "INT",
        MathTrig,
        "number",
        "Rounds a number down to an integer.",
    ),
    f(
        "INTERCEPT",
        Statistical,
        "known_ys, known_xs",
        "Where the linear regression line crosses the y-axis.",
    ),
    f(
        "INTRATE",
        Financial,
        "settlement, maturity, investment, redemption, [basis]",
        "The interest rate of a fully invested security.",
    ),
    f(
        "IPMT",
        Financial,
        "rate, per, nper, pv, [fv], [type]",
        "The interest part of a loan payment in a given period.",
    ),
    f(
        "IRR",
        Financial,
        "values, [guess]",
        "The internal rate of return of a series of cash flows.",
    ),
    f(
        "ISBLANK",
        Information,
        "value",
        "TRUE when the value is an empty cell.",
    ),
    f(
        "ISERR",
        Information,
        "value",
        "TRUE for any error but #N/A.",
    ),
    f("ISERROR", Information, "value", "TRUE for any error."),
    f(
        "ISEVEN",
        Information,
        "number",
        "TRUE when the number is even.",
    ),
    f(
        "ISFORMULA",
        Information,
        "reference",
        "TRUE when the cell holds a formula.",
    ),
    f(
        "ISLOGICAL",
        Information,
        "value",
        "TRUE when the value is TRUE or FALSE.",
    ),
    f("ISNA", Information, "value", "TRUE when the value is #N/A."),
    f(
        "ISNONTEXT",
        Information,
        "value",
        "TRUE when the value is not text.",
    ),
    f(
        "ISNUMBER",
        Information,
        "value",
        "TRUE when the value is a number.",
    ),
    f(
        "ISO.CEILING",
        MathTrig,
        "number, [significance]",
        "Rounds a number up to a multiple, whatever its sign.",
    ),
    f(
        "ISODD",
        Information,
        "number",
        "TRUE when the number is odd.",
    ),
    f(
        "ISOMITTED",
        Information,
        "argument",
        "TRUE when a LAMBDA's argument was left out.",
    ),
    f(
        "ISOWEEKNUM",
        DateTime,
        "serial_number",
        "The ISO 8601 week number of a date.",
    ),
    f(
        "ISPMT",
        Financial,
        "rate, per, nper, pv",
        "The interest paid in a period of a loan with even principal repayments.",
    ),
    f(
        "ISREF",
        Information,
        "value",
        "TRUE when the value is a reference.",
    ),
    f(
        "ISTEXT",
        Information,
        "value",
        "TRUE when the value is text.",
    ),
    f(
        "ISTHAIDIGIT",
        Text,
        "text",
        "Whether text starts with a Thai digit. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "KURT",
        Statistical,
        "number1, [number2], …",
        "The kurtosis of a data set.",
    ),
    f(
        "LAMBDA",
        Logical,
        "[parameter1, parameter2, …,] calculation",
        "A function made from parameters and a calculation.",
    ),
    f("LARGE", Statistical, "array, k", "The k-th largest value."),
    f(
        "LCM",
        MathTrig,
        "number1, [number2], …",
        "The least common multiple.",
    ),
    f(
        "LEFT",
        Text,
        "text, [num_chars]",
        "The first characters of text.",
    ),
    f(
        "LEFTB",
        Text,
        "text, [num_bytes]",
        "First characters of text; a character is one byte outside double-byte languages.",
    ),
    f("LEN", Text, "text", "The number of characters in text."),
    f(
        "LENB",
        Text,
        "text",
        "Number of bytes in text; a character is one outside double-byte languages.",
    ),
    f(
        "LET",
        Logical,
        "name1, name_value1, [name2, name_value2], …, calculation",
        "Names values and uses the names in a calculation.",
    ),
    f(
        "LINEST",
        Statistical,
        "known_ys, [known_xs], [const], [stats]",
        "Statistics of a straight line fitted to data by least squares.",
    ),
    f(
        "LN",
        MathTrig,
        "number",
        "The natural logarithm of a number.",
    ),
    f(
        "LOG",
        MathTrig,
        "number, [base]",
        "The logarithm of a number to a given base.",
    ),
    f(
        "LOG10",
        MathTrig,
        "number",
        "The base-10 logarithm of a number.",
    ),
    f(
        "LOGEST",
        Statistical,
        "known_ys, [known_xs], [const], [stats]",
        "Statistics of an exponential curve fitted to data.",
    ),
    f(
        "LOGINV",
        Compatibility,
        "probability, mean, standard_dev",
        "The inverse of the cumulative lognormal distribution.",
    ),
    f(
        "LOGNORM.DIST",
        Statistical,
        "x, mean, standard_dev, cumulative",
        "The lognormal distribution, cumulative or as a density.",
    ),
    f(
        "LOGNORM.INV",
        Statistical,
        "probability, mean, standard_dev",
        "The inverse of the cumulative lognormal distribution.",
    ),
    f(
        "LOGNORMDIST",
        Compatibility,
        "x, mean, standard_dev",
        "The cumulative lognormal distribution.",
    ),
    f(
        "LOOKUP",
        LookupReference,
        "lookup_value, lookup_vector, [result_vector]",
        "Finds a value in one row or column and returns the one in the same place in another.",
    ),
    f("LOWER", Text, "text", "Text in lower case."),
    f(
        "MAKEARRAY",
        Logical,
        "rows, columns, lambda(row, column)",
        "An array of a given size whose values a LAMBDA works out.",
    ),
    f(
        "MAP",
        Logical,
        "array1, [array2], …, lambda(value)",
        "Applies a LAMBDA to each value of one or more arrays.",
    ),
    f(
        "MATCH",
        LookupReference,
        "lookup_value, lookup_array, [match_type]",
        "The position of a value in a row or column.",
    ),
    f(
        "MAX",
        Statistical,
        "number1, [number2], …",
        "The largest number.",
    ),
    f(
        "MAXA",
        Statistical,
        "value1, [value2], …",
        "The largest value, counting text as 0 and TRUE as 1.",
    ),
    f(
        "MAXIFS",
        Statistical,
        "max_range, criteria_range1, criteria1, …",
        "The largest value among the cells that meet every condition.",
    ),
    f(
        "MDETERM",
        MathTrig,
        "array",
        "The determinant of a square matrix.",
    ),
    f(
        "MDURATION",
        Financial,
        "settlement, maturity, coupon, yld, frequency, [basis]",
        "The modified duration of a security.",
    ),
    f(
        "MEDIAN",
        Statistical,
        "number1, [number2], …",
        "The middle of the numbers.",
    ),
    f(
        "MID",
        Text,
        "text, start_num, num_chars",
        "Characters from the middle of text.",
    ),
    f(
        "MIDB",
        Text,
        "text, start_num, num_bytes",
        "Characters from the middle of text, by byte position and count.",
    ),
    f(
        "MIN",
        Statistical,
        "number1, [number2], …",
        "The smallest number.",
    ),
    f(
        "MINA",
        Statistical,
        "value1, [value2], …",
        "The smallest value, counting text as 0 and TRUE as 1.",
    ),
    f(
        "MINIFS",
        Statistical,
        "min_range, criteria_range1, criteria1, …",
        "The smallest value among the cells that meet every condition.",
    ),
    f(
        "MINUTE",
        DateTime,
        "serial_number",
        "The minute of a time, 0 to 59.",
    ),
    f(
        "MINVERSE",
        MathTrig,
        "array",
        "The inverse of a square matrix.",
    ),
    f(
        "MIRR",
        Financial,
        "values, finance_rate, reinvest_rate",
        "The internal rate of return with separate finance and reinvestment rates.",
    ),
    f(
        "MMULT",
        MathTrig,
        "array1, array2",
        "The matrix product of two arrays.",
    ),
    f(
        "MOD",
        MathTrig,
        "number, divisor",
        "The remainder after division.",
    ),
    f(
        "MODE",
        Compatibility,
        "number1, [number2], …",
        "The most frequent value.",
    ),
    f(
        "MODE.MULT",
        Statistical,
        "number1, [number2], …",
        "Every most frequent value, as a column.",
    ),
    f(
        "MODE.SNGL",
        Statistical,
        "number1, [number2], …",
        "The most frequent value.",
    ),
    f(
        "MONTH",
        DateTime,
        "serial_number",
        "The month of a date, 1 to 12.",
    ),
    f(
        "MROUND",
        MathTrig,
        "number, multiple",
        "Rounds a number to the nearest multiple.",
    ),
    f(
        "MULTINOMIAL",
        MathTrig,
        "number1, [number2], …",
        "The factorial of a sum of numbers over the product of their factorials.",
    ),
    f(
        "MUNIT",
        MathTrig,
        "dimension",
        "The identity matrix of a given size.",
    ),
    f("N", Information, "value", "A value converted to a number."),
    f("NA", Information, "", "The #N/A error value."),
    f(
        "NEGBINOM.DIST",
        Statistical,
        "number_f, number_s, probability_s, cumulative",
        "The negative binomial distribution.",
    ),
    f(
        "NEGBINOMDIST",
        Compatibility,
        "number_f, number_s, probability_s",
        "The negative binomial distribution.",
    ),
    f(
        "NETWORKDAYS",
        DateTime,
        "start_date, end_date, [holidays]",
        "The working days between two dates.",
    ),
    f(
        "NETWORKDAYS.INTL",
        DateTime,
        "start_date, end_date, [weekend], [holidays]",
        "The working days between two dates, with a choice of weekend.",
    ),
    f(
        "NOMINAL",
        Financial,
        "effect_rate, npery",
        "The nominal annual interest rate for an effective rate.",
    ),
    f(
        "NORM.DIST",
        Statistical,
        "x, mean, standard_dev, cumulative",
        "The normal distribution, cumulative or as a density.",
    ),
    f(
        "NORM.INV",
        Statistical,
        "probability, mean, standard_dev",
        "The inverse of the cumulative normal distribution.",
    ),
    f(
        "NORM.S.DIST",
        Statistical,
        "z, cumulative",
        "The standard normal distribution, cumulative or as a density.",
    ),
    f(
        "NORM.S.INV",
        Statistical,
        "probability",
        "The inverse of the cumulative standard normal distribution.",
    ),
    f(
        "NORMDIST",
        Compatibility,
        "x, mean, standard_dev, cumulative",
        "The normal distribution, cumulative or as a density.",
    ),
    f(
        "NORMINV",
        Compatibility,
        "probability, mean, standard_dev",
        "The inverse of the cumulative normal distribution.",
    ),
    f(
        "NORMSDIST",
        Compatibility,
        "z",
        "The cumulative standard normal distribution.",
    ),
    f(
        "NORMSINV",
        Compatibility,
        "probability",
        "The inverse of the cumulative standard normal distribution.",
    ),
    f(
        "NOT",
        Logical,
        "logical",
        "The opposite of a logical value.",
    ),
    f("NOW", DateTime, "", "The current date and time."),
    f(
        "NPER",
        Financial,
        "rate, pmt, pv, [fv], [type]",
        "The number of periods an investment takes.",
    ),
    f(
        "NPV",
        Financial,
        "rate, value1, [value2], …",
        "The net present value of periodic cash flows at a discount rate.",
    ),
    f(
        "NUMBERVALUE",
        Text,
        "text, [decimal_separator], [group_separator]",
        "Converts text to a number, with the given separators.",
    ),
    f(
        "OCT2BIN",
        Engineering,
        "number, [places]",
        "Converts an octal number to binary.",
    ),
    f(
        "OCT2DEC",
        Engineering,
        "number",
        "Converts an octal number to decimal.",
    ),
    f(
        "OCT2HEX",
        Engineering,
        "number, [places]",
        "Converts an octal number to hexadecimal.",
    ),
    f(
        "ODD",
        MathTrig,
        "number",
        "Rounds a number away from zero to an odd integer.",
    ),
    f(
        "ODDFPRICE",
        Financial,
        "settlement, maturity, issue, first_coupon, rate, yld, redemption, frequency, [basis]",
        "The price per 100 face value of a security with an odd first period.",
    ),
    f(
        "ODDFYIELD",
        Financial,
        "settlement, maturity, issue, first_coupon, rate, pr, redemption, frequency, [basis]",
        "The yield of a security with an odd first period.",
    ),
    f(
        "ODDLPRICE",
        Financial,
        "settlement, maturity, last_interest, rate, yld, redemption, frequency, [basis]",
        "The price per 100 face value of a security with an odd last period.",
    ),
    f(
        "ODDLYIELD",
        Financial,
        "settlement, maturity, last_interest, rate, pr, redemption, frequency, [basis]",
        "The yield of a security with an odd last period.",
    ),
    f(
        "OFFSET",
        LookupReference,
        "reference, rows, cols, [height], [width]",
        "A reference moved a number of rows and columns from another.",
    ),
    f(
        "OR",
        Logical,
        "logical1, [logical2], …",
        "TRUE when any argument is TRUE.",
    ),
    f(
        "PDURATION",
        Financial,
        "rate, pv, fv",
        "The periods an investment takes to reach a value.",
    ),
    f(
        "PEARSON",
        Statistical,
        "array1, array2",
        "The Pearson correlation coefficient.",
    ),
    f(
        "PERCENTILE",
        Compatibility,
        "array, k",
        "The k-th percentile of the values, k from 0 to 1 inclusive.",
    ),
    f(
        "PERCENTILE.EXC",
        Statistical,
        "array, k",
        "The k-th percentile of the values, k between 0 and 1 exclusive.",
    ),
    f(
        "PERCENTILE.INC",
        Statistical,
        "array, k",
        "The k-th percentile of the values, k from 0 to 1 inclusive.",
    ),
    f(
        "PERCENTOF",
        MathTrig,
        "data_subset, data_all",
        "The share of a total that a subset makes up.",
    ),
    f(
        "PERCENTRANK",
        Compatibility,
        "array, x, [significance]",
        "The rank of a value in a data set as a fraction, 0 to 1 inclusive.",
    ),
    f(
        "PERCENTRANK.EXC",
        Statistical,
        "array, x, [significance]",
        "The rank of a value in a data set as a fraction, 0 to 1 exclusive.",
    ),
    f(
        "PERCENTRANK.INC",
        Statistical,
        "array, x, [significance]",
        "The rank of a value in a data set as a fraction, 0 to 1 inclusive.",
    ),
    f(
        "PERMUT",
        Statistical,
        "number, number_chosen",
        "The number of ordered ways to choose items without repetition.",
    ),
    f(
        "PERMUTATIONA",
        Statistical,
        "number, number_chosen",
        "The number of ordered ways to choose items with repetition.",
    ),
    f(
        "PHI",
        Statistical,
        "x",
        "The density of the standard normal distribution.",
    ),
    f(
        "PHONETIC",
        Text,
        "reference",
        "Furigana of a cell's text; #N/A where the cell has none.",
    ),
    f("PI", MathTrig, "", "The value of pi."),
    f(
        "PIVOTBY",
        LookupReference,
        "row_fields, col_fields, values, function, [field_headers], [row_total_depth], [row_sort_order], [col_total_depth], [col_sort_order], [filter_array], [relative_to]",
        "Groups values by row and column fields and summarises each group.",
    ),
    f(
        "PMT",
        Financial,
        "rate, nper, pv, [fv], [type]",
        "The payment on a loan with constant payments and rate.",
    ),
    f(
        "POISSON",
        Compatibility,
        "x, mean, cumulative",
        "The Poisson distribution.",
    ),
    f(
        "POISSON.DIST",
        Statistical,
        "x, mean, cumulative",
        "The Poisson distribution.",
    ),
    f(
        "POWER",
        MathTrig,
        "number, power",
        "A number raised to a power.",
    ),
    f(
        "PPMT",
        Financial,
        "rate, per, nper, pv, [fv], [type]",
        "The principal part of a loan payment in a given period.",
    ),
    f(
        "PRICE",
        Financial,
        "settlement, maturity, rate, yld, redemption, frequency, [basis]",
        "The price per 100 face value of a security that pays interest periodically.",
    ),
    f(
        "PRICEDISC",
        Financial,
        "settlement, maturity, discount, redemption, [basis]",
        "The price per 100 face value of a discounted security.",
    ),
    f(
        "PRICEMAT",
        Financial,
        "settlement, maturity, issue, rate, yld, [basis]",
        "The price per 100 face value of a security that pays interest at maturity.",
    ),
    f(
        "PROB",
        Statistical,
        "x_range, prob_range, lower_limit, [upper_limit]",
        "The chance that values in a range lie between limits.",
    ),
    f(
        "PRODUCT",
        MathTrig,
        "number1, [number2], …",
        "Multiplies the numbers.",
    ),
    f(
        "PROPER",
        Text,
        "text",
        "Text with the first letter of each word in capitals.",
    ),
    f(
        "PV",
        Financial,
        "rate, nper, pmt, [fv], [type]",
        "The present value of an investment.",
    ),
    f(
        "QUARTILE",
        Compatibility,
        "array, quart",
        "A quartile of the values, by the inclusive method.",
    ),
    f(
        "QUARTILE.EXC",
        Statistical,
        "array, quart",
        "A quartile of the values, by the exclusive method.",
    ),
    f(
        "QUARTILE.INC",
        Statistical,
        "array, quart",
        "A quartile of the values, by the inclusive method.",
    ),
    f(
        "QUOTIENT",
        MathTrig,
        "numerator, denominator",
        "The whole-number part of a division.",
    ),
    f("RADIANS", MathTrig, "angle", "Converts degrees to radians."),
    f("RAND", MathTrig, "", "A random number from 0 up to 1."),
    f(
        "RANDARRAY",
        MathTrig,
        "[rows], [columns], [min], [max], [whole_number]",
        "An array of random numbers.",
    ),
    f(
        "RANDBETWEEN",
        MathTrig,
        "bottom, top",
        "A random whole number between two numbers.",
    ),
    f(
        "RANK",
        Compatibility,
        "number, ref, [order]",
        "The rank of a number in a list.",
    ),
    f(
        "RANK.AVG",
        Statistical,
        "number, ref, [order]",
        "The rank of a number in a list, ties taking their average rank.",
    ),
    f(
        "RANK.EQ",
        Statistical,
        "number, ref, [order]",
        "The rank of a number in a list, ties taking the top rank.",
    ),
    f(
        "RATE",
        Financial,
        "nper, pmt, pv, [fv], [type], [guess]",
        "The interest rate per period of an annuity.",
    ),
    f(
        "RECEIVED",
        Financial,
        "settlement, maturity, investment, discount, [basis]",
        "The amount received at maturity for a fully invested security.",
    ),
    f(
        "REDUCE",
        Logical,
        "[initial_value], array, lambda(accumulator, value)",
        "Folds an array into one value, applying a LAMBDA to an accumulator and each value.",
    ),
    f(
        "REGEXEXTRACT",
        Text,
        "text, pattern, [return_mode], [case_sensitivity]",
        "The text that matches a regular expression.",
    ),
    f(
        "REGEXREPLACE",
        Text,
        "text, pattern, replacement, [occurrence], [case_sensitivity]",
        "Text with the matches of a regular expression replaced.",
    ),
    f(
        "REGEXTEST",
        Text,
        "text, pattern, [case_sensitivity]",
        "TRUE when text matches a regular expression.",
    ),
    f(
        "REPLACE",
        Text,
        "old_text, start_num, num_chars, new_text",
        "Text with characters at a position replaced.",
    ),
    f(
        "REPLACEB",
        Text,
        "old_text, start_num, num_bytes, new_text",
        "Replaces part of text, by byte position and count, with other text.",
    ),
    f(
        "REPT",
        Text,
        "text, number_times",
        "Text repeated a number of times.",
    ),
    f(
        "RIGHT",
        Text,
        "text, [num_chars]",
        "The last characters of text.",
    ),
    f(
        "RIGHTB",
        Text,
        "text, [num_bytes]",
        "Last characters of text; a character is one byte outside double-byte languages.",
    ),
    f(
        "ROMAN",
        MathTrig,
        "number, [form]",
        "A number written as a Roman numeral.",
    ),
    f(
        "ROUND",
        MathTrig,
        "number, num_digits",
        "Rounds a number to a number of digits.",
    ),
    f(
        "ROUNDBAHTDOWN",
        MathTrig,
        "number",
        "Amount of baht rounded down to 25 satang. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "ROUNDBAHTUP",
        MathTrig,
        "number",
        "Amount of baht rounded up to 25 satang. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "ROUNDDOWN",
        MathTrig,
        "number, num_digits",
        "Rounds a number toward zero.",
    ),
    f(
        "ROUNDUP",
        MathTrig,
        "number, num_digits",
        "Rounds a number away from zero.",
    ),
    f(
        "ROW",
        LookupReference,
        "[reference]",
        "The row number of a reference.",
    ),
    f(
        "ROWS",
        LookupReference,
        "array",
        "The number of rows in an array or reference.",
    ),
    f(
        "RRI",
        Financial,
        "nper, pv, fv",
        "The equivalent interest rate for an investment's growth.",
    ),
    f(
        "RSQ",
        Statistical,
        "known_ys, known_xs",
        "The square of the Pearson correlation coefficient.",
    ),
    f(
        "SCAN",
        Logical,
        "[initial_value], array, lambda(accumulator, value)",
        "Applies a LAMBDA to each value with an accumulator, returning every step.",
    ),
    f(
        "SEARCH",
        Text,
        "find_text, within_text, [start_num]",
        "Where one text starts inside another, ignoring case and allowing wildcards.",
    ),
    f(
        "SEARCHB",
        Text,
        "find_text, within_text, [start_num]",
        "Position of one text within another, ignoring case, counted in bytes.",
    ),
    f(
        "SEC",
        MathTrig,
        "number",
        "The secant of an angle in radians.",
    ),
    f(
        "SECH",
        MathTrig,
        "number",
        "The hyperbolic secant of a number.",
    ),
    f(
        "SECOND",
        DateTime,
        "serial_number",
        "The second of a time, 0 to 59.",
    ),
    f(
        "SEQUENCE",
        MathTrig,
        "rows, [columns], [start], [step]",
        "An array of numbers in sequence.",
    ),
    f(
        "SERIESSUM",
        MathTrig,
        "x, n, m, coefficients",
        "The sum of a power series.",
    ),
    f(
        "SHEET",
        Information,
        "[value]",
        "The number of a sheet, or of the sheet a reference is on.",
    ),
    f(
        "SHEETS",
        Information,
        "[reference]",
        "The number of sheets in a reference or in the workbook.",
    ),
    f(
        "SIGN",
        MathTrig,
        "number",
        "1, 0 or -1 for the sign of a number.",
    ),
    f(
        "SIN",
        MathTrig,
        "number",
        "The sine of an angle in radians.",
    ),
    f(
        "SINGLE",
        LookupReference,
        "value",
        "One value from a range by implicit intersection, as @ writes it.",
    ),
    f(
        "SINH",
        MathTrig,
        "number",
        "The hyperbolic sine of a number.",
    ),
    f(
        "SKEW",
        Statistical,
        "number1, [number2], …",
        "The skewness of a sample.",
    ),
    f(
        "SKEW.P",
        Statistical,
        "number1, [number2], …",
        "The skewness of a population.",
    ),
    f(
        "SLN",
        Financial,
        "cost, salvage, life",
        "Straight-line depreciation for one period.",
    ),
    f(
        "SLOPE",
        Statistical,
        "known_ys, known_xs",
        "The slope of the linear regression line.",
    ),
    f("SMALL", Statistical, "array, k", "The k-th smallest value."),
    f(
        "SORT",
        LookupReference,
        "array, [sort_index], [sort_order], [by_col]",
        "An array sorted.",
    ),
    f(
        "SORTBY",
        LookupReference,
        "array, by_array1, [sort_order1], …",
        "An array sorted by the values of other arrays.",
    ),
    f(
        "SQRT",
        MathTrig,
        "number",
        "The positive square root of a number.",
    ),
    f(
        "SQRTPI",
        MathTrig,
        "number",
        "The square root of a number times pi.",
    ),
    f(
        "STANDARDIZE",
        Statistical,
        "x, mean, standard_dev",
        "A value normalised by a mean and standard deviation.",
    ),
    f(
        "STDEV",
        Compatibility,
        "number1, [number2], …",
        "The standard deviation of a sample.",
    ),
    f(
        "STDEV.P",
        Statistical,
        "number1, [number2], …",
        "The standard deviation of a population.",
    ),
    f(
        "STDEV.S",
        Statistical,
        "number1, [number2], …",
        "The standard deviation of a sample.",
    ),
    f(
        "STDEVA",
        Statistical,
        "value1, [value2], …",
        "The standard deviation of a sample, counting text as 0 and TRUE as 1.",
    ),
    f(
        "STDEVP",
        Compatibility,
        "number1, [number2], …",
        "The standard deviation of a population.",
    ),
    f(
        "STDEVPA",
        Statistical,
        "value1, [value2], …",
        "The standard deviation of a population, counting text as 0 and TRUE as 1.",
    ),
    f(
        "STEYX",
        Statistical,
        "known_ys, known_xs",
        "The standard error of the predicted y values of a regression.",
    ),
    f(
        "SUBSTITUTE",
        Text,
        "text, old_text, new_text, [instance_num]",
        "Text with occurrences of one text replaced by another.",
    ),
    f(
        "SUBTOTAL",
        MathTrig,
        "function_num, ref1, [ref2], …",
        "A summary such as a sum or count that leaves out other subtotals.",
    ),
    f(
        "SUM",
        MathTrig,
        "number1, [number2], …",
        "Adds the numbers.",
    ),
    f(
        "SUMIF",
        MathTrig,
        "range, criteria, [sum_range]",
        "Adds the cells that meet one condition.",
    ),
    f(
        "SUMIFS",
        MathTrig,
        "sum_range, criteria_range1, criteria1, …",
        "Adds the cells that meet every condition.",
    ),
    f(
        "SUMPRODUCT",
        MathTrig,
        "array1, [array2], …",
        "The sum of the products of matching items in arrays.",
    ),
    f(
        "SUMSQ",
        MathTrig,
        "number1, [number2], …",
        "The sum of the squares of the numbers.",
    ),
    f(
        "SUMX2MY2",
        MathTrig,
        "array_x, array_y",
        "The sum of the differences of the squares of matching values.",
    ),
    f(
        "SUMX2PY2",
        MathTrig,
        "array_x, array_y",
        "The sum of the sums of the squares of matching values.",
    ),
    f(
        "SUMXMY2",
        MathTrig,
        "array_x, array_y",
        "The sum of the squares of the differences of matching values.",
    ),
    f(
        "SWITCH",
        Logical,
        "expression, value1, result1, [default_or_value2], …",
        "Compares a value with a list and returns the result for the first match.",
    ),
    f(
        "SYD",
        Financial,
        "cost, salvage, life, per",
        "Sum-of-years'-digits depreciation for a period.",
    ),
    f(
        "T",
        Text,
        "value",
        "The value when it is text, otherwise empty text.",
    ),
    f(
        "T.DIST",
        Statistical,
        "x, deg_freedom, cumulative",
        "The left-tailed Student's t distribution.",
    ),
    f(
        "T.DIST.2T",
        Statistical,
        "x, deg_freedom",
        "The two-tailed Student's t distribution.",
    ),
    f(
        "T.DIST.RT",
        Statistical,
        "x, deg_freedom",
        "The right-tailed Student's t distribution.",
    ),
    f(
        "T.INV",
        Statistical,
        "probability, deg_freedom",
        "The inverse of the left-tailed Student's t distribution.",
    ),
    f(
        "T.INV.2T",
        Statistical,
        "probability, deg_freedom",
        "The inverse of the two-tailed Student's t distribution.",
    ),
    f(
        "T.TEST",
        Statistical,
        "array1, array2, tails, type",
        "The probability from a Student's t-test.",
    ),
    f(
        "TAKE",
        LookupReference,
        "array, rows, [columns]",
        "Rows or columns from the start or end of an array.",
    ),
    f(
        "TAN",
        MathTrig,
        "number",
        "The tangent of an angle in radians.",
    ),
    f(
        "TANH",
        MathTrig,
        "number",
        "The hyperbolic tangent of a number.",
    ),
    f(
        "TBILLEQ",
        Financial,
        "settlement, maturity, discount",
        "The bond-equivalent yield of a Treasury bill.",
    ),
    f(
        "TBILLPRICE",
        Financial,
        "settlement, maturity, discount",
        "The price per 100 face value of a Treasury bill.",
    ),
    f(
        "TBILLYIELD",
        Financial,
        "settlement, maturity, pr",
        "The yield of a Treasury bill.",
    ),
    f(
        "TDIST",
        Compatibility,
        "x, deg_freedom, tails",
        "Student's t distribution, one- or two-tailed.",
    ),
    f(
        "TEXT",
        Text,
        "value, format_text",
        "A value formatted as text with a format code.",
    ),
    f(
        "TEXTAFTER",
        Text,
        "text, delimiter, [instance_num], [match_mode], [match_end], [if_not_found]",
        "The text after a delimiter.",
    ),
    f(
        "TEXTBEFORE",
        Text,
        "text, delimiter, [instance_num], [match_mode], [match_end], [if_not_found]",
        "The text before a delimiter.",
    ),
    f(
        "TEXTJOIN",
        Text,
        "delimiter, ignore_empty, text1, [text2], …",
        "Joins text with a delimiter, optionally skipping empty values.",
    ),
    f(
        "TEXTSPLIT",
        Text,
        "text, col_delimiter, [row_delimiter], [ignore_empty], [match_mode], [pad_with]",
        "Splits text into rows and columns at delimiters.",
    ),
    f(
        "THAIDAYOFWEEK",
        DateTime,
        "date",
        "Thai name of a date's day of the week. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAIDIGIT",
        Text,
        "text",
        "Text with its digits as Thai digits. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAIMONTHOFYEAR",
        DateTime,
        "date",
        "Thai name of a date's month. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAINUMSOUND",
        Text,
        "number",
        "Number in Thai words as spoken. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAINUMSTRING",
        Text,
        "number",
        "Number in Thai words. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAISTRINGLENGTH",
        Text,
        "text",
        "Length of Thai text in whole characters. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "THAIYEAR",
        DateTime,
        "date",
        "Year of a date in the Thai Buddhist calendar. Excel 365 gives #VALUE!, and so does zcel.",
    ),
    f(
        "TIME",
        DateTime,
        "hour, minute, second",
        "The serial number for an hour, minute and second.",
    ),
    f(
        "TIMEVALUE",
        DateTime,
        "text",
        "Converts a time written as text to a serial number.",
    ),
    f(
        "TINV",
        Compatibility,
        "probability, deg_freedom",
        "The inverse of the two-tailed Student's t distribution.",
    ),
    f(
        "TOCOL",
        LookupReference,
        "array, [ignore], [scan_by_column]",
        "An array as one column.",
    ),
    f("TODAY", DateTime, "", "Today's date."),
    f(
        "TOROW",
        LookupReference,
        "array, [ignore], [scan_by_column]",
        "An array as one row.",
    ),
    f(
        "TRANSPOSE",
        LookupReference,
        "array",
        "An array with its rows and columns swapped.",
    ),
    f(
        "TREND",
        Statistical,
        "known_ys, [known_xs], [new_xs], [const]",
        "Values along a linear trend fitted to known data.",
    ),
    f(
        "TRIM",
        Text,
        "text",
        "Text with extra spaces removed, leaving single spaces between words.",
    ),
    f(
        "TRIMMEAN",
        Statistical,
        "array, percent",
        "The mean of a data set with a share of its extremes left out.",
    ),
    f(
        "TRIMRANGE",
        LookupReference,
        "range, [row_trim_mode], [col_trim_mode]",
        "A range with its empty outer rows and columns trimmed off.",
    ),
    f("TRUE", Logical, "", "The logical value TRUE."),
    f(
        "TRUNC",
        MathTrig,
        "number, [num_digits]",
        "A number cut to an integer or to some digits, without rounding.",
    ),
    f(
        "TTEST",
        Compatibility,
        "array1, array2, tails, type",
        "The probability from a Student's t-test.",
    ),
    f(
        "TYPE",
        Information,
        "value",
        "A number for the type of a value.",
    ),
    f(
        "UNICHAR",
        Text,
        "number",
        "The Unicode character for a code point.",
    ),
    f(
        "UNICODE",
        Text,
        "text",
        "The code point of the first character of text.",
    ),
    f(
        "UNIQUE",
        LookupReference,
        "array, [by_col], [exactly_once]",
        "The distinct rows or columns of an array.",
    ),
    f("UPPER", Text, "text", "Text in upper case."),
    f(
        "USDOLLAR",
        Text,
        "number, [decimals]",
        "Number as text in dollars, with separators and the decimals given.",
    ),
    f(
        "VALUE",
        Text,
        "text",
        "Converts text that reads as a number to a number.",
    ),
    f("VALUETOTEXT", Text, "value, [format]", "Any value as text."),
    f(
        "VAR",
        Compatibility,
        "number1, [number2], …",
        "The variance of a sample.",
    ),
    f(
        "VAR.P",
        Statistical,
        "number1, [number2], …",
        "The variance of a population.",
    ),
    f(
        "VAR.S",
        Statistical,
        "number1, [number2], …",
        "The variance of a sample.",
    ),
    f(
        "VARA",
        Statistical,
        "value1, [value2], …",
        "The variance of a sample, counting text as 0 and TRUE as 1.",
    ),
    f(
        "VARP",
        Compatibility,
        "number1, [number2], …",
        "The variance of a population.",
    ),
    f(
        "VARPA",
        Statistical,
        "value1, [value2], …",
        "The variance of a population, counting text as 0 and TRUE as 1.",
    ),
    f(
        "VDB",
        Financial,
        "cost, salvage, life, start_period, end_period, [factor], [no_switch]",
        "Depreciation over any span of periods by declining balance.",
    ),
    f(
        "VLOOKUP",
        LookupReference,
        "lookup_value, table_array, col_index_num, [range_lookup]",
        "Finds a value in a table's first column and returns one from the same row.",
    ),
    f(
        "VSTACK",
        LookupReference,
        "array1, [array2], …",
        "Stacks arrays one above another.",
    ),
    f(
        "WEEKDAY",
        DateTime,
        "serial_number, [return_type]",
        "The day of the week of a date, as a number.",
    ),
    f(
        "WEEKNUM",
        DateTime,
        "serial_number, [return_type]",
        "The week of the year a date falls in.",
    ),
    f(
        "WEIBULL",
        Compatibility,
        "x, alpha, beta, cumulative",
        "The Weibull distribution.",
    ),
    f(
        "WEIBULL.DIST",
        Statistical,
        "x, alpha, beta, cumulative",
        "The Weibull distribution.",
    ),
    f(
        "WORKDAY",
        DateTime,
        "start_date, days, [holidays]",
        "The date a number of working days from a start date.",
    ),
    f(
        "WORKDAY.INTL",
        DateTime,
        "start_date, days, [weekend], [holidays]",
        "The date a number of working days from a start date, with a choice of weekend.",
    ),
    f(
        "WRAPCOLS",
        LookupReference,
        "vector, wrap_count, [pad_with]",
        "A row or column of values wrapped into columns of a given length.",
    ),
    f(
        "WRAPROWS",
        LookupReference,
        "vector, wrap_count, [pad_with]",
        "A row or column of values wrapped into rows of a given length.",
    ),
    f(
        "XIRR",
        Financial,
        "values, dates, [guess]",
        "The internal rate of return of cash flows on given dates.",
    ),
    f(
        "XLOOKUP",
        LookupReference,
        "lookup_value, lookup_array, return_array, [if_not_found], [match_mode], [search_mode]",
        "Searches a range and returns the matching item of another, exact match by default.",
    ),
    f(
        "XMATCH",
        LookupReference,
        "lookup_value, lookup_array, [match_mode], [search_mode]",
        "The position of a value in an array, with match and search modes.",
    ),
    f(
        "XNPV",
        Financial,
        "rate, values, dates",
        "The net present value of cash flows on given dates.",
    ),
    f(
        "XOR",
        Logical,
        "logical1, [logical2], …",
        "TRUE when an odd number of arguments are TRUE.",
    ),
    f("YEAR", DateTime, "serial_number", "The year of a date."),
    f(
        "YEARFRAC",
        DateTime,
        "start_date, end_date, [basis]",
        "The fraction of a year between two dates.",
    ),
    f(
        "YIELD",
        Financial,
        "settlement, maturity, rate, pr, redemption, frequency, [basis]",
        "The yield of a security that pays interest periodically.",
    ),
    f(
        "YIELDDISC",
        Financial,
        "settlement, maturity, pr, redemption, [basis]",
        "The annual yield of a discounted security.",
    ),
    f(
        "YIELDMAT",
        Financial,
        "settlement, maturity, issue, rate, pr, [basis]",
        "The annual yield of a security that pays interest at maturity.",
    ),
    f(
        "Z.TEST",
        Statistical,
        "array, x, [sigma]",
        "The one-tailed probability from a z-test.",
    ),
    f(
        "ZTEST",
        Compatibility,
        "array, x, [sigma]",
        "The one-tailed probability from a z-test.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::functions::arity;

    #[test]
    fn the_table_is_sorted_and_every_entry_is_complete() {
        assert!(
            FUNCTIONS.windows(2).all(|w| w[0].name < w[1].name),
            "sorted and unique"
        );
        for f in FUNCTIONS {
            let d = f.description;
            assert!(
                d.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit() || c == 'e')
                    && d.ends_with('.')
                    && !d.contains("  ")
                    && d.len() <= 100,
                "{}: description {d:?} should be one sentence of at most 100 bytes",
                f.name
            );
            assert!(
                !f.args.contains(",,") && !f.args.ends_with(", "),
                "{}: arguments {:?}",
                f.name,
                f.args
            );
        }
        assert_eq!(function_info("vlookup").unwrap().category, LookupReference);
        assert_eq!(function_info("NOTHING"), None);
        assert!(function_info("PI").unwrap().arg_list().is_empty());
    }

    /// Every name the dispatch table gives an argument count is in the
    /// table above, so a new function cannot go in without a category,
    /// arguments and a description. The names are read from the source
    /// of `arity`, since a `match` cannot be listed.
    #[test]
    fn every_dispatched_function_is_described() {
        let source = include_str!("functions.rs");
        let body = &source[source.find("pub fn arity").expect("arity")..];
        let body = &body[..body.find("_ => return None").expect("arity's fallback")];
        let mut missing = Vec::new();
        for (i, part) in body.split('"').enumerate() {
            let is_name = i % 2 == 1
                && !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.');
            if is_name && function_info(part).is_none() {
                missing.push(part);
            }
        }
        assert!(
            missing.is_empty(),
            "add {missing:?} to FUNCTIONS in formula/catalog.rs"
        );
        for f in FUNCTIONS {
            assert!(arity(f.name).is_some(), "{} has no arity", f.name);
        }
    }

    /// Functions whose argument count accepts more than Excel's
    /// signature: an argument Excel requires may be left out (and takes a
    /// default), or one more may follow. The hint shows Excel's form.
    const LOOSER_THAN_EXCEL: &[&str] = &[
        "CHIDIST",
        "CHIINV",
        "CHISQ.DIST.RT",
        "CHISQ.INV",
        "CHISQ.INV.RT",
        "CHISQ.TEST",
        "CHITEST",
        "EXPON.DIST",
        "EXPONDIST",
        "F.TEST",
        "FTEST",
        "HYPGEOM.DIST",
        "LOGNORM.DIST",
        "NORM.S.DIST",
        "POISSON",
        "POISSON.DIST",
        "ROUND",
        "T.DIST.2T",
        "T.DIST.RT",
        "T.INV",
        "T.INV.2T",
        "TINV",
        "TRIMMEAN",
    ];

    /// The written arguments agree with the argument count: as many
    /// required ones as the minimum, and as many in all as the maximum
    /// (or a `…` when there is none). Functions whose arguments come in
    /// groups (LET, LAMBDA and the LAMBDA helpers) are written their own
    /// way and skipped; those in [`LOOSER_THAN_EXCEL`] need only accept
    /// every call the hint allows.
    #[test]
    fn arguments_agree_with_the_argument_count() {
        let mut wrong = Vec::new();
        for f in FUNCTIONS {
            if f.args.contains("lambda(") || matches!(f.name, "LET" | "LAMBDA") {
                continue;
            }
            let (min, max) = arity(f.name).expect("arity");
            let args = f.arg_list();
            let repeats = args.last() == Some(&"…");
            let named: Vec<_> = args.iter().filter(|a| **a != "…").collect();
            let required = named.iter().filter(|a| !a.starts_with('[')).count();
            let looser = LOOSER_THAN_EXCEL.contains(&f.name);
            let ok = match max {
                Some(max) if looser => {
                    !repeats
                        && named.len() <= max
                        && required >= min
                        && (named.len(), required) != (max, min)
                }
                Some(max) => !repeats && named.len() == max && required == min,
                None => repeats && required <= min,
            };
            if !ok {
                wrong.push(format!("{} ({min}, {max:?}): {}", f.name, f.args));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
