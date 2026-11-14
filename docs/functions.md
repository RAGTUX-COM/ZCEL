# Supported functions

<!-- Generated from crates/zcel_core/src/formula by crates/zcel_core/tests/function_docs.rs; run `just docs` to update. -->

zcel evaluates the 479 worksheet functions below. Any other name called like a function evaluates to `#NAME?`, unless a defined name or a `LET` or `LAMBDA` parameter holds a `LAMBDA` of that name. Arguments in brackets are optional, and `…` means more may follow. Where Excel keeps an older name for compatibility (`STDEV` beside `STDEV.S`), both are listed. What still differs from Excel is on the [known limitations](limitations.md) page.

## A

| Function | Arguments |
| --- | --- |
| `ABS` | number |
| `ACCRINT` | issue, first\_interest, settlement, rate, par, frequency, [basis], [calc\_method] |
| `ACCRINTM` | issue, settlement, rate, par, [basis] |
| `ACOS` | number |
| `ACOSH` | number |
| `ACOT` | number |
| `ACOTH` | number |
| `ADDRESS` | row\_num, column\_num, [abs\_num], [a1], [sheet\_text] |
| `AGGREGATE` | function\_num, options, ref1, [ref2], … |
| `ANCHORARRAY` | value1 |
| `AND` | logical1, [logical2], … |
| `ARABIC` | text |
| `AREAS` | reference |
| `ARRAYTOTEXT` | array, [format] |
| `ASIN` | number |
| `ASINH` | number |
| `ATAN` | number |
| `ATAN2` | x\_num, y\_num |
| `ATANH` | number |
| `AVEDEV` | number1, [number2], … |
| `AVERAGE` | number1, [number2], … |
| `AVERAGEA` | number1, [number2], … |
| `AVERAGEIF` | range, criteria, [average\_range] |
| `AVERAGEIFS` | average\_range, criteria\_range1, criteria1, … |

## B

| Function | Arguments |
| --- | --- |
| `BASE` | number, radix, [min\_length] |
| `BETA.DIST` | x, alpha, beta, cumulative, [A], [B] |
| `BETA.INV` | probability, alpha, beta, [A], [B] |
| `BETADIST` | x, alpha, beta, [A], [B] |
| `BETAINV` | probability, alpha, beta, [A], [B] |
| `BIN2DEC` | number |
| `BIN2HEX` | number, [places] |
| `BIN2OCT` | number, [places] |
| `BINOM.DIST` | number\_s, trials, probability\_s, cumulative |
| `BINOM.DIST.RANGE` | trials, probability\_s, number\_s, [number\_s2] |
| `BINOM.INV` | trials, probability\_s, alpha |
| `BINOMDIST` | number\_s, trials, probability\_s, cumulative |
| `BITAND` | number1, number2 |
| `BITLSHIFT` | number, shift\_amount |
| `BITOR` | number1, number2 |
| `BITRSHIFT` | number, shift\_amount |
| `BITXOR` | number1, number2 |
| `BYCOL` | array, lambda(column) |
| `BYROW` | array, lambda(row) |

## C

| Function | Arguments |
| --- | --- |
| `CEILING` | number, significance |
| `CEILING.MATH` | number, [significance], [mode] |
| `CEILING.PRECISE` | number, [significance] |
| `CELL` | info\_type, [reference] |
| `CHAR` | number |
| `CHIDIST` | x, deg\_freedom |
| `CHIINV` | probability, deg\_freedom |
| `CHISQ.DIST` | x, deg\_freedom, cumulative |
| `CHISQ.DIST.RT` | x, deg\_freedom |
| `CHISQ.INV` | probability, deg\_freedom |
| `CHISQ.INV.RT` | probability, deg\_freedom |
| `CHISQ.TEST` | actual\_range, expected\_range |
| `CHITEST` | actual\_range, expected\_range |
| `CHOOSE` | index\_num, value1, [value2], … |
| `CHOOSECOLS` | array, col\_num1, [col\_num2], … |
| `CHOOSEROWS` | array, row\_num1, [row\_num2], … |
| `CLEAN` | text |
| `CODE` | text |
| `COLUMN` | [reference] |
| `COLUMNS` | array |
| `COMBIN` | number, number\_chosen |
| `COMBINA` | number, number\_chosen |
| `COMPLEX` | real\_num, i\_num, [suffix] |
| `CONCAT` | text1, [text2], … |
| `CONCATENATE` | text1, [text2], … |
| `CONFIDENCE` | alpha, standard\_dev, size |
| `CONFIDENCE.NORM` | alpha, standard\_dev, size |
| `CONFIDENCE.T` | alpha, standard\_dev, size |
| `CONVERT` | number, from\_unit, to\_unit |
| `CORREL` | array1, array2 |
| `COS` | number |
| `COSH` | number |
| `COT` | number |
| `COTH` | number |
| `COUNT` | number1, [number2], … |
| `COUNTA` | number1, [number2], … |
| `COUNTBLANK` | range |
| `COUNTIF` | range, criteria |
| `COUNTIFS` | criteria\_range1, criteria1, … |
| `COUPDAYBS` | settlement, maturity, frequency, [basis] |
| `COUPDAYS` | settlement, maturity, frequency, [basis] |
| `COUPDAYSNC` | settlement, maturity, frequency, [basis] |
| `COUPNCD` | settlement, maturity, frequency, [basis] |
| `COUPNUM` | settlement, maturity, frequency, [basis] |
| `COUPPCD` | settlement, maturity, frequency, [basis] |
| `COVAR` | array1, array2 |
| `COVARIANCE.P` | array1, array2 |
| `COVARIANCE.S` | array1, array2 |
| `CRITBINOM` | trials, probability\_s, alpha |
| `CSC` | number |
| `CSCH` | number |
| `CUMIPMT` | rate, nper, pv, start\_period, end\_period, type |
| `CUMPRINC` | rate, nper, pv, start\_period, end\_period, type |

## D

| Function | Arguments |
| --- | --- |
| `DATE` | year, month, day |
| `DATEDIF` | start\_date, end\_date, unit |
| `DATEVALUE` | text |
| `DAVERAGE` | database, field, criteria |
| `DAY` | serial\_number |
| `DAYS` | end\_date, start\_date |
| `DAYS360` | start\_date, end\_date, [method] |
| `DB` | cost, salvage, life, period, [month] |
| `DCOUNT` | database, field, criteria |
| `DCOUNTA` | database, field, criteria |
| `DDB` | cost, salvage, life, period, [factor] |
| `DEC2BIN` | number, [places] |
| `DEC2HEX` | number, [places] |
| `DEC2OCT` | number, [places] |
| `DECIMAL` | text, radix |
| `DEGREES` | angle |
| `DELTA` | number1, [number2] |
| `DEVSQ` | number1, [number2], … |
| `DGET` | database, field, criteria |
| `DISC` | settlement, maturity, pr, redemption, [basis] |
| `DMAX` | database, field, criteria |
| `DMIN` | database, field, criteria |
| `DOLLAR` | number, [decimals] |
| `DOLLARDE` | fractional\_dollar, fraction |
| `DOLLARFR` | fractional\_dollar, fraction |
| `DPRODUCT` | database, field, criteria |
| `DROP` | array, rows, [columns] |
| `DSTDEV` | database, field, criteria |
| `DSTDEVP` | database, field, criteria |
| `DSUM` | database, field, criteria |
| `DURATION` | settlement, maturity, coupon, yld, frequency, [basis] |
| `DVAR` | database, field, criteria |
| `DVARP` | database, field, criteria |

## E

| Function | Arguments |
| --- | --- |
| `EDATE` | start\_date, months |
| `EFFECT` | nominal\_rate, npery |
| `EOMONTH` | start\_date, months |
| `ERF` | lower\_limit, [upper\_limit] |
| `ERF.PRECISE` | x |
| `ERFC` | x |
| `ERFC.PRECISE` | x |
| `ERROR.TYPE` | value |
| `EVEN` | number |
| `EXACT` | text1, text2 |
| `EXP` | number |
| `EXPAND` | array, rows, [columns], [pad\_with] |
| `EXPON.DIST` | x, lambda, cumulative |
| `EXPONDIST` | x, lambda, cumulative |

## F

| Function | Arguments |
| --- | --- |
| `F.DIST` | x, deg\_freedom1, deg\_freedom2, cumulative |
| `F.DIST.RT` | x, deg\_freedom1, deg\_freedom2 |
| `F.INV` | probability, deg\_freedom1, deg\_freedom2 |
| `F.INV.RT` | probability, deg\_freedom1, deg\_freedom2 |
| `F.TEST` | array1, array2 |
| `FACT` | number |
| `FALSE` |  |
| `FDIST` | x, deg\_freedom1, deg\_freedom2 |
| `FILTER` | array, include, [if\_empty] |
| `FIND` | find\_text, within\_text, [start\_num] |
| `FINV` | probability, deg\_freedom1, deg\_freedom2 |
| `FISHER` | x |
| `FISHERINV` | y |
| `FIXED` | number, [decimals], [no\_commas] |
| `FLOOR` | number, significance |
| `FLOOR.MATH` | number, [significance], [mode] |
| `FLOOR.PRECISE` | number, [significance] |
| `FORECAST` | x, known\_ys, known\_xs |
| `FORECAST.LINEAR` | x, known\_ys, known\_xs |
| `FORMULATEXT` | reference |
| `FREQUENCY` | data\_array, bins\_array |
| `FTEST` | array1, array2 |
| `FV` | rate, nper, pmt, [pv], [type] |
| `FVSCHEDULE` | principal, schedule |

## G

| Function | Arguments |
| --- | --- |
| `GAMMA` | number |
| `GAMMA.DIST` | x, alpha, beta, cumulative |
| `GAMMA.INV` | probability, alpha, beta |
| `GAMMADIST` | x, alpha, beta, cumulative |
| `GAMMAINV` | probability, alpha, beta |
| `GAMMALN` | number |
| `GAMMALN.PRECISE` | number |
| `GAUSS` | z |
| `GCD` | number1, [number2], … |
| `GEOMEAN` | number1, [number2], … |
| `GESTEP` | number, [step] |
| `GROUPBY` | row\_fields, values, function, [field\_headers], [total\_depth], [sort\_order], [filter\_array], [field\_relationship] |
| `GROWTH` | known\_ys, [known\_xs], [new\_xs], [const] |

## H

| Function | Arguments |
| --- | --- |
| `HARMEAN` | number1, [number2], … |
| `HEX2BIN` | number, [places] |
| `HEX2DEC` | number |
| `HEX2OCT` | number, [places] |
| `HLOOKUP` | lookup\_value, table\_array, row\_index\_num, [range\_lookup] |
| `HOUR` | serial\_number |
| `HSTACK` | array1, [array2], … |
| `HYPERLINK` | link\_location, [friendly\_name] |
| `HYPGEOM.DIST` | sample\_s, number\_sample, population\_s, number\_pop, cumulative |
| `HYPGEOMDIST` | sample\_s, number\_sample, population\_s, number\_pop |

## I

| Function | Arguments |
| --- | --- |
| `IF` | logical\_test, [value\_if\_true], [value\_if\_false] |
| `IFERROR` | value, value\_if\_error |
| `IFNA` | value, value\_if\_na |
| `IFS` | logical\_test1, value\_if\_true1, … |
| `IMABS` | inumber |
| `IMAGINARY` | inumber |
| `IMARGUMENT` | inumber |
| `IMCONJUGATE` | inumber |
| `IMCOS` | inumber |
| `IMCOSH` | inumber |
| `IMCOT` | inumber |
| `IMCSC` | inumber |
| `IMCSCH` | inumber |
| `IMDIV` | inumber1, inumber2 |
| `IMEXP` | inumber |
| `IMLN` | inumber |
| `IMLOG10` | inumber |
| `IMLOG2` | inumber |
| `IMPOWER` | inumber, number |
| `IMPRODUCT` | inumber1, [inumber2], … |
| `IMREAL` | inumber |
| `IMSEC` | inumber |
| `IMSECH` | inumber |
| `IMSIN` | inumber |
| `IMSINH` | inumber |
| `IMSQRT` | inumber |
| `IMSUB` | inumber1, inumber2 |
| `IMSUM` | inumber1, [inumber2], … |
| `IMTAN` | inumber |
| `INDEX` | array, row\_num, [column\_num], [area\_num] |
| `INDIRECT` | ref\_text, [a1] |
| `INFO` | type\_text |
| `INT` | number |
| `INTERCEPT` | known\_ys, known\_xs |
| `INTRATE` | settlement, maturity, investment, redemption, [basis] |
| `IPMT` | rate, per, nper, pv, [fv], [type] |
| `IRR` | values, [guess] |
| `ISBLANK` | value |
| `ISERR` | value |
| `ISERROR` | value |
| `ISEVEN` | value |
| `ISFORMULA` | value |
| `ISLOGICAL` | value |
| `ISNA` | value |
| `ISNONTEXT` | value |
| `ISNUMBER` | value |
| `ISODD` | value |
| `ISOMITTED` | argument |
| `ISOWEEKNUM` | serial\_number |
| `ISPMT` | rate, per, nper, pv |
| `ISREF` | value |
| `ISTEXT` | value |

## K

| Function | Arguments |
| --- | --- |
| `KURT` | number1, [number2], … |

## L

| Function | Arguments |
| --- | --- |
| `LAMBDA` | [parameter1, parameter2, …,] calculation |
| `LARGE` | array, k |
| `LCM` | number1, [number2], … |
| `LEFT` | text, [num\_chars] |
| `LEN` | text |
| `LET` | name1, name\_value1, [name2, name\_value2], …, calculation |
| `LINEST` | known\_ys, [known\_xs], [const], [stats] |
| `LN` | number |
| `LOG` | number, [base] |
| `LOG10` | number |
| `LOGEST` | known\_ys, [known\_xs], [const], [stats] |
| `LOGINV` | probability, mean, standard\_dev |
| `LOGNORM.DIST` | x, mean, standard\_dev, cumulative |
| `LOGNORM.INV` | probability, mean, standard\_dev |
| `LOGNORMDIST` | x, mean, standard\_dev |
| `LOOKUP` | lookup\_value, lookup\_vector, [result\_vector] |
| `LOWER` | text |

## M

| Function | Arguments |
| --- | --- |
| `MAKEARRAY` | rows, columns, lambda(row, column) |
| `MAP` | array1, [array2], …, lambda(value) |
| `MATCH` | lookup\_value, lookup\_array, [match\_type] |
| `MAX` | number1, [number2], … |
| `MAXA` | number1, [number2], … |
| `MAXIFS` | max\_range, criteria\_range1, criteria1, … |
| `MDETERM` | array |
| `MDURATION` | settlement, maturity, coupon, yld, frequency, [basis] |
| `MEDIAN` | number1, [number2], … |
| `MID` | text, start\_num, num\_chars |
| `MIN` | number1, [number2], … |
| `MINA` | number1, [number2], … |
| `MINIFS` | min\_range, criteria\_range1, criteria1, … |
| `MINUTE` | serial\_number |
| `MINVERSE` | array |
| `MIRR` | values, finance\_rate, reinvest\_rate |
| `MMULT` | array1, array2 |
| `MOD` | number, divisor |
| `MODE` | number1, [number2], … |
| `MODE.MULT` | number1, [number2], … |
| `MODE.SNGL` | number1, [number2], … |
| `MONTH` | serial\_number |
| `MROUND` | number, multiple |
| `MUNIT` | dimension |

## N

| Function | Arguments |
| --- | --- |
| `N` | value |
| `NA` |  |
| `NEGBINOM.DIST` | number\_f, number\_s, probability\_s, cumulative |
| `NEGBINOMDIST` | number\_f, number\_s, probability\_s |
| `NETWORKDAYS` | start\_date, end\_date, [holidays] |
| `NETWORKDAYS.INTL` | start\_date, end\_date, [weekend], [holidays] |
| `NOMINAL` | effect\_rate, npery |
| `NORM.DIST` | x, mean, standard\_dev, cumulative |
| `NORM.INV` | probability, mean, standard\_dev |
| `NORM.S.DIST` | z, cumulative |
| `NORM.S.INV` | probability |
| `NORMDIST` | x, mean, standard\_dev, cumulative |
| `NORMINV` | probability, mean, standard\_dev |
| `NORMSDIST` | z |
| `NORMSINV` | probability |
| `NOT` | logical |
| `NOW` |  |
| `NPER` | rate, pmt, pv, [fv], [type] |
| `NPV` | rate, value1, [value2], … |
| `NUMBERVALUE` | text, [decimal\_separator], [group\_separator] |

## O

| Function | Arguments |
| --- | --- |
| `OCT2BIN` | number, [places] |
| `OCT2DEC` | number |
| `OCT2HEX` | number, [places] |
| `ODD` | number |
| `ODDFPRICE` | settlement, maturity, issue, first\_coupon, rate, yld, redemption, frequency, [basis] |
| `ODDFYIELD` | settlement, maturity, issue, first\_coupon, rate, pr, redemption, frequency, [basis] |
| `ODDLPRICE` | settlement, maturity, last\_interest, rate, yld, redemption, frequency, [basis] |
| `ODDLYIELD` | settlement, maturity, last\_interest, rate, pr, redemption, frequency, [basis] |
| `OFFSET` | reference, rows, cols, [height], [width] |
| `OR` | logical1, [logical2], … |

## P

| Function | Arguments |
| --- | --- |
| `PDURATION` | rate, pv, fv |
| `PEARSON` | array1, array2 |
| `PERCENTILE` | array, k |
| `PERCENTILE.EXC` | array, k |
| `PERCENTILE.INC` | array, k |
| `PERCENTOF` | data\_subset, data\_all |
| `PERCENTRANK` | array, x, [significance] |
| `PERCENTRANK.EXC` | array, x, [significance] |
| `PERCENTRANK.INC` | array, x, [significance] |
| `PERMUT` | number, number\_chosen |
| `PERMUTATIONA` | number, number\_chosen |
| `PHI` | x |
| `PI` |  |
| `PIVOTBY` | row\_fields, col\_fields, values, function, [field\_headers], [row\_total\_depth], [row\_sort\_order], [col\_total\_depth], [col\_sort\_order], [filter\_array], [relative\_to] |
| `PMT` | rate, nper, pv, [fv], [type] |
| `POISSON` | x, mean, cumulative |
| `POISSON.DIST` | x, mean, cumulative |
| `POWER` | number, power |
| `PPMT` | rate, per, nper, pv, [fv], [type] |
| `PRICE` | settlement, maturity, rate, yld, redemption, frequency, [basis] |
| `PRICEDISC` | settlement, maturity, discount, redemption, [basis] |
| `PRICEMAT` | settlement, maturity, issue, rate, yld, [basis] |
| `PROB` | x\_range, prob\_range, lower\_limit, [upper\_limit] |
| `PRODUCT` | number1, [number2], … |
| `PROPER` | text |
| `PV` | rate, nper, pmt, [fv], [type] |

## Q

| Function | Arguments |
| --- | --- |
| `QUARTILE` | array, quart |
| `QUARTILE.EXC` | array, quart |
| `QUARTILE.INC` | array, quart |
| `QUOTIENT` | numerator, denominator |

## R

| Function | Arguments |
| --- | --- |
| `RADIANS` | angle |
| `RAND` |  |
| `RANDARRAY` | [rows], [columns], [min], [max], [whole\_number] |
| `RANDBETWEEN` | bottom, top |
| `RANK` | number, ref, [order] |
| `RANK.AVG` | number, ref, [order] |
| `RANK.EQ` | number, ref, [order] |
| `RATE` | nper, pmt, pv, [fv], [type], [guess] |
| `RECEIVED` | settlement, maturity, investment, discount, [basis] |
| `REDUCE` | [initial\_value], array, lambda(accumulator, value) |
| `REGEXEXTRACT` | text, pattern, [return\_mode], [case\_sensitivity] |
| `REGEXREPLACE` | text, pattern, replacement, [occurrence], [case\_sensitivity] |
| `REGEXTEST` | text, pattern, [case\_sensitivity] |
| `REPLACE` | old\_text, start\_num, num\_chars, new\_text |
| `REPT` | text, number\_times |
| `RIGHT` | text, [num\_chars] |
| `ROMAN` | number, [form] |
| `ROUND` | number, num\_digits |
| `ROUNDDOWN` | number, num\_digits |
| `ROUNDUP` | number, num\_digits |
| `ROW` | [reference] |
| `ROWS` | array |
| `RRI` | nper, pv, fv |
| `RSQ` | known\_ys, known\_xs |

## S

| Function | Arguments |
| --- | --- |
| `SCAN` | [initial\_value], array, lambda(accumulator, value) |
| `SEARCH` | find\_text, within\_text, [start\_num] |
| `SEC` | number |
| `SECH` | number |
| `SECOND` | serial\_number |
| `SEQUENCE` | rows, [columns], [start], [step] |
| `SERIESSUM` | x, n, m, coefficients |
| `SHEET` | [value] |
| `SHEETS` | [reference] |
| `SIGN` | number |
| `SIN` | number |
| `SINGLE` | value1 |
| `SINH` | number |
| `SKEW` | number1, [number2], … |
| `SKEW.P` | number1, [number2], … |
| `SLN` | cost, salvage, life |
| `SLOPE` | known\_ys, known\_xs |
| `SMALL` | array, k |
| `SORT` | array, [sort\_index], [sort\_order], [by\_col] |
| `SORTBY` | array, by\_array1, [sort\_order1], … |
| `SQRT` | number |
| `SQRTPI` | number |
| `STANDARDIZE` | x, mean, standard\_dev |
| `STDEV` | number1, [number2], … |
| `STDEV.P` | number1, [number2], … |
| `STDEV.S` | number1, [number2], … |
| `STDEVA` | number1, [number2], … |
| `STDEVP` | number1, [number2], … |
| `STDEVPA` | number1, [number2], … |
| `STEYX` | known\_ys, known\_xs |
| `SUBSTITUTE` | text, old\_text, new\_text, [instance\_num] |
| `SUBTOTAL` | function\_num, ref1, [ref2], … |
| `SUM` | number1, [number2], … |
| `SUMIF` | range, criteria, [sum\_range] |
| `SUMIFS` | sum\_range, criteria\_range1, criteria1, … |
| `SUMPRODUCT` | array1, [array2], … |
| `SUMSQ` | number1, [number2], … |
| `SUMX2MY2` | array\_x, array\_y |
| `SUMX2PY2` | array\_x, array\_y |
| `SUMXMY2` | array\_x, array\_y |
| `SWITCH` | expression, value1, result1, [default\_or\_value2], … |
| `SYD` | cost, salvage, life, per |

## T

| Function | Arguments |
| --- | --- |
| `T` | text |
| `T.DIST` | x, deg\_freedom, cumulative |
| `T.DIST.2T` | x, deg\_freedom |
| `T.DIST.RT` | x, deg\_freedom |
| `T.INV` | probability, deg\_freedom |
| `T.INV.2T` | probability, deg\_freedom |
| `T.TEST` | array1, array2, tails, type |
| `TAKE` | array, rows, [columns] |
| `TAN` | number |
| `TANH` | number |
| `TBILLEQ` | settlement, maturity, pr |
| `TBILLPRICE` | settlement, maturity, discount |
| `TBILLYIELD` | settlement, maturity, pr |
| `TDIST` | x, deg\_freedom, tails |
| `TEXT` | value, format\_text |
| `TEXTAFTER` | text, delimiter, [instance\_num], [match\_mode], [match\_end], [if\_not\_found] |
| `TEXTBEFORE` | text, delimiter, [instance\_num], [match\_mode], [match\_end], [if\_not\_found] |
| `TEXTJOIN` | delimiter, ignore\_empty, text1, [text2], … |
| `TEXTSPLIT` | text, col\_delimiter, [row\_delimiter], [ignore\_empty], [match\_mode], [pad\_with] |
| `TIME` | hour, minute, second |
| `TIMEVALUE` | text |
| `TINV` | probability, deg\_freedom |
| `TOCOL` | array, [ignore], [scan\_by\_column] |
| `TODAY` |  |
| `TOROW` | array, [ignore], [scan\_by\_column] |
| `TRANSPOSE` | array |
| `TREND` | known\_ys, [known\_xs], [new\_xs], [const] |
| `TRIM` | text |
| `TRIMMEAN` | array, percent |
| `TRIMRANGE` | range, [row\_trim\_mode], [col\_trim\_mode] |
| `TRUE` |  |
| `TRUNC` | number, [num\_digits] |
| `TTEST` | array1, array2, tails, type |
| `TYPE` | value |

## U

| Function | Arguments |
| --- | --- |
| `UNICHAR` | number |
| `UNICODE` | text |
| `UNIQUE` | array, [by\_col], [exactly\_once] |
| `UPPER` | text |

## V

| Function | Arguments |
| --- | --- |
| `VALUE` | text |
| `VALUETOTEXT` | value, [format] |
| `VAR` | number1, [number2], … |
| `VAR.P` | number1, [number2], … |
| `VAR.S` | number1, [number2], … |
| `VARA` | number1, [number2], … |
| `VARP` | number1, [number2], … |
| `VARPA` | number1, [number2], … |
| `VDB` | cost, salvage, life, start\_period, end\_period, [factor], [no\_switch] |
| `VLOOKUP` | lookup\_value, table\_array, col\_index\_num, [range\_lookup] |
| `VSTACK` | array1, [array2], … |

## W

| Function | Arguments |
| --- | --- |
| `WEEKDAY` | serial\_number, [return\_type] |
| `WEEKNUM` | serial\_number, [return\_type] |
| `WEIBULL` | x, alpha, beta, cumulative |
| `WEIBULL.DIST` | x, alpha, beta, cumulative |
| `WORKDAY` | start\_date, days, [holidays] |
| `WORKDAY.INTL` | start\_date, days, [weekend], [holidays] |
| `WRAPCOLS` | vector, wrap\_count, [pad\_with] |
| `WRAPROWS` | vector, wrap\_count, [pad\_with] |

## X

| Function | Arguments |
| --- | --- |
| `XIRR` | values, dates, [guess] |
| `XLOOKUP` | lookup\_value, lookup\_array, return\_array, [if\_not\_found], [match\_mode], [search\_mode] |
| `XMATCH` | lookup\_value, lookup\_array, [match\_mode], [search\_mode] |
| `XNPV` | rate, values, dates |
| `XOR` | logical1, [logical2], … |

## Y

| Function | Arguments |
| --- | --- |
| `YEAR` | serial\_number |
| `YEARFRAC` | start\_date, end\_date, [basis] |
| `YIELD` | settlement, maturity, rate, pr, redemption, frequency, [basis] |
| `YIELDDISC` | settlement, maturity, pr, redemption, [basis] |
| `YIELDMAT` | settlement, maturity, issue, rate, pr, [basis] |

## Z

| Function | Arguments |
| --- | --- |
| `Z.TEST` | array, x, [sigma] |
| `ZTEST` | array, x, [sigma] |
