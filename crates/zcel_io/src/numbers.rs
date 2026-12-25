//! Numbers as the text a workbook's parts have them in. Excel refuses a
//! file with a very large or very small one written out in all its digits.

/// `n` as Excel writes it: a decimal, or a number and its power of ten
/// from 1E+16 on and where that is shorter below one. Of the digits there
/// are as many as it takes to read the same number back, where Excel
/// always goes to seventeen.
pub(crate) fn text(n: f64) -> String {
    if n == 0. {
        // Also of the negative zero, which Excel does not have.
        return "0".to_owned();
    }
    let size = n.abs();
    // A hundredth and more is never shorter with a power of ten.
    if (0.01..1e16).contains(&size) {
        return n.to_string();
    }
    let power = format!("{n:E}");
    if size >= 1e16 {
        return power.replace('E', "E+");
    }
    if size < 1e-6 {
        return power;
    }
    let plain = n.to_string();
    if power.len() < plain.len() {
        power
    } else {
        plain
    }
}

/// A worksheet part with the numbers of its cells as [`text`] has them,
/// where the writer spelt a large or small one out; `None` when there are
/// none.
pub(crate) fn shorten(xml: &str) -> Option<String> {
    const OPEN: &str = "<v>";
    let mut out = String::new();
    let mut done = 0;
    for (at, _) in xml.match_indices(OPEN) {
        let start = at + OPEN.len();
        let Some(len) = xml[start..].find('<') else {
            break;
        };
        let value = &xml[start..start + len];
        let digits = value.trim_start_matches('-');
        if digits.len() <= 16 && !digits.starts_with("0.000") && value != "-0" {
            continue;
        }
        // The value of a cell with a type is no number.
        let cell = xml[..at].rfind("<c ").map_or("", |cell| &xml[cell..at]);
        let tag = cell.find('>').map_or(cell, |end| &cell[..end]);
        if tag.contains(" t=\"") {
            continue;
        }
        let Some(short) = value.parse().ok().map(text).filter(|s| s != value) else {
            continue;
        };
        out.push_str(&xml[done..start]);
        out.push_str(&short);
        done = start + len;
    }
    (done > 0).then(|| out + &xml[done..])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first of each is the number, the second what Excel 365 has in
    /// `<v>`, but for digits it writes past those that are needed.
    #[test]
    fn numbers_are_written_as_excel_writes_them() {
        for (n, expected) in [
            (0., "0"),
            (-0., "0"),
            (1e300, "1E+300"),
            (-1e300, "-1E+300"),
            (1e-300, "1E-300"),
            (1e15, "1000000000000000"),
            (1e16, "1E+16"),
            (123_456_789_012_345_678., "1.2345678901234568E+17"),
            (0.1 + 0.2, "0.30000000000000004"),
            (f64::MAX, "1.7976931348623157E+308"),
            (f64::MIN, "-1.7976931348623157E+308"),
            (f64::MIN_POSITIVE, "2.2250738585072014E-308"),
            (5e-324, "5E-324"),
            (0.0001, "1E-4"),
            (0.00001, "1E-5"),
            (0.05, "0.05"),
            (1_234_567.891, "1234567.891"),
        ] {
            assert_eq!(text(n), expected);
            assert_eq!(text(n).parse::<f64>().unwrap(), n);
        }
    }

    #[test]
    fn only_the_numbers_of_cells_are_shortened() {
        let long = format!("1{}", "0".repeat(300));
        let small = format!("0.{}1", "0".repeat(299));
        let xml = |large: &str, small: &str| {
            format!(
                r#"<c r="A1"><v>{large}</v></c><c r="B1" s="2"><f>A1</f><v>{small}</v></c><c r="C1" t="str"><f>"x"</f><v>{long}</v></c><c r="D1"><v>1.5</v></c>"#
            )
        };
        let short = shorten(&xml(&long, &small));
        assert_eq!(short.as_deref(), Some(xml("1E+300", "1E-300").as_str()));
        assert_eq!(shorten(&short.unwrap()), None);
    }
}
