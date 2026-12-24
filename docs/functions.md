# Supported functions

<!-- Generated from crates/zcel_core/src/formula/catalog.rs by crates/zcel_core/tests/function_docs.rs; run `just docs` to update. -->

zcel evaluates the 518 worksheet functions below, grouped by category as Excel's Insert Function dialog groups them. Any other name called like a function evaluates to `#NAME?`, unless a defined name or a `LET` or `LAMBDA` parameter holds a `LAMBDA` of that name. Arguments in brackets are optional, and `…` means more may follow. Older names Excel keeps for compatibility (`STDEV` beside `STDEV.S`) are listed under Compatibility. The same descriptions show in the hint while a formula is typed. What still differs from Excel is on the [known limitations](limitations.md) page.

- [Financial](#financial) (55)
- [Date & Time](#date--time) (28)
- [Math & Trig](#math--trig) (83)
- [Statistical](#statistical) (111)
- [Lookup & Reference](#lookup--reference) (40)
- [Database](#database) (12)
- [Text](#text) (53)
- [Logical](#logical) (19)
- [Information](#information) (21)
- [Engineering](#engineering) (54)
- [Compatibility](#compatibility) (40)
- [Web](#web) (2)

## Financial

| Function | Arguments | Description |
| --- | --- | --- |
| `ACCRINT` | issue, first\_interest, settlement, rate, par, frequency, [basis], [calc\_method] | Interest accrued on a security that pays interest periodically. |
| `ACCRINTM` | issue, settlement, rate, par, [basis] | Interest accrued on a security that pays interest at maturity. |
| `AMORDEGRC` | cost, date\_purchased, first\_period, salvage, period, rate, [basis] | Depreciation in an accounting period, with a coefficient that goes by the life of the asset. |
| `AMORLINC` | cost, date\_purchased, first\_period, salvage, period, rate, [basis] | Depreciation in an accounting period, the same in each full period. |
| `COUPDAYBS` | settlement, maturity, frequency, [basis] | Days from the start of the coupon period to settlement. |
| `COUPDAYS` | settlement, maturity, frequency, [basis] | Days in the coupon period that holds settlement. |
| `COUPDAYSNC` | settlement, maturity, frequency, [basis] | Days from settlement to the next coupon date. |
| `COUPNCD` | settlement, maturity, frequency, [basis] | The first coupon date after settlement. |
| `COUPNUM` | settlement, maturity, frequency, [basis] | The number of coupons payable from settlement to maturity. |
| `COUPPCD` | settlement, maturity, frequency, [basis] | The last coupon date before settlement. |
| `CUMIPMT` | rate, nper, pv, start\_period, end\_period, type | The interest paid on a loan between two periods. |
| `CUMPRINC` | rate, nper, pv, start\_period, end\_period, type | The principal repaid on a loan between two periods. |
| `DB` | cost, salvage, life, period, [month] | Depreciation for a period by the fixed-declining-balance method. |
| `DDB` | cost, salvage, life, period, [factor] | Depreciation for a period by double-declining balance or another factor. |
| `DISC` | settlement, maturity, pr, redemption, [basis] | The discount rate of a security. |
| `DOLLARDE` | fractional\_dollar, fraction | Converts a price written as a fraction to a decimal number. |
| `DOLLARFR` | fractional\_dollar, fraction | Converts a decimal price to one written as a fraction. |
| `DURATION` | settlement, maturity, coupon, yld, frequency, [basis] | The Macaulay duration of a security that pays interest periodically. |
| `EFFECT` | nominal\_rate, npery | The effective annual interest rate for a nominal rate. |
| `FV` | rate, nper, pmt, [pv], [type] | The future value of an investment with constant payments and rate. |
| `FVSCHEDULE` | principal, schedule | The future value of a principal after a series of compound rates. |
| `INTRATE` | settlement, maturity, investment, redemption, [basis] | The interest rate of a fully invested security. |
| `IPMT` | rate, per, nper, pv, [fv], [type] | The interest part of a loan payment in a given period. |
| `IRR` | values, [guess] | The internal rate of return of a series of cash flows. |
| `ISPMT` | rate, per, nper, pv | The interest paid in a period of a loan with even principal repayments. |
| `MDURATION` | settlement, maturity, coupon, yld, frequency, [basis] | The modified duration of a security. |
| `MIRR` | values, finance\_rate, reinvest\_rate | The internal rate of return with separate finance and reinvestment rates. |
| `NOMINAL` | effect\_rate, npery | The nominal annual interest rate for an effective rate. |
| `NPER` | rate, pmt, pv, [fv], [type] | The number of periods an investment takes. |
| `NPV` | rate, value1, [value2], … | The net present value of periodic cash flows at a discount rate. |
| `ODDFPRICE` | settlement, maturity, issue, first\_coupon, rate, yld, redemption, frequency, [basis] | The price per 100 face value of a security with an odd first period. |
| `ODDFYIELD` | settlement, maturity, issue, first\_coupon, rate, pr, redemption, frequency, [basis] | The yield of a security with an odd first period. |
| `ODDLPRICE` | settlement, maturity, last\_interest, rate, yld, redemption, frequency, [basis] | The price per 100 face value of a security with an odd last period. |
| `ODDLYIELD` | settlement, maturity, last\_interest, rate, pr, redemption, frequency, [basis] | The yield of a security with an odd last period. |
| `PDURATION` | rate, pv, fv | The periods an investment takes to reach a value. |
| `PMT` | rate, nper, pv, [fv], [type] | The payment on a loan with constant payments and rate. |
| `PPMT` | rate, per, nper, pv, [fv], [type] | The principal part of a loan payment in a given period. |
| `PRICE` | settlement, maturity, rate, yld, redemption, frequency, [basis] | The price per 100 face value of a security that pays interest periodically. |
| `PRICEDISC` | settlement, maturity, discount, redemption, [basis] | The price per 100 face value of a discounted security. |
| `PRICEMAT` | settlement, maturity, issue, rate, yld, [basis] | The price per 100 face value of a security that pays interest at maturity. |
| `PV` | rate, nper, pmt, [fv], [type] | The present value of an investment. |
| `RATE` | nper, pmt, pv, [fv], [type], [guess] | The interest rate per period of an annuity. |
| `RECEIVED` | settlement, maturity, investment, discount, [basis] | The amount received at maturity for a fully invested security. |
| `RRI` | nper, pv, fv | The equivalent interest rate for an investment's growth. |
| `SLN` | cost, salvage, life | Straight-line depreciation for one period. |
| `SYD` | cost, salvage, life, per | Sum-of-years'-digits depreciation for a period. |
| `TBILLEQ` | settlement, maturity, discount | The bond-equivalent yield of a Treasury bill. |
| `TBILLPRICE` | settlement, maturity, discount | The price per 100 face value of a Treasury bill. |
| `TBILLYIELD` | settlement, maturity, pr | The yield of a Treasury bill. |
| `VDB` | cost, salvage, life, start\_period, end\_period, [factor], [no\_switch] | Depreciation over any span of periods by declining balance. |
| `XIRR` | values, dates, [guess] | The internal rate of return of cash flows on given dates. |
| `XNPV` | rate, values, dates | The net present value of cash flows on given dates. |
| `YIELD` | settlement, maturity, rate, pr, redemption, frequency, [basis] | The yield of a security that pays interest periodically. |
| `YIELDDISC` | settlement, maturity, pr, redemption, [basis] | The annual yield of a discounted security. |
| `YIELDMAT` | settlement, maturity, issue, rate, pr, [basis] | The annual yield of a security that pays interest at maturity. |

## Date & Time

| Function | Arguments | Description |
| --- | --- | --- |
| `DATE` | year, month, day | The date serial number for a year, month and day. |
| `DATEDIF` | start\_date, end\_date, unit | Whole days, months or years between two dates. |
| `DATEVALUE` | text | Converts a date written as text to a serial number. |
| `DAY` | serial\_number | The day of the month of a date. |
| `DAYS` | end\_date, start\_date | The number of days between two dates. |
| `DAYS360` | start\_date, end\_date, [method] | The days between two dates on a 360-day year. |
| `EDATE` | start\_date, months | The date a number of months before or after a start date. |
| `EOMONTH` | start\_date, months | The last day of the month a number of months away. |
| `HOUR` | serial\_number | The hour of a time, 0 to 23. |
| `ISOWEEKNUM` | serial\_number | The ISO 8601 week number of a date. |
| `MINUTE` | serial\_number | The minute of a time, 0 to 59. |
| `MONTH` | serial\_number | The month of a date, 1 to 12. |
| `NETWORKDAYS` | start\_date, end\_date, [holidays] | The working days between two dates. |
| `NETWORKDAYS.INTL` | start\_date, end\_date, [weekend], [holidays] | The working days between two dates, with a choice of weekend. |
| `NOW` |  | The current date and time. |
| `SECOND` | serial\_number | The second of a time, 0 to 59. |
| `THAIDAYOFWEEK` | date | Thai name of a date's day of the week. Excel 365 gives #VALUE!, and so does zcel. |
| `THAIMONTHOFYEAR` | date | Thai name of a date's month. Excel 365 gives #VALUE!, and so does zcel. |
| `THAIYEAR` | date | Year of a date in the Thai Buddhist calendar. Excel 365 gives #VALUE!, and so does zcel. |
| `TIME` | hour, minute, second | The serial number for an hour, minute and second. |
| `TIMEVALUE` | text | Converts a time written as text to a serial number. |
| `TODAY` |  | Today's date. |
| `WEEKDAY` | serial\_number, [return\_type] | The day of the week of a date, as a number. |
| `WEEKNUM` | serial\_number, [return\_type] | The week of the year a date falls in. |
| `WORKDAY` | start\_date, days, [holidays] | The date a number of working days from a start date. |
| `WORKDAY.INTL` | start\_date, days, [weekend], [holidays] | The date a number of working days from a start date, with a choice of weekend. |
| `YEAR` | serial\_number | The year of a date. |
| `YEARFRAC` | start\_date, end\_date, [basis] | The fraction of a year between two dates. |

## Math & Trig

| Function | Arguments | Description |
| --- | --- | --- |
| `ABS` | number | The number with its sign removed. |
| `ACOS` | number | The angle, in radians, whose cosine is the number. |
| `ACOSH` | number | The inverse hyperbolic cosine of a number. |
| `ACOT` | number | The angle, in radians, whose cotangent is the number. |
| `ACOTH` | number | The inverse hyperbolic cotangent of a number. |
| `AGGREGATE` | function\_num, options, ref1, [ref2], … | One of 19 summaries of a list, optionally skipping errors and hidden rows. |
| `ARABIC` | text | Converts a Roman numeral to a number. |
| `ASIN` | number | The angle, in radians, whose sine is the number. |
| `ASINH` | number | The inverse hyperbolic sine of a number. |
| `ATAN` | number | The angle, in radians, whose tangent is the number. |
| `ATAN2` | x\_num, y\_num | The angle, in radians, from the x-axis to the point (x, y). |
| `ATANH` | number | The inverse hyperbolic tangent of a number. |
| `BASE` | number, radix, [min\_length] | A number written as text in another base. |
| `CEILING.MATH` | number, [significance], [mode] | Rounds a number up to an integer or multiple, with a choice for negatives. |
| `CEILING.PRECISE` | number, [significance] | Rounds a number up to a multiple, whatever its sign. |
| `COMBIN` | number, number\_chosen | The number of ways to choose items without repetition. |
| `COMBINA` | number, number\_chosen | The number of ways to choose items with repetition. |
| `COS` | number | The cosine of an angle in radians. |
| `COSH` | number | The hyperbolic cosine of a number. |
| `COT` | number | The cotangent of an angle in radians. |
| `COTH` | number | The hyperbolic cotangent of a number. |
| `CSC` | number | The cosecant of an angle in radians. |
| `CSCH` | number | The hyperbolic cosecant of a number. |
| `DECIMAL` | text, radix | Converts text written in a given base to a decimal number. |
| `DEGREES` | angle | Converts radians to degrees. |
| `ECMA.CEILING` | number, significance | Rounds a number away from zero to a multiple, as CEILING does. |
| `EVEN` | number | Rounds a number away from zero to an even integer. |
| `EXP` | number | e raised to a power. |
| `FACT` | number | The factorial of a number. |
| `FACTDOUBLE` | number | The product of every second whole number from a number down. |
| `FLOOR.MATH` | number, [significance], [mode] | Rounds a number down to an integer or multiple, with a choice for negatives. |
| `FLOOR.PRECISE` | number, [significance] | Rounds a number down to a multiple, whatever its sign. |
| `GCD` | number1, [number2], … | The greatest common divisor. |
| `INT` | number | Rounds a number down to an integer. |
| `ISO.CEILING` | number, [significance] | Rounds a number up to a multiple, whatever its sign. |
| `LCM` | number1, [number2], … | The least common multiple. |
| `LN` | number | The natural logarithm of a number. |
| `LOG` | number, [base] | The logarithm of a number to a given base. |
| `LOG10` | number | The base-10 logarithm of a number. |
| `MDETERM` | array | The determinant of a square matrix. |
| `MINVERSE` | array | The inverse of a square matrix. |
| `MMULT` | array1, array2 | The matrix product of two arrays. |
| `MOD` | number, divisor | The remainder after division. |
| `MROUND` | number, multiple | Rounds a number to the nearest multiple. |
| `MULTINOMIAL` | number1, [number2], … | The factorial of a sum of numbers over the product of their factorials. |
| `MUNIT` | dimension | The identity matrix of a given size. |
| `ODD` | number | Rounds a number away from zero to an odd integer. |
| `PERCENTOF` | data\_subset, data\_all | The share of a total that a subset makes up. |
| `PI` |  | The value of pi. |
| `POWER` | number, power | A number raised to a power. |
| `PRODUCT` | number1, [number2], … | Multiplies the numbers. |
| `QUOTIENT` | numerator, denominator | The whole-number part of a division. |
| `RADIANS` | angle | Converts degrees to radians. |
| `RAND` |  | A random number from 0 up to 1. |
| `RANDARRAY` | [rows], [columns], [min], [max], [whole\_number] | An array of random numbers. |
| `RANDBETWEEN` | bottom, top | A random whole number between two numbers. |
| `ROMAN` | number, [form] | A number written as a Roman numeral. |
| `ROUND` | number, num\_digits | Rounds a number to a number of digits. |
| `ROUNDBAHTDOWN` | number | Amount of baht rounded down to 25 satang. Excel 365 gives #VALUE!, and so does zcel. |
| `ROUNDBAHTUP` | number | Amount of baht rounded up to 25 satang. Excel 365 gives #VALUE!, and so does zcel. |
| `ROUNDDOWN` | number, num\_digits | Rounds a number toward zero. |
| `ROUNDUP` | number, num\_digits | Rounds a number away from zero. |
| `SEC` | number | The secant of an angle in radians. |
| `SECH` | number | The hyperbolic secant of a number. |
| `SEQUENCE` | rows, [columns], [start], [step] | An array of numbers in sequence. |
| `SERIESSUM` | x, n, m, coefficients | The sum of a power series. |
| `SIGN` | number | 1, 0 or -1 for the sign of a number. |
| `SIN` | number | The sine of an angle in radians. |
| `SINH` | number | The hyperbolic sine of a number. |
| `SQRT` | number | The positive square root of a number. |
| `SQRTPI` | number | The square root of a number times pi. |
| `SUBTOTAL` | function\_num, ref1, [ref2], … | A summary such as a sum or count that leaves out other subtotals. |
| `SUM` | number1, [number2], … | Adds the numbers. |
| `SUMIF` | range, criteria, [sum\_range] | Adds the cells that meet one condition. |
| `SUMIFS` | sum\_range, criteria\_range1, criteria1, … | Adds the cells that meet every condition. |
| `SUMPRODUCT` | array1, [array2], … | The sum of the products of matching items in arrays. |
| `SUMSQ` | number1, [number2], … | The sum of the squares of the numbers. |
| `SUMX2MY2` | array\_x, array\_y | The sum of the differences of the squares of matching values. |
| `SUMX2PY2` | array\_x, array\_y | The sum of the sums of the squares of matching values. |
| `SUMXMY2` | array\_x, array\_y | The sum of the squares of the differences of matching values. |
| `TAN` | number | The tangent of an angle in radians. |
| `TANH` | number | The hyperbolic tangent of a number. |
| `TRUNC` | number, [num\_digits] | A number cut to an integer or to some digits, without rounding. |

## Statistical

| Function | Arguments | Description |
| --- | --- | --- |
| `AVEDEV` | number1, [number2], … | The mean of the absolute deviations of values from their mean. |
| `AVERAGE` | number1, [number2], … | The arithmetic mean of the numbers. |
| `AVERAGEA` | value1, [value2], … | The mean of the values, counting text as 0 and TRUE as 1. |
| `AVERAGEIF` | range, criteria, [average\_range] | The mean of the cells that meet one condition. |
| `AVERAGEIFS` | average\_range, criteria\_range1, criteria1, … | The mean of the cells that meet every condition. |
| `BETA.DIST` | x, alpha, beta, cumulative, [A], [B] | The beta distribution, cumulative or as a density. |
| `BETA.INV` | probability, alpha, beta, [A], [B] | The inverse of the cumulative beta distribution. |
| `BINOM.DIST` | number\_s, trials, probability\_s, cumulative | The binomial probability of a number of successes. |
| `BINOM.DIST.RANGE` | trials, probability\_s, number\_s, [number\_s2] | The binomial probability that the successes fall in a range. |
| `BINOM.INV` | trials, probability\_s, alpha | The fewest successes whose cumulative binomial probability reaches a criterion. |
| `CHISQ.DIST` | x, deg\_freedom, cumulative | The chi-squared distribution, cumulative or as a density. |
| `CHISQ.DIST.RT` | x, deg\_freedom | The right-tailed probability of the chi-squared distribution. |
| `CHISQ.INV` | probability, deg\_freedom | The inverse of the left-tailed chi-squared distribution. |
| `CHISQ.INV.RT` | probability, deg\_freedom | The inverse of the right-tailed chi-squared distribution. |
| `CHISQ.TEST` | actual\_range, expected\_range | The chi-squared test of independence on observed and expected values. |
| `CONFIDENCE.NORM` | alpha, standard\_dev, size | Half the width of a confidence interval for a mean, by the normal distribution. |
| `CONFIDENCE.T` | alpha, standard\_dev, size | Half the width of a confidence interval for a mean, by Student's t distribution. |
| `CORREL` | array1, array2 | The correlation coefficient of two data sets. |
| `COUNT` | value1, [value2], … | Counts the numbers among the values. |
| `COUNTA` | value1, [value2], … | Counts the values that are not empty. |
| `COUNTBLANK` | range | Counts the empty cells in a range. |
| `COUNTIF` | range, criteria | Counts the cells that meet one condition. |
| `COUNTIFS` | criteria\_range1, criteria1, … | Counts the cells that meet every condition. |
| `COVARIANCE.P` | array1, array2 | The population covariance of two data sets. |
| `COVARIANCE.S` | array1, array2 | The sample covariance of two data sets. |
| `DEVSQ` | number1, [number2], … | The sum of the squared deviations from the mean. |
| `EXPON.DIST` | x, lambda, cumulative | The exponential distribution. |
| `F.DIST` | x, deg\_freedom1, deg\_freedom2, cumulative | The F distribution, cumulative or as a density. |
| `F.DIST.RT` | x, deg\_freedom1, deg\_freedom2 | The right-tailed F distribution. |
| `F.INV` | probability, deg\_freedom1, deg\_freedom2 | The inverse of the left-tailed F distribution. |
| `F.INV.RT` | probability, deg\_freedom1, deg\_freedom2 | The inverse of the right-tailed F distribution. |
| `F.TEST` | array1, array2 | The two-tailed probability from an F-test on the variances of two data sets. |
| `FISHER` | x | The Fisher transformation. |
| `FISHERINV` | y | The inverse of the Fisher transformation. |
| `FORECAST` | x, known\_ys, known\_xs | A value predicted on a linear trend. |
| `FORECAST.ETS` | target\_date, values, timeline, [seasonality], [data\_completion], [aggregation] | A value predicted by exponential smoothing with a trend and a season. |
| `FORECAST.ETS.CONFINT` | target\_date, values, timeline, [confidence\_level], [seasonality], [data\_completion], [aggregation] | How far a value predicted by FORECAST.ETS may be off at a confidence. |
| `FORECAST.ETS.SEASONALITY` | values, timeline, [data\_completion], [aggregation] | The length of the repeating pattern FORECAST.ETS finds in a series. |
| `FORECAST.ETS.STAT` | values, timeline, statistic\_type, [seasonality], [data\_completion], [aggregation] | A statistic of the smoothing FORECAST.ETS fits to a series. |
| `FORECAST.LINEAR` | x, known\_ys, known\_xs | A value predicted on a linear trend. |
| `FREQUENCY` | data\_array, bins\_array | Counts how many values fall in each bin. |
| `GAMMA` | number | The gamma function. |
| `GAMMA.DIST` | x, alpha, beta, cumulative | The gamma distribution, cumulative or as a density. |
| `GAMMA.INV` | probability, alpha, beta | The inverse of the cumulative gamma distribution. |
| `GAMMALN` | number | The natural logarithm of the gamma function. |
| `GAMMALN.PRECISE` | number | The natural logarithm of the gamma function. |
| `GAUSS` | z | The chance that a standard normal value lies between the mean and z deviations from it. |
| `GEOMEAN` | number1, [number2], … | The geometric mean. |
| `GROWTH` | known\_ys, [known\_xs], [new\_xs], [const] | Values along an exponential trend fitted to known data. |
| `HARMEAN` | number1, [number2], … | The harmonic mean. |
| `HYPGEOM.DIST` | sample\_s, number\_sample, population\_s, number\_pop, cumulative | The hypergeometric distribution. |
| `INTERCEPT` | known\_ys, known\_xs | Where the linear regression line crosses the y-axis. |
| `KURT` | number1, [number2], … | The kurtosis of a data set. |
| `LARGE` | array, k | The k-th largest value. |
| `LINEST` | known\_ys, [known\_xs], [const], [stats] | Statistics of a straight line fitted to data by least squares. |
| `LOGEST` | known\_ys, [known\_xs], [const], [stats] | Statistics of an exponential curve fitted to data. |
| `LOGNORM.DIST` | x, mean, standard\_dev, cumulative | The lognormal distribution, cumulative or as a density. |
| `LOGNORM.INV` | probability, mean, standard\_dev | The inverse of the cumulative lognormal distribution. |
| `MAX` | number1, [number2], … | The largest number. |
| `MAXA` | value1, [value2], … | The largest value, counting text as 0 and TRUE as 1. |
| `MAXIFS` | max\_range, criteria\_range1, criteria1, … | The largest value among the cells that meet every condition. |
| `MEDIAN` | number1, [number2], … | The middle of the numbers. |
| `MIN` | number1, [number2], … | The smallest number. |
| `MINA` | value1, [value2], … | The smallest value, counting text as 0 and TRUE as 1. |
| `MINIFS` | min\_range, criteria\_range1, criteria1, … | The smallest value among the cells that meet every condition. |
| `MODE.MULT` | number1, [number2], … | Every most frequent value, as a column. |
| `MODE.SNGL` | number1, [number2], … | The most frequent value. |
| `NEGBINOM.DIST` | number\_f, number\_s, probability\_s, cumulative | The negative binomial distribution. |
| `NORM.DIST` | x, mean, standard\_dev, cumulative | The normal distribution, cumulative or as a density. |
| `NORM.INV` | probability, mean, standard\_dev | The inverse of the cumulative normal distribution. |
| `NORM.S.DIST` | z, cumulative | The standard normal distribution, cumulative or as a density. |
| `NORM.S.INV` | probability | The inverse of the cumulative standard normal distribution. |
| `PEARSON` | array1, array2 | The Pearson correlation coefficient. |
| `PERCENTILE.EXC` | array, k | The k-th percentile of the values, k between 0 and 1 exclusive. |
| `PERCENTILE.INC` | array, k | The k-th percentile of the values, k from 0 to 1 inclusive. |
| `PERCENTRANK.EXC` | array, x, [significance] | The rank of a value in a data set as a fraction, 0 to 1 exclusive. |
| `PERCENTRANK.INC` | array, x, [significance] | The rank of a value in a data set as a fraction, 0 to 1 inclusive. |
| `PERMUT` | number, number\_chosen | The number of ordered ways to choose items without repetition. |
| `PERMUTATIONA` | number, number\_chosen | The number of ordered ways to choose items with repetition. |
| `PHI` | x | The density of the standard normal distribution. |
| `POISSON.DIST` | x, mean, cumulative | The Poisson distribution. |
| `PROB` | x\_range, prob\_range, lower\_limit, [upper\_limit] | The chance that values in a range lie between limits. |
| `QUARTILE.EXC` | array, quart | A quartile of the values, by the exclusive method. |
| `QUARTILE.INC` | array, quart | A quartile of the values, by the inclusive method. |
| `RANK.AVG` | number, ref, [order] | The rank of a number in a list, ties taking their average rank. |
| `RANK.EQ` | number, ref, [order] | The rank of a number in a list, ties taking the top rank. |
| `RSQ` | known\_ys, known\_xs | The square of the Pearson correlation coefficient. |
| `SKEW` | number1, [number2], … | The skewness of a sample. |
| `SKEW.P` | number1, [number2], … | The skewness of a population. |
| `SLOPE` | known\_ys, known\_xs | The slope of the linear regression line. |
| `SMALL` | array, k | The k-th smallest value. |
| `STANDARDIZE` | x, mean, standard\_dev | A value normalised by a mean and standard deviation. |
| `STDEV.P` | number1, [number2], … | The standard deviation of a population. |
| `STDEV.S` | number1, [number2], … | The standard deviation of a sample. |
| `STDEVA` | value1, [value2], … | The standard deviation of a sample, counting text as 0 and TRUE as 1. |
| `STDEVPA` | value1, [value2], … | The standard deviation of a population, counting text as 0 and TRUE as 1. |
| `STEYX` | known\_ys, known\_xs | The standard error of the predicted y values of a regression. |
| `T.DIST` | x, deg\_freedom, cumulative | The left-tailed Student's t distribution. |
| `T.DIST.2T` | x, deg\_freedom | The two-tailed Student's t distribution. |
| `T.DIST.RT` | x, deg\_freedom | The right-tailed Student's t distribution. |
| `T.INV` | probability, deg\_freedom | The inverse of the left-tailed Student's t distribution. |
| `T.INV.2T` | probability, deg\_freedom | The inverse of the two-tailed Student's t distribution. |
| `T.TEST` | array1, array2, tails, type | The probability from a Student's t-test. |
| `TREND` | known\_ys, [known\_xs], [new\_xs], [const] | Values along a linear trend fitted to known data. |
| `TRIMMEAN` | array, percent | The mean of a data set with a share of its extremes left out. |
| `VAR.P` | number1, [number2], … | The variance of a population. |
| `VAR.S` | number1, [number2], … | The variance of a sample. |
| `VARA` | value1, [value2], … | The variance of a sample, counting text as 0 and TRUE as 1. |
| `VARPA` | value1, [value2], … | The variance of a population, counting text as 0 and TRUE as 1. |
| `WEIBULL.DIST` | x, alpha, beta, cumulative | The Weibull distribution. |
| `Z.TEST` | array, x, [sigma] | The one-tailed probability from a z-test. |

## Lookup & Reference

| Function | Arguments | Description |
| --- | --- | --- |
| `ADDRESS` | row\_num, column\_num, [abs\_num], [a1], [sheet\_text] | A cell reference, as text, built from a row and column number. |
| `ANCHORARRAY` | reference | The whole spilled range that starts at a cell, as A1# writes it. |
| `AREAS` | reference | Counts the areas in a reference. |
| `CHOOSE` | index\_num, value1, [value2], … | The value at a given position in the list of arguments. |
| `CHOOSECOLS` | array, col\_num1, [col\_num2], … | The chosen columns of an array. |
| `CHOOSEROWS` | array, row\_num1, [row\_num2], … | The chosen rows of an array. |
| `COLUMN` | [reference] | The column number of a reference. |
| `COLUMNS` | array | The number of columns in an array or reference. |
| `DROP` | array, rows, [columns] | An array without some rows or columns at its start or end. |
| `EXPAND` | array, rows, [columns], [pad\_with] | An array padded out to the given rows and columns. |
| `FILTER` | array, include, [if\_empty] | The rows or columns of an array that meet a condition. |
| `FORMULATEXT` | reference | The formula in a cell, as text. |
| `GETPIVOTDATA` | data\_field, pivot\_table, [field1], [item1], … | Returns the value a PivotTable shows for a value field and items of its fields. |
| `GROUPBY` | row\_fields, values, function, [field\_headers], [total\_depth], [sort\_order], [filter\_array], [field\_relationship] | Groups rows by fields and summarises the values of each group. |
| `HLOOKUP` | lookup\_value, table\_array, row\_index\_num, [range\_lookup] | Finds a value in a table's top row and returns one from the same column. |
| `HSTACK` | array1, [array2], … | Joins arrays side by side. |
| `HYPERLINK` | link\_location, [friendly\_name] | A link that opens a location, shown with optional friendly text. |
| `INDEX` | array, row\_num, [column\_num], [area\_num] | The value at a row and column of an array or reference. |
| `INDIRECT` | ref\_text, [a1] | The reference a text names. |
| `LOOKUP` | lookup\_value, lookup\_vector, [result\_vector] | Finds a value in one row or column and returns the one in the same place in another. |
| `MATCH` | lookup\_value, lookup\_array, [match\_type] | The position of a value in a row or column. |
| `OFFSET` | reference, rows, cols, [height], [width] | A reference moved a number of rows and columns from another. |
| `PIVOTBY` | row\_fields, col\_fields, values, function, [field\_headers], [row\_total\_depth], [row\_sort\_order], [col\_total\_depth], [col\_sort\_order], [filter\_array], [relative\_to] | Groups values by row and column fields and summarises each group. |
| `ROW` | [reference] | The row number of a reference. |
| `ROWS` | array | The number of rows in an array or reference. |
| `SINGLE` | value | One value from a range by implicit intersection, as @ writes it. |
| `SORT` | array, [sort\_index], [sort\_order], [by\_col] | An array sorted. |
| `SORTBY` | array, by\_array1, [sort\_order1], … | An array sorted by the values of other arrays. |
| `TAKE` | array, rows, [columns] | Rows or columns from the start or end of an array. |
| `TOCOL` | array, [ignore], [scan\_by\_column] | An array as one column. |
| `TOROW` | array, [ignore], [scan\_by\_column] | An array as one row. |
| `TRANSPOSE` | array | An array with its rows and columns swapped. |
| `TRIMRANGE` | range, [row\_trim\_mode], [col\_trim\_mode] | A range with its empty outer rows and columns trimmed off. |
| `UNIQUE` | array, [by\_col], [exactly\_once] | The distinct rows or columns of an array. |
| `VLOOKUP` | lookup\_value, table\_array, col\_index\_num, [range\_lookup] | Finds a value in a table's first column and returns one from the same row. |
| `VSTACK` | array1, [array2], … | Stacks arrays one above another. |
| `WRAPCOLS` | vector, wrap\_count, [pad\_with] | A row or column of values wrapped into columns of a given length. |
| `WRAPROWS` | vector, wrap\_count, [pad\_with] | A row or column of values wrapped into rows of a given length. |
| `XLOOKUP` | lookup\_value, lookup\_array, return\_array, [if\_not\_found], [match\_mode], [search\_mode] | Searches a range and returns the matching item of another, exact match by default. |
| `XMATCH` | lookup\_value, lookup\_array, [match\_mode], [search\_mode] | The position of a value in an array, with match and search modes. |

## Database

| Function | Arguments | Description |
| --- | --- | --- |
| `DAVERAGE` | database, field, criteria | The mean of a field over the records that match the criteria. |
| `DCOUNT` | database, field, criteria | Counts the numbers in a field over the records that match the criteria. |
| `DCOUNTA` | database, field, criteria | Counts the non-empty cells in a field over the records that match the criteria. |
| `DGET` | database, field, criteria | The value of a field in the one record that matches the criteria. |
| `DMAX` | database, field, criteria | The largest value of a field over the records that match the criteria. |
| `DMIN` | database, field, criteria | The smallest value of a field over the records that match the criteria. |
| `DPRODUCT` | database, field, criteria | Multiplies a field over the records that match the criteria. |
| `DSTDEV` | database, field, criteria | The sample standard deviation of a field over the records that match the criteria. |
| `DSTDEVP` | database, field, criteria | The population standard deviation of a field over the records that match the criteria. |
| `DSUM` | database, field, criteria | Adds a field over the records that match the criteria. |
| `DVAR` | database, field, criteria | The sample variance of a field over the records that match the criteria. |
| `DVARP` | database, field, criteria | The population variance of a field over the records that match the criteria. |

## Text

| Function | Arguments | Description |
| --- | --- | --- |
| `ARRAYTOTEXT` | array, [format] | An array turned into one piece of text. |
| `ASC` | text | Text as it is; Excel narrows full-width characters only in a double-byte language. |
| `BAHTTEXT` | number | Amount in Thai words, in baht and satang. |
| `CHAR` | number | The character with a given code number. |
| `CLEAN` | text | Text with its non-printing characters removed. |
| `CODE` | text | The code number of the first character of text. |
| `CONCAT` | text1, [text2], … | Joins the text of values and ranges. |
| `CONCATENATE` | text1, [text2], … | Joins text items into one. |
| `DBCS` | text | Text as it is; Excel widens half-width characters only in a double-byte language. |
| `DOLLAR` | number, [decimals] | A number formatted as currency text. |
| `EXACT` | text1, text2 | TRUE when two texts are the same, case included. |
| `FIND` | find\_text, within\_text, [start\_num] | Where one text starts inside another, case-sensitive. |
| `FINDB` | find\_text, within\_text, [start\_num] | Position of one text within another, case-sensitive, counted in bytes. |
| `FIXED` | number, [decimals], [no\_commas] | A number formatted as text with a fixed number of decimals. |
| `ISTHAIDIGIT` | text | Whether text starts with a Thai digit. Excel 365 gives #VALUE!, and so does zcel. |
| `LEFT` | text, [num\_chars] | The first characters of text. |
| `LEFTB` | text, [num\_bytes] | First characters of text; a character is one byte outside double-byte languages. |
| `LEN` | text | The number of characters in text. |
| `LENB` | text | Number of bytes in text; a character is one outside double-byte languages. |
| `LOWER` | text | Text in lower case. |
| `MID` | text, start\_num, num\_chars | Characters from the middle of text. |
| `MIDB` | text, start\_num, num\_bytes | Characters from the middle of text, by byte position and count. |
| `NUMBERVALUE` | text, [decimal\_separator], [group\_separator] | Converts text to a number, with the given separators. |
| `PHONETIC` | reference | Furigana of a cell's text; #N/A where the cell has none. |
| `PROPER` | text | Text with the first letter of each word in capitals. |
| `REGEXEXTRACT` | text, pattern, [return\_mode], [case\_sensitivity] | The text that matches a regular expression. |
| `REGEXREPLACE` | text, pattern, replacement, [occurrence], [case\_sensitivity] | Text with the matches of a regular expression replaced. |
| `REGEXTEST` | text, pattern, [case\_sensitivity] | TRUE when text matches a regular expression. |
| `REPLACE` | old\_text, start\_num, num\_chars, new\_text | Text with characters at a position replaced. |
| `REPLACEB` | old\_text, start\_num, num\_bytes, new\_text | Replaces part of text, by byte position and count, with other text. |
| `REPT` | text, number\_times | Text repeated a number of times. |
| `RIGHT` | text, [num\_chars] | The last characters of text. |
| `RIGHTB` | text, [num\_bytes] | Last characters of text; a character is one byte outside double-byte languages. |
| `SEARCH` | find\_text, within\_text, [start\_num] | Where one text starts inside another, ignoring case and allowing wildcards. |
| `SEARCHB` | find\_text, within\_text, [start\_num] | Position of one text within another, ignoring case, counted in bytes. |
| `SUBSTITUTE` | text, old\_text, new\_text, [instance\_num] | Text with occurrences of one text replaced by another. |
| `T` | value | The value when it is text, otherwise empty text. |
| `TEXT` | value, format\_text | A value formatted as text with a format code. |
| `TEXTAFTER` | text, delimiter, [instance\_num], [match\_mode], [match\_end], [if\_not\_found] | The text after a delimiter. |
| `TEXTBEFORE` | text, delimiter, [instance\_num], [match\_mode], [match\_end], [if\_not\_found] | The text before a delimiter. |
| `TEXTJOIN` | delimiter, ignore\_empty, text1, [text2], … | Joins text with a delimiter, optionally skipping empty values. |
| `TEXTSPLIT` | text, col\_delimiter, [row\_delimiter], [ignore\_empty], [match\_mode], [pad\_with] | Splits text into rows and columns at delimiters. |
| `THAIDIGIT` | text | Text with its digits as Thai digits. Excel 365 gives #VALUE!, and so does zcel. |
| `THAINUMSOUND` | number | Number in Thai words as spoken. Excel 365 gives #VALUE!, and so does zcel. |
| `THAINUMSTRING` | number | Number in Thai words. Excel 365 gives #VALUE!, and so does zcel. |
| `THAISTRINGLENGTH` | text | Length of Thai text in whole characters. Excel 365 gives #VALUE!, and so does zcel. |
| `TRIM` | text | Text with extra spaces removed, leaving single spaces between words. |
| `UNICHAR` | number | The Unicode character for a code point. |
| `UNICODE` | text | The code point of the first character of text. |
| `UPPER` | text | Text in upper case. |
| `USDOLLAR` | number, [decimals] | Number as text in dollars, with separators and the decimals given. |
| `VALUE` | text | Converts text that reads as a number to a number. |
| `VALUETOTEXT` | value, [format] | Any value as text. |

## Logical

| Function | Arguments | Description |
| --- | --- | --- |
| `AND` | logical1, [logical2], … | TRUE when every argument is TRUE. |
| `BYCOL` | array, lambda(column) | Applies a LAMBDA to each column of an array, one result per column. |
| `BYROW` | array, lambda(row) | Applies a LAMBDA to each row of an array, one result per row. |
| `FALSE` |  | The logical value FALSE. |
| `IF` | logical\_test, value\_if\_true, [value\_if\_false] | One value when a condition is TRUE and another when it is FALSE. |
| `IFERROR` | value, value\_if\_error | The value, or another when it is an error. |
| `IFNA` | value, value\_if\_na | The value, or another when it is #N/A. |
| `IFS` | logical\_test1, value\_if\_true1, … | The value for the first condition that is TRUE. |
| `LAMBDA` | [parameter1, parameter2, …,] calculation | A function made from parameters and a calculation. |
| `LET` | name1, name\_value1, [name2, name\_value2], …, calculation | Names values and uses the names in a calculation. |
| `MAKEARRAY` | rows, columns, lambda(row, column) | An array of a given size whose values a LAMBDA works out. |
| `MAP` | array1, [array2], …, lambda(value) | Applies a LAMBDA to each value of one or more arrays. |
| `NOT` | logical | The opposite of a logical value. |
| `OR` | logical1, [logical2], … | TRUE when any argument is TRUE. |
| `REDUCE` | [initial\_value], array, lambda(accumulator, value) | Folds an array into one value, applying a LAMBDA to an accumulator and each value. |
| `SCAN` | [initial\_value], array, lambda(accumulator, value) | Applies a LAMBDA to each value with an accumulator, returning every step. |
| `SWITCH` | expression, value1, result1, [default\_or\_value2], … | Compares a value with a list and returns the result for the first match. |
| `TRUE` |  | The logical value TRUE. |
| `XOR` | logical1, [logical2], … | TRUE when an odd number of arguments are TRUE. |

## Information

| Function | Arguments | Description |
| --- | --- | --- |
| `CELL` | info\_type, [reference] | Information about a cell's format, position or contents. |
| `ERROR.TYPE` | error\_val | A number for the kind of error a value is. |
| `INFO` | type\_text | Information about the environment zcel runs in. |
| `ISBLANK` | value | TRUE when the value is an empty cell. |
| `ISERR` | value | TRUE for any error but #N/A. |
| `ISERROR` | value | TRUE for any error. |
| `ISEVEN` | number | TRUE when the number is even. |
| `ISFORMULA` | reference | TRUE when the cell holds a formula. |
| `ISLOGICAL` | value | TRUE when the value is TRUE or FALSE. |
| `ISNA` | value | TRUE when the value is #N/A. |
| `ISNONTEXT` | value | TRUE when the value is not text. |
| `ISNUMBER` | value | TRUE when the value is a number. |
| `ISODD` | number | TRUE when the number is odd. |
| `ISOMITTED` | argument | TRUE when a LAMBDA's argument was left out. |
| `ISREF` | value | TRUE when the value is a reference. |
| `ISTEXT` | value | TRUE when the value is text. |
| `N` | value | A value converted to a number. |
| `NA` |  | The #N/A error value. |
| `SHEET` | [value] | The number of a sheet, or of the sheet a reference is on. |
| `SHEETS` | [reference] | The number of sheets in a reference or in the workbook. |
| `TYPE` | value | A number for the type of a value. |

## Engineering

| Function | Arguments | Description |
| --- | --- | --- |
| `BESSELI` | x, n | Modified Bessel function In(x), as Excel approximates it. |
| `BESSELJ` | x, n | Bessel function Jn(x), as Excel approximates it. |
| `BESSELK` | x, n | Modified Bessel function Kn(x), as Excel approximates it. |
| `BESSELY` | x, n | Bessel function Yn(x), as Excel approximates it. |
| `BIN2DEC` | number | Converts a binary number to decimal. |
| `BIN2HEX` | number, [places] | Converts a binary number to hexadecimal. |
| `BIN2OCT` | number, [places] | Converts a binary number to octal. |
| `BITAND` | number1, number2 | The bitwise AND of two numbers. |
| `BITLSHIFT` | number, shift\_amount | A number with its bits shifted left. |
| `BITOR` | number1, number2 | The bitwise OR of two numbers. |
| `BITRSHIFT` | number, shift\_amount | A number with its bits shifted right. |
| `BITXOR` | number1, number2 | The bitwise exclusive OR of two numbers. |
| `COMPLEX` | real\_num, i\_num, [suffix] | A complex number built from its real and imaginary parts. |
| `CONVERT` | number, from\_unit, to\_unit | Converts a number from one unit of measure to another. |
| `DEC2BIN` | number, [places] | Converts a decimal number to binary. |
| `DEC2HEX` | number, [places] | Converts a decimal number to hexadecimal. |
| `DEC2OCT` | number, [places] | Converts a decimal number to octal. |
| `DELTA` | number1, [number2] | 1 when two numbers are equal, otherwise 0. |
| `ERF` | lower\_limit, [upper\_limit] | The error function integrated between two limits. |
| `ERF.PRECISE` | x | The error function integrated from 0 to x. |
| `ERFC` | x | The complementary error function. |
| `ERFC.PRECISE` | x | The complementary error function. |
| `GESTEP` | number, [step] | 1 when a number is at least the step, otherwise 0. |
| `HEX2BIN` | number, [places] | Converts a hexadecimal number to binary. |
| `HEX2DEC` | number | Converts a hexadecimal number to decimal. |
| `HEX2OCT` | number, [places] | Converts a hexadecimal number to octal. |
| `IMABS` | inumber | The modulus of a complex number. |
| `IMAGINARY` | inumber | The imaginary part of a complex number. |
| `IMARGUMENT` | inumber | The angle, in radians, of a complex number. |
| `IMCONJUGATE` | inumber | The conjugate of a complex number. |
| `IMCOS` | inumber | The cosine of a complex number. |
| `IMCOSH` | inumber | The hyperbolic cosine of a complex number. |
| `IMCOT` | inumber | The cotangent of a complex number. |
| `IMCSC` | inumber | The cosecant of a complex number. |
| `IMCSCH` | inumber | The hyperbolic cosecant of a complex number. |
| `IMDIV` | inumber1, inumber2 | The quotient of two complex numbers. |
| `IMEXP` | inumber | e raised to a complex power. |
| `IMLN` | inumber | The natural logarithm of a complex number. |
| `IMLOG10` | inumber | The base-10 logarithm of a complex number. |
| `IMLOG2` | inumber | The base-2 logarithm of a complex number. |
| `IMPOWER` | inumber, number | A complex number raised to a power. |
| `IMPRODUCT` | inumber1, [inumber2], … | The product of complex numbers. |
| `IMREAL` | inumber | The real part of a complex number. |
| `IMSEC` | inumber | The secant of a complex number. |
| `IMSECH` | inumber | The hyperbolic secant of a complex number. |
| `IMSIN` | inumber | The sine of a complex number. |
| `IMSINH` | inumber | The hyperbolic sine of a complex number. |
| `IMSQRT` | inumber | The square root of a complex number. |
| `IMSUB` | inumber1, inumber2 | The difference of two complex numbers. |
| `IMSUM` | inumber1, [inumber2], … | The sum of complex numbers. |
| `IMTAN` | inumber | The tangent of a complex number. |
| `OCT2BIN` | number, [places] | Converts an octal number to binary. |
| `OCT2DEC` | number | Converts an octal number to decimal. |
| `OCT2HEX` | number, [places] | Converts an octal number to hexadecimal. |

## Compatibility

| Function | Arguments | Description |
| --- | --- | --- |
| `BETADIST` | x, alpha, beta, [A], [B] | The cumulative beta distribution. |
| `BETAINV` | probability, alpha, beta, [A], [B] | The inverse of the cumulative beta distribution. |
| `BINOMDIST` | number\_s, trials, probability\_s, cumulative | The binomial probability of a number of successes. |
| `CEILING` | number, significance | Rounds a number up to a multiple of significance. |
| `CHIDIST` | x, deg\_freedom | The right-tailed probability of the chi-squared distribution. |
| `CHIINV` | probability, deg\_freedom | The inverse of the right-tailed chi-squared distribution. |
| `CHITEST` | actual\_range, expected\_range | The chi-squared test of independence on observed and expected values. |
| `CONFIDENCE` | alpha, standard\_dev, size | Half the width of a confidence interval for a mean, by the normal distribution. |
| `COVAR` | array1, array2 | The population covariance of two data sets. |
| `CRITBINOM` | trials, probability\_s, alpha | The fewest successes whose cumulative binomial probability reaches a criterion. |
| `EXPONDIST` | x, lambda, cumulative | The exponential distribution. |
| `FDIST` | x, deg\_freedom1, deg\_freedom2 | The right-tailed F distribution. |
| `FINV` | probability, deg\_freedom1, deg\_freedom2 | The inverse of the right-tailed F distribution. |
| `FLOOR` | number, significance | Rounds a number toward zero to a multiple of significance. |
| `FTEST` | array1, array2 | The two-tailed probability from an F-test on the variances of two data sets. |
| `GAMMADIST` | x, alpha, beta, cumulative | The gamma distribution, cumulative or as a density. |
| `GAMMAINV` | probability, alpha, beta | The inverse of the cumulative gamma distribution. |
| `HYPGEOMDIST` | sample\_s, number\_sample, population\_s, number\_pop | The hypergeometric distribution. |
| `LOGINV` | probability, mean, standard\_dev | The inverse of the cumulative lognormal distribution. |
| `LOGNORMDIST` | x, mean, standard\_dev | The cumulative lognormal distribution. |
| `MODE` | number1, [number2], … | The most frequent value. |
| `NEGBINOMDIST` | number\_f, number\_s, probability\_s | The negative binomial distribution. |
| `NORMDIST` | x, mean, standard\_dev, cumulative | The normal distribution, cumulative or as a density. |
| `NORMINV` | probability, mean, standard\_dev | The inverse of the cumulative normal distribution. |
| `NORMSDIST` | z | The cumulative standard normal distribution. |
| `NORMSINV` | probability | The inverse of the cumulative standard normal distribution. |
| `PERCENTILE` | array, k | The k-th percentile of the values, k from 0 to 1 inclusive. |
| `PERCENTRANK` | array, x, [significance] | The rank of a value in a data set as a fraction, 0 to 1 inclusive. |
| `POISSON` | x, mean, cumulative | The Poisson distribution. |
| `QUARTILE` | array, quart | A quartile of the values, by the inclusive method. |
| `RANK` | number, ref, [order] | The rank of a number in a list. |
| `STDEV` | number1, [number2], … | The standard deviation of a sample. |
| `STDEVP` | number1, [number2], … | The standard deviation of a population. |
| `TDIST` | x, deg\_freedom, tails | Student's t distribution, one- or two-tailed. |
| `TINV` | probability, deg\_freedom | The inverse of the two-tailed Student's t distribution. |
| `TTEST` | array1, array2, tails, type | The probability from a Student's t-test. |
| `VAR` | number1, [number2], … | The variance of a sample. |
| `VARP` | number1, [number2], … | The variance of a population. |
| `WEIBULL` | x, alpha, beta, cumulative | The Weibull distribution. |
| `ZTEST` | array, x, [sigma] | The one-tailed probability from a z-test. |

## Web

| Function | Arguments | Description |
| --- | --- | --- |
| `ENCODEURL` | text | Text with the characters a URL cannot hold written as percent codes. |
| `FILTERXML` | xml, xpath | Values of the nodes an XPath expression selects from XML text. |
