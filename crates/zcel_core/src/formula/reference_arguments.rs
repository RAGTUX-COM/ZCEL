//! Arguments that take a reference and nothing else: Excel refuses
//! `=COUNTIF({1,2},1)` and `=DSUM(5,1,A1:A2)` as they are typed, rather
//! than show an error. reference-arguments.txt holds what Excel said of
//! every function.

use super::{CellError, Expr, FormulaError, UnaryOp, formula_error};

/// Whether the `n`th argument of `name`, counted from 1, takes only a
/// reference.
fn only_reference(name: &str, n: usize) -> bool {
    match name {
        "SUBTOTAL" => n >= 2,
        "AGGREGATE" => n >= 5,
        "SUMIF" | "AVERAGEIF" => n == 1 || n == 3,
        "SUMIFS" | "AVERAGEIFS" | "MAXIFS" | "MINIFS" => n == 1 || n.is_multiple_of(2),
        "COUNTIFS" => n % 2 == 1,
        "RANK" | "RANK.EQ" | "RANK.AVG" | "CELL" => n == 2,
        "COUNTIF" | "COUNTBLANK" | "AREAS" | "COLUMN" | "ROW" | "OFFSET" | "FORMULATEXT"
        | "ISFORMULA" | "PHONETIC" | "DAVERAGE" | "DCOUNT" | "DCOUNTA" | "DGET" | "DMAX"
        | "DMIN" | "DPRODUCT" | "DSTDEV" | "DSTDEVP" | "DSUM" | "DVAR" | "DVARP" => n == 1,
        _ => false,
    }
}

/// Whether an expression may give a reference. An omitted argument is
/// left to the function, which knows whether it can do without.
pub(super) fn may_be_reference(expr: &Expr) -> bool {
    match expr {
        Expr::Number(_) | Expr::Text(_) | Expr::Bool(_) | Expr::Array(_) | Expr::Binary(..) => {
            false
        }
        Expr::Error(e) => *e == CellError::Ref,
        Expr::Unary(op, _) => *op == UnaryOp::Plus,
        // A function not known to zcel may be a LAMBDA with a name.
        Expr::Call(name, _) => {
            matches!(
                name.as_str(),
                "CHOOSE"
                    | "DROP"
                    | "IF"
                    | "IFS"
                    | "INDEX"
                    | "INDIRECT"
                    | "LET"
                    | "OFFSET"
                    | "REDUCE"
                    | "SINGLE"
                    | "SWITCH"
                    | "TAKE"
                    | "TRIMRANGE"
                    | "XLOOKUP"
            ) || super::function_info(name.as_str()).is_none()
        }
        _ => true,
    }
}

/// Refuses a formula with something else where Excel takes a reference.
pub(crate) fn check_references(expr: &Expr) -> Result<(), FormulaError> {
    match expr {
        Expr::Call(name, args) => {
            for (i, arg) in args.iter().enumerate() {
                if only_reference(name.as_str(), i + 1) && !may_be_reference(arg) {
                    let message = format!("Argument {} of {} must be cells", i + 1, name.as_str());
                    return Err(formula_error(message, 0));
                }
            }
            args.iter().try_for_each(check_references)
        }
        Expr::Unary(_, e) => check_references(e),
        Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
            check_references(l)?;
            check_references(r)
        }
        Expr::Union(parts) => parts.iter().try_for_each(check_references),
        Expr::Apply(callee, args) => {
            check_references(callee)?;
            args.iter().try_for_each(check_references)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::{FnName, parse};

    fn refused(src: &str) -> bool {
        check_references(&parse(src).unwrap()).is_err()
    }

    #[test]
    fn the_arguments_are_those_excel_refuses_other_things_in() {
        let file = include_str!("reference-arguments.txt");
        let (only, makes) = file.split_once("---\n").unwrap();
        for line in only.lines() {
            let mut parts = line.split(' ');
            let name = parts.next().unwrap();
            let places: Vec<usize> = parts.map(|n| n.parse().unwrap()).collect();
            // Excel was asked about six, or as many as docs/functions.md
            // names and one more.
            let most = *places.last().unwrap();
            let known: Vec<usize> = (1..=most).filter(|&n| only_reference(name, n)).collect();
            assert_eq!(known, places, "{name}");
        }
        for name in makes.lines().filter(|n| *n != "LAMBDA") {
            let call = Expr::Call(FnName::new(name), Box::new([]));
            assert!(may_be_reference(&call), "{name}");
        }
        assert!(refused("ROW(SORT(A1:A2))"));
    }

    #[test]
    fn what_may_be_a_reference_is_taken() {
        for taken in [
            "DSUM(list,2,J1:J2)",
            "DSUM((G1:H2),2,J1:J2)",
            "DSUM(LET(a,G1:H2,a),2,J1:J2)",
            "DSUM(LAMBDA(a,a)(G1:H2),2,J1:J2)",
            "DSUM(@G1:H2,2,J1:J2)",
            "DSUM(#REF!,2,J1:J2)",
            "DSUM(G1:H2,2,{\"Key\";\"a\"})",
            "SUM(5,{1,2})",
            "COUNTIF(A1#,1)",
            "COUNTIF(A1:INDEX(B:B,3),1)",
        ] {
            assert!(!refused(taken), "{taken}");
        }
        for not in [
            "DSUM({\"Key\";1},1,J1:J2)",
            "DSUM(G1:H2+0,2,J1:J2)",
            "DSUM(-G1:H2,2,J1:J2)",
            "1+IF(A1,COUNTIF({1,2},1))",
            "SUMIFS(A1:A2,B1:B2,1,{1},2)",
        ] {
            assert!(refused(not), "{not}");
        }
    }

    /// Excel's values over COM, 2026-12-24. A name for an array is taken
    /// as it is typed too, and refused only when it is worked out.
    #[test]
    fn a_spilled_reference_and_a_name_are_taken_and_read_as_excel_does() {
        let mut book = crate::Book::new();
        let s = book.first_sheet();
        let at = |a1: &str| a1.parse::<crate::CellRef>().unwrap();
        for (cell, input) in [
            ("A1", "={\"Kind\",\"N\";\"a\",1;\"b\",2;\"a\",3}"),
            ("D1", "=SEQUENCE(4)"),
            ("G1", "Kind"),
            ("G2", "a"),
        ] {
            book.set_input(s, at(cell), input).unwrap();
        }
        for (name, refers) in [
            ("Data", "Sheet1!$A$1:$B$4"),
            ("Nums", "Sheet1!$D$1:$D$4"),
            ("Spilt", "Sheet1!$D$1#"),
            ("Arr", "{1;2;3;4}"),
        ] {
            book.define_name(name, None, refers).unwrap();
        }
        for (formula, shown) in [
            ("=COUNTIF(D1#,\">2\")", "2"),
            ("=COUNTIF(Nums,\">2\")", "2"),
            ("=COUNTIF(Spilt,\">2\")", "2"),
            ("=SUMIF(D1#,\">2\")", "7"),
            ("=SUMIF(Nums,\">2\",D1#)", "7"),
            ("=SUM(ROW(D1#))", "10"),
            ("=SUM(ROW(Nums))", "10"),
            ("=DSUM(A1#,\"N\",G1:G2)", "4"),
            ("=DSUM(Data,\"N\",G1:G2)", "4"),
            ("=DCOUNT(A1#,\"N\",G1:G2)", "2"),
            ("=DCOUNT(Data,\"N\",G1:G2)", "2"),
            ("=COUNTIF(Arr,\">2\")", "#VALUE!"),
        ] {
            assert!(book.set_input(s, at("J1"), formula).is_ok(), "{formula}");
            assert_eq!(
                book.display(s, at("J1")).unwrap_or_default(),
                shown,
                "{formula}"
            );
        }
        let refused = book.set_input(s, at("J1"), "=COUNTIF({1;2;3;4},\">2\")");
        assert!(refused.is_err());
    }
}
