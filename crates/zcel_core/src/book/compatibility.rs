//! What earlier versions of Excel lose of a workbook: what File > Info >
//! Check Compatibility lists. The features, the versions each is lost in
//! and how they are counted were read from Excel 365's own checker over a
//! workbook with one of each (2026-12-24); the wording is zcel's.

use std::collections::BTreeMap;

use super::{Book, DrawingKind};
use crate::formula::Expr;
use crate::{CellRange, CellRef, ConditionalRule, Criteria, Rule, SheetId};

/// An earlier version of Excel, oldest first. Files of 97 to 2003 are the
/// older format, `.xls`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExcelVersion {
    V2003,
    V2007,
    V2010,
    V2013,
    V2016,
    V2019,
}

impl ExcelVersion {
    pub const ALL: [Self; 6] = [
        Self::V2003,
        Self::V2007,
        Self::V2010,
        Self::V2013,
        Self::V2016,
        Self::V2019,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::V2003 => "Excel 97-2003",
            Self::V2007 => "Excel 2007",
            Self::V2010 => "Excel 2010",
            Self::V2013 => "Excel 2013",
            Self::V2016 => "Excel 2016",
            Self::V2019 => "Excel 2019",
        }
    }
}

/// A feature some earlier version does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CompatFeature {
    BeyondGrid,
    Nesting,
    Arguments,
    TableReferences,
    /// Functions of the version after the one given, the last without them.
    Functions(ExcelVersion),
    ManyConditions,
    OverlappingConditions,
    ConditionTypes,
    ConditionsGoOn,
    ListsElsewhere,
    Sparklines,
    Slicers,
    NewCharts,
    Spills,
    Threads,
    ColorFilters,
    TableStyles,
    PivotStyles,
    PivotTables,
    PageHeaders,
}

impl CompatFeature {
    /// The last version that does not have the feature.
    pub fn until(self) -> ExcelVersion {
        match self {
            Self::Functions(version) => version,
            Self::ListsElsewhere | Self::Sparklines | Self::Slicers => ExcelVersion::V2007,
            Self::NewCharts => ExcelVersion::V2013,
            Self::Spills | Self::Threads => ExcelVersion::V2019,
            _ => ExcelVersion::V2003,
        }
    }

    /// Whether something is lost that the workbook does, rather than how
    /// it looks.
    pub fn is_significant(self) -> bool {
        self < Self::ColorFilters
    }

    /// What becomes of it, in a sentence or two.
    pub fn summary(self) -> &'static str {
        match self {
            Self::BeyondGrid => {
                "Cells hold data past column IV or row 65,536, where the older format ends. They \
                 are not saved in it, and formulas that refer to them give #REF!."
            }
            Self::Nesting => {
                "Formulas nest functions more than seven levels deep. In the older format they \
                 become #VALUE!."
            }
            Self::Arguments => {
                "Formulas give a function more than 30 arguments. In the older format they \
                 become #VALUE!."
            }
            Self::TableReferences => {
                "Formulas refer to tables by name. The older format has cell references instead."
            }
            Self::Functions(_) => {
                "Formulas use functions these versions do not have. When recalculated there they \
                 give #NAME?."
            }
            Self::ManyConditions => {
                "Cells have more than three conditional formats. Only the first three show."
            }
            Self::OverlappingConditions => {
                "Conditional formats of different ranges overlap. Not all of them are worked out \
                 for the cells they share, which can look different."
            }
            Self::ConditionTypes => {
                "Conditional formats draw data bars, colour scales or icon sets, which do not show."
            }
            Self::ConditionsGoOn => {
                "Conditional formats have Stop If True off. The first condition that is true \
                 stops the others all the same."
            }
            Self::ListsElsewhere => {
                "Data validation rules refer to another sheet. The older format does not save \
                 them, and Excel 2007 does not apply them."
            }
            Self::Sparklines => "Cells hold sparklines, which do not show.",
            Self::Slicers => "Slicers filter tables or PivotTables. They do not work.",
            Self::NewCharts => {
                "Charts are of a kind these versions do not have, such as a treemap or a \
                 waterfall. They do not show."
            }
            Self::Spills => {
                "Formulas spill into the cells beside them. They become array formulas of a fixed \
                 size."
            }
            Self::Threads => "Cells have threaded comments, which do not show as conversations.",
            Self::ColorFilters => {
                "Rows are filtered by colour. They stay hidden, but the filter does not show as \
                 it is."
            }
            Self::TableStyles => "Tables have a table style, which does not show.",
            Self::PivotStyles => "PivotTables have a PivotTable style, which does not show.",
            Self::PivotTables => "PivotTables do not work; they show as they are.",
            Self::PageHeaders => {
                "Sheets have a header or footer of their own for the first or for even pages, \
                 which is not printed."
            }
        }
    }
}

/// A feature a sheet uses, and how often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompatIssue {
    pub feature: CompatFeature,
    pub sheet: SheetId,
    /// Where it is used first, for a feature that is in cells.
    pub at: Option<CellRef>,
    pub count: usize,
}

/// The last version without the function `name`; `None` for one every
/// version has.
pub fn function_missing_until(name: &str) -> Option<ExcelVersion> {
    const V2003: &str = "IFERROR COUNTIFS SUMIFS AVERAGEIF AVERAGEIFS CUBEKPIMEMBER CUBEMEMBER \
         CUBEMEMBERPROPERTY CUBERANKEDMEMBER CUBESET CUBESETCOUNT CUBEVALUE";
    const V2007: &str = "AGGREGATE BETA.DIST BETA.INV BINOM.DIST BINOM.INV CEILING.PRECISE \
         CHISQ.DIST CHISQ.DIST.RT CHISQ.INV CHISQ.INV.RT CHISQ.TEST CONFIDENCE.NORM CONFIDENCE.T \
         COVARIANCE.P COVARIANCE.S ERF.PRECISE ERFC.PRECISE EXPON.DIST F.DIST F.DIST.RT F.INV \
         F.INV.RT F.TEST FLOOR.PRECISE GAMMA.DIST GAMMA.INV GAMMALN.PRECISE HYPGEOM.DIST \
         ISO.CEILING LOGNORM.DIST LOGNORM.INV MODE.MULT MODE.SNGL NEGBINOM.DIST NETWORKDAYS.INTL \
         NORM.DIST NORM.INV NORM.S.DIST NORM.S.INV PERCENTILE.EXC PERCENTILE.INC PERCENTRANK.EXC \
         PERCENTRANK.INC POISSON.DIST QUARTILE.EXC QUARTILE.INC RANK.AVG RANK.EQ STDEV.P STDEV.S \
         T.DIST T.DIST.2T T.DIST.RT T.INV T.INV.2T T.TEST VAR.P VAR.S WEIBULL.DIST WORKDAY.INTL \
         Z.TEST";
    const V2010: &str = "ACOT ACOTH ARABIC BASE BINOM.DIST.RANGE BITAND BITLSHIFT BITOR BITRSHIFT \
         BITXOR CEILING.MATH COMBINA COT COTH CSC CSCH DAYS DECIMAL ENCODEURL FILTERXML \
         FLOOR.MATH FORMULATEXT GAMMA GAUSS IFNA IMCOSH IMCOT IMCSC IMCSCH IMSEC IMSECH IMSINH \
         IMTAN ISFORMULA ISOWEEKNUM MUNIT NUMBERVALUE PDURATION PERMUTATIONA PHI RRI SEC SECH \
         SHEET SHEETS SKEW.P UNICHAR UNICODE WEBSERVICE XOR";
    const V2013: &str = "FORECAST.ETS FORECAST.ETS.CONFINT FORECAST.ETS.SEASONALITY \
         FORECAST.ETS.STAT FORECAST.LINEAR";
    const V2016: &str = "CONCAT IFS MAXIFS MINIFS SWITCH TEXTJOIN";
    const V2019: &str = "ANCHORARRAY ARRAYTOTEXT BYCOL BYROW CHOOSECOLS CHOOSEROWS DETECTLANGUAGE \
         DROP EXPAND FILTER GROUPBY HSTACK IMAGE ISOMITTED LAMBDA LET MAKEARRAY MAP PERCENTOF \
         PIVOTBY RANDARRAY REDUCE REGEXEXTRACT REGEXREPLACE REGEXTEST SCAN SEQUENCE SINGLE SORT \
         SORTBY STOCKHISTORY TAKE TEXTAFTER TEXTBEFORE TEXTSPLIT TOCOL TOROW TRANSLATE TRIMRANGE \
         UNIQUE VALUETOTEXT VSTACK WRAPCOLS WRAPROWS XLOOKUP XMATCH";
    [V2003, V2007, V2010, V2013, V2016, V2019]
        .iter()
        .zip(ExcelVersion::ALL)
        .find(|(names, _)| names.split_whitespace().any(|n| n == name))
        .map(|(_, version)| version)
}

/// What a formula's tree has that a version lacks.
#[derive(Default)]
struct Used {
    functions: Vec<ExcelVersion>,
    deepest: usize,
    most_arguments: usize,
    tables: bool,
}

impl Used {
    fn look(&mut self, expr: &Expr, depth: usize) {
        match expr {
            Expr::Call(name, args) => {
                self.deepest = self.deepest.max(depth + 1);
                self.most_arguments = self.most_arguments.max(args.len());
                self.functions.extend(function_missing_until(name));
                args.iter().for_each(|e| self.look(e, depth + 1));
            }
            Expr::Apply(callee, args) => {
                self.look(callee, depth);
                args.iter().for_each(|e| self.look(e, depth));
            }
            Expr::Union(args) => args.iter().for_each(|e| self.look(e, depth)),
            Expr::Unary(_, e) => self.look(e, depth),
            Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                self.look(l, depth);
                self.look(r, depth);
            }
            Expr::Spill(..) => self.functions.push(ExcelVersion::V2019),
            Expr::Structured(_) => self.tables = true,
            _ => {}
        }
    }
}

/// The counts of one sheet.
#[derive(Default)]
struct Counts(BTreeMap<CompatFeature, (Option<CellRef>, usize)>);

impl Counts {
    fn add(&mut self, feature: CompatFeature, at: Option<CellRef>) {
        self.0.entry(feature).or_insert((at, 0)).1 += 1;
    }
}

impl Book {
    /// What each sheet uses that some earlier version of Excel lacks: the
    /// significant losses first, each feature sheet by sheet.
    pub fn compatibility_issues(&self) -> Vec<CompatIssue> {
        let mut out: Vec<CompatIssue> = self
            .sheet_ids()
            .into_iter()
            .flat_map(|sheet| {
                let mut counts = Counts::default();
                self.count_cells(sheet, &mut counts);
                self.count_conditions(sheet, &mut counts);
                self.count_objects(sheet, &mut counts);
                counts
                    .0
                    .into_iter()
                    .map(move |(feature, (at, count))| CompatIssue {
                        feature,
                        sheet,
                        at,
                        count,
                    })
            })
            .collect();
        // Stable, so a feature's sheets stay in their order.
        out.sort_by_key(|issue| issue.feature);
        out
    }

    fn count_cells(&self, sheet: SheetId, counts: &mut Counts) {
        use CompatFeature as F;
        let Some(grid) = self.grid(sheet) else {
            return;
        };
        for (at, cell) in grid.cells.iter() {
            if at.row >= 1 << 16 || at.col >= 1 << 8 {
                counts.add(F::BeyondGrid, Some(at));
            }
            let Some(formula) = cell.formula() else {
                continue;
            };
            let mut used = Used::default();
            used.look(&formula.expr(), 0);
            // The outermost call and seven levels in it.
            if used.deepest > 8 {
                counts.add(F::Nesting, Some(at));
            }
            if used.most_arguments > 30 {
                counts.add(F::Arguments, Some(at));
            }
            if used.tables {
                counts.add(F::TableReferences, Some(at));
            }
            used.functions.sort_unstable();
            used.functions.dedup();
            for version in used.functions {
                counts.add(F::Functions(version), Some(at));
            }
        }
        for area in self.spill_areas(sheet) {
            // A Ctrl+Shift+Enter array has been there all along.
            if self.fixed_array(sheet, area.start).is_none() {
                counts.add(F::Spills, Some(area.start));
            }
        }
    }

    fn count_conditions(&self, sheet: SheetId, counts: &mut Counts) {
        use CompatFeature as F;
        let rules = self.conditional_rules(sheet);
        let first = |rule: &ConditionalRule| rule.ranges.first().map(|r| r.start);
        for rule in rules {
            if matches!(
                rule.rule,
                Rule::ColorScale(_) | Rule::DataBar(_) | Rule::IconSet(_) | Rule::ForeignX14(_)
            ) {
                counts.add(F::ConditionTypes, first(rule));
            } else if !rule.stop_if_true {
                counts.add(F::ConditionsGoOn, first(rule));
            }
        }
        // The ranges with rules, each once, with how many it has.
        let mut areas: Vec<(&[CellRange], usize)> = Vec::new();
        for rule in rules {
            match areas.iter_mut().find(|(ranges, _)| *ranges == rule.ranges) {
                Some((_, n)) => *n += 1,
                None => areas.push((&rule.ranges, 1)),
            }
        }
        for (i, (ranges, n)) in areas.iter().enumerate() {
            let at = ranges.first().map(|r| r.start);
            if *n > 3 {
                counts.add(F::ManyConditions, at);
            }
            for (others, _) in &areas[..i] {
                let shared = ranges
                    .iter()
                    .flat_map(|a| others.iter().map(|b| a.intersection(b)))
                    .find_map(|shared| shared);
                if let Some(shared) = shared {
                    counts.add(F::OverlappingConditions, Some(shared.start));
                }
            }
        }
    }

    fn count_objects(&self, sheet: SheetId, counts: &mut Counts) {
        use CompatFeature as F;
        for rule in self.validations(sheet) {
            let v = rule.validation();
            if v.formula1.contains('!') || v.formula2.contains('!') {
                counts.add(F::ListsElsewhere, Some(rule.anchor()));
            }
        }
        let mut seen = std::collections::HashSet::new();
        for group in self.sparkline_groups_in(sheet, CellRange::rows_span(0, crate::MAX_ROWS - 1)) {
            let at = group.sparklines.first().map(|s| s.at);
            if seen.insert(at) {
                counts.add(F::Sparklines, at);
            }
        }
        for drawing in self.drawings(sheet) {
            let xml = drawing.source.as_ref().map_or("", |(xml, _)| xml);
            if matches!(
                drawing.kind,
                DrawingKind::Slicer(_) | DrawingKind::Timeline(_)
            ) {
                counts.add(F::Slicers, None);
            }
            if !matches!(drawing.kind, DrawingKind::Other(_)) {
                continue;
            }
            // The fallback older versions show is an ordinary shape; the
            // choice beside it says what the thing is.
            if xml.contains("/slicer\"") || xml.contains("/timeslicer\"") {
                counts.add(F::Slicers, None);
            } else if xml.contains("/chartex\"") {
                counts.add(F::NewCharts, None);
            }
        }
        for (at, note) in self.notes(sheet).into_iter().flatten() {
            if note.threaded {
                counts.add(F::Threads, Some(*at));
            }
        }
        let tables = || self.tables().iter().filter(|t| t.sheet == sheet);
        let filters = self
            .auto_filter(sheet)
            .into_iter()
            .chain(tables().filter_map(|t| t.filter.as_ref()));
        for filter in filters {
            for (col, column) in &filter.columns {
                if matches!(
                    column.criteria,
                    Some(Criteria::Color { .. } | Criteria::Icon { .. })
                ) {
                    let at = CellRef::new(filter.range.start.row, *col);
                    counts.add(F::ColorFilters, Some(at));
                }
            }
        }
        for table in tables() {
            if table.style.as_ref().is_some_and(|s| !s.name.is_empty()) {
                counts.add(F::TableStyles, Some(table.range.start));
            }
        }
        for pivot in self.pivot_tables().iter().filter(|p| p.sheet == sheet) {
            counts.add(F::PivotTables, Some(pivot.range.start));
            if pivot.style.name.as_ref().is_some_and(|n| !n.is_empty()) {
                counts.add(F::PivotStyles, Some(pivot.range.start));
            }
        }
        let pages = &self.page_setup(sheet).header_footer;
        if pages.different_first || pages.different_odd_even {
            counts.add(F::PageHeaders, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StylePatch;
    use crate::conditional::Comparison;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// What Excel's checker counted of a workbook with these formulas.
    #[test]
    fn formulas_are_counted_as_excel_counts_them() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let long = format!(
            "=SUM({})",
            (1..=35)
                .map(|n| format!("C{n}"))
                .collect::<Vec<_>>()
                .join(",")
        );
        for (cell, input) in [
            ("IW1", "1"),
            ("A65537", "2"),
            ("A1", "=IFERROR(1/0,2)"),
            ("A2", "=SUMIFS(B1:B3,C1:C3,1)"),
            ("A3", "=XLOOKUP(1,B1:B3,C1:C3)"),
            ("A4", "=STDEV.S(B1:B3)"),
            ("A5", "=NUMBERVALUE(\"1\")"),
            (
                "A6",
                "=IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,1)))))))))",
            ),
            (
                "A7",
                "=IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,IF(1,1))))))))+SUM(1)",
            ),
            ("A8", &long),
            ("E1", "=SEQUENCE(3)"),
        ] {
            book.apply(&[(s, at(cell), input.to_owned())]);
        }
        let found: Vec<(CompatFeature, usize, Option<CellRef>)> = book
            .compatibility_issues()
            .iter()
            .map(|i| (i.feature, i.count, i.at))
            .collect();
        use CompatFeature as F;
        assert_eq!(
            found,
            [
                (F::BeyondGrid, 2, Some(at("IW1"))),
                (F::Nesting, 1, Some(at("A6"))),
                (F::Arguments, 1, Some(at("A8"))),
                (F::Functions(ExcelVersion::V2003), 2, Some(at("A1"))),
                (F::Functions(ExcelVersion::V2007), 1, Some(at("A4"))),
                (F::Functions(ExcelVersion::V2010), 1, Some(at("A5"))),
                (F::Functions(ExcelVersion::V2019), 2, Some(at("E1"))),
                (F::Spills, 1, Some(at("E1"))),
            ]
        );
    }

    #[test]
    fn conditions_are_counted_by_the_ranges_they_cover() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let range = |a: &str, b: &str| vec![CellRange::new(at(a), at(b))];
        let equal = |n: u32| Rule::CellIs {
            op: Comparison::Equal,
            value: n.to_string(),
            second: None,
        };
        let mut rules: Vec<ConditionalRule> = (0..4)
            .map(|n| ConditionalRule::new(range("D1", "D9"), equal(n), StylePatch::default()))
            .collect();
        let mut stops = ConditionalRule::new(range("D5", "F6"), equal(1), StylePatch::default());
        stops.stop_if_true = true;
        rules.push(stops);
        book.set_conditional_rules(s, rules);
        let found: Vec<(CompatFeature, usize)> = book
            .compatibility_issues()
            .iter()
            .map(|i| (i.feature, i.count))
            .collect();
        use CompatFeature as F;
        assert_eq!(
            found,
            [
                (F::ManyConditions, 1),
                (F::OverlappingConditions, 1),
                (F::ConditionsGoOn, 4),
            ]
        );
    }

    #[test]
    fn every_function_named_is_one_zcel_knows_and_new_ones_are_the_last() {
        assert_eq!(function_missing_until("SUM"), None);
        for (name, version) in [
            ("AVERAGEIFS", ExcelVersion::V2003),
            ("T.DIST.2T", ExcelVersion::V2007),
            ("XOR", ExcelVersion::V2010),
            ("FORECAST.ETS", ExcelVersion::V2013),
            ("TEXTJOIN", ExcelVersion::V2016),
            ("LET", ExcelVersion::V2019),
        ] {
            assert_eq!(function_missing_until(name), Some(version), "{name}");
        }
        assert_eq!(
            CompatFeature::Threads.until().label(),
            "Excel 2019",
            "threads came after it"
        );
        assert!(CompatFeature::Threads.is_significant());
        assert!(!CompatFeature::TableStyles.is_significant());
    }
}
