//! Data tables in a worksheet part: the `<f t="dataTable">` on the first
//! cell of a table's results, which names the results (`ref`) and the
//! input cells (`r1`, `r2`), says whether the table has two inputs
//! (`dt2D`) or which one (`dtr`: the row's), and whether an input cell
//! has been deleted (`del1`, `del2`).
//!
//! The results are written as the values they hold, by the writer; the
//! formula element is put on the first of them afterwards.

use zcel_core::{CellRange, CellRef, DataTable, DataTableInput};

/// The data table a `<f t="dataTable">` with these attributes declares.
pub(crate) fn from_attributes<'a>(
    attributes: impl Iterator<Item = (&'a str, &'a str)>,
) -> Option<DataTable> {
    let (mut range, mut two, mut by_row) = (None, false, false);
    let (mut r1, mut r2, mut del1, mut del2) = (None, None, false, false);
    let flag = |v: &str| v == "1" || v == "true";
    let cell = |v: &str| v.replace('$', "").parse::<CellRef>().ok();
    for (key, value) in attributes {
        match key {
            "ref" => {
                let (a, b) = value.split_once(':').unwrap_or((value, value));
                range = cell(a).zip(cell(b)).map(|(a, b)| CellRange::new(a, b));
            }
            "dt2D" => two = flag(value),
            "dtr" => by_row = flag(value),
            "r1" => r1 = cell(value),
            "r2" => r2 = cell(value),
            "del1" => del1 = flag(value),
            "del2" => del2 = flag(value),
            _ => {}
        }
    }
    let input = |cell: Option<CellRef>, deleted| cell.map(|cell| DataTableInput { cell, deleted });
    let (first, second) = (input(r1, del1), input(r2, del2));
    let (row_input, col_input) = match (two, by_row) {
        (true, _) => (first, second),
        (false, true) => (first, None),
        (false, false) => (None, first),
    };
    Some(DataTable {
        range: range?,
        row_input,
        col_input,
    })
}

/// The `<f>` element of `table`, or nothing for a table with no input.
fn formula(table: &DataTable) -> Option<String> {
    let (two, by_row, first, second) = match (table.row_input, table.col_input) {
        (Some(row), Some(col)) => (true, true, row, Some(col)),
        (Some(row), None) => (false, true, row, None),
        (None, Some(col)) => (false, false, col, None),
        (None, None) => return None,
    };
    let mut f = format!(
        r#"<f t="dataTable" ref="{}:{}" dt2D="{}" dtr="{}""#,
        table.range.start,
        table.range.end,
        u8::from(two),
        u8::from(by_row),
    );
    if first.deleted {
        f.push_str(r#" del1="1""#);
    }
    if second.is_some_and(|s| s.deleted) {
        f.push_str(r#" del2="1""#);
    }
    f.push_str(&format!(r#" r1="{}""#, first.cell));
    if let Some(second) = second {
        f.push_str(&format!(r#" r2="{}""#, second.cell));
    }
    f.push_str("/>");
    Some(f)
}

/// A generated worksheet part with each of `tables` declared on the
/// first cell of its results.
pub(crate) fn write(xml: &str, tables: &[DataTable]) -> String {
    let mut xml = xml.to_owned();
    for table in tables {
        if let Some(f) = formula(table) {
            xml = with_formula(&xml, table.range.start, &f);
        }
    }
    xml
}

/// Where the start tag beginning at `start` ends: the index of its `>`,
/// and whether the element is empty (`/>`).
fn tag_end(xml: &str, start: usize) -> Option<(usize, bool)> {
    let close = start + xml[start..].find('>')?;
    Some((close, xml[..close].ends_with('/')))
}

/// The part with the element `f` in the cell `at`, which is made, with
/// its row, when the part has none.
fn with_formula(xml: &str, at: CellRef, f: &str) -> String {
    let splice = |from: usize, to: usize, text: &str| {
        let mut out = String::with_capacity(xml.len() + text.len());
        out.push_str(&xml[..from]);
        out.push_str(text);
        out.push_str(&xml[to..]);
        out
    };
    let new_cell = format!(r#"<c r="{at}">{f}</c>"#);
    if let Some(start) = xml.find(&format!(r#"<c r="{at}""#)) {
        let Some((close, empty)) = tag_end(xml, start) else {
            return xml.to_owned();
        };
        if empty {
            let tag = &xml[start..close - 1];
            return splice(start, close + 1, &format!("{tag}>{f}</c>"));
        }
        // A cell that holds a formula keeps it.
        if xml[close + 1..].starts_with("<f") {
            return xml.to_owned();
        }
        return splice(close + 1, close + 1, f);
    }
    let row = at.row + 1;
    if let Some(start) = xml.find(&format!(r#"<row r="{row}""#)) {
        let Some((close, empty)) = tag_end(xml, start) else {
            return xml.to_owned();
        };
        if empty {
            let tag = &xml[start..close - 1];
            return splice(start, close + 1, &format!("{tag}>{new_cell}</row>"));
        }
        // Before the first cell of the row that is further right.
        let end = close + 1 + xml[close + 1..].find("</row>").unwrap_or(0);
        let mut from = close + 1;
        while let Some(found) = xml[from..end].find("<c r=\"") {
            let cell = from + found;
            let name = cell + "<c r=\"".len();
            let len = xml[name..].find('"').unwrap_or(0);
            let col = xml[name..name + len].parse::<CellRef>().map(|c| c.col);
            if col.is_ok_and(|col| col > at.col) {
                return splice(cell, cell, &new_cell);
            }
            from = name;
        }
        return splice(end, end, &new_cell);
    }
    let new_row = format!(r#"<row r="{row}">{new_cell}</row>"#);
    if let Some(start) = xml.find("<sheetData/>") {
        let data = format!("<sheetData>{new_row}</sheetData>");
        return splice(start, start + "<sheetData/>".len(), &data);
    }
    let Some(end) = xml.find("</sheetData>") else {
        return xml.to_owned();
    };
    // Before the first row that is further down.
    let mut from = xml.find("<sheetData").unwrap_or(0);
    while let Some(found) = xml[from..end].find("<row r=\"") {
        let start = from + found;
        let number = start + "<row r=\"".len();
        let len = xml[number..].find('"').unwrap_or(0);
        if xml[number..number + len]
            .parse::<u32>()
            .is_ok_and(|r| r > row)
        {
            return splice(start, start, &new_row);
        }
        from = number;
    }
    splice(end, end, &new_row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    fn table(range: &str, row: Option<(&str, bool)>, col: Option<(&str, bool)>) -> DataTable {
        let (a, b) = range.split_once(':').unwrap();
        let input = |i: Option<(&str, bool)>| {
            i.map(|(cell, deleted)| DataTableInput {
                cell: at(cell),
                deleted,
            })
        };
        DataTable {
            range: CellRange::new(at(a), at(b)),
            row_input: input(row),
            col_input: input(col),
        }
    }

    fn read(f: &str) -> Option<DataTable> {
        let mut attributes = Vec::new();
        let mut rest = f;
        while let Some(eq) = rest.find("=\"") {
            let key = rest[..eq].rsplit(' ').next().unwrap();
            let value = &rest[eq + 2..];
            let end = value.find('"').unwrap();
            attributes.push((key, &value[..end]));
            rest = &value[end + 1..];
        }
        from_attributes(attributes.into_iter())
    }

    #[test]
    fn each_kind_of_table_is_read_and_written_as_excel_writes_it() {
        let cases = [
            (
                r#"<f t="dataTable" ref="B5:B8" dt2D="0" dtr="0" r1="A1"/>"#,
                table("B5:B8", None, Some(("A1", false))),
            ),
            (
                r#"<f t="dataTable" ref="E5:H5" dt2D="0" dtr="1" r1="A1"/>"#,
                table("E5:H5", Some(("A1", false)), None),
            ),
            (
                r#"<f t="dataTable" ref="B12:E15" dt2D="1" dtr="1" r1="A1" r2="B1"/>"#,
                table("B12:E15", Some(("A1", false)), Some(("B1", false))),
            ),
            (
                r#"<f t="dataTable" ref="B11:E14" dt2D="1" dtr="1" del1="1" del2="1" r1="A1" r2="B1"/>"#,
                table("B11:E14", Some(("A1", true)), Some(("B1", true))),
            ),
            (
                r#"<f t="dataTable" ref="B4:B7" dt2D="0" dtr="0" del1="1" r1="A1"/>"#,
                table("B4:B7", None, Some(("A1", true))),
            ),
        ];
        for (f, table) in cases {
            assert_eq!(read(f), Some(table), "{f}");
            assert_eq!(formula(&table).as_deref(), Some(f));
        }
        // Excel's "calculate always" mark is not kept.
        assert_eq!(
            read(r#"<f t="dataTable" ref="B5:B8" dt2D="0" dtr="0" r1="A1" ca="1"/>"#),
            Some(cases[0].1)
        );
        assert_eq!(read(r#"<f t="dataTable" dt2D="0" dtr="0" r1="A1"/>"#), None);
        assert_eq!(formula(&table("B5:B8", None, None)), None);
    }

    #[test]
    fn the_formula_goes_on_the_first_cell_of_the_results() {
        let f = r#"<f t="dataTable" ref="B2:B3" dt2D="0" dtr="0" r1="A1"/>"#;
        let tables = [table("B2:B3", None, Some(("A1", false)))];
        let sheet = |rows: &str| format!("<worksheet><sheetData>{rows}</sheetData></worksheet>");
        // A cell with a value, and one with only a style.
        assert_eq!(
            write(
                &sheet(r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2" s="3"><v>2</v></c></row>"#),
                &tables
            ),
            sheet(&format!(
                r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2" s="3">{f}<v>2</v></c></row>"#
            ))
        );
        assert_eq!(
            write(&sheet(r#"<row r="2"><c r="B2" s="3"/></row>"#), &tables),
            sheet(&format!(r#"<row r="2"><c r="B2" s="3">{f}</c></row>"#))
        );
        // No cell: one is made in its place in the row.
        assert_eq!(
            write(
                &sheet(r#"<row r="2"><c r="A2"><v>1</v></c><c r="C2"><v>3</v></c></row>"#),
                &tables
            ),
            sheet(&format!(
                r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2">{f}</c><c r="C2"><v>3</v></c></row>"#
            ))
        );
        assert_eq!(
            write(
                &sheet(r#"<row r="2"><c r="A2"><v>1</v></c></row>"#),
                &tables
            ),
            sheet(&format!(
                r#"<row r="2"><c r="A2"><v>1</v></c><c r="B2">{f}</c></row>"#
            ))
        );
        assert_eq!(
            write(&sheet(r#"<row r="2" ht="20"/>"#), &tables),
            sheet(&format!(r#"<row r="2" ht="20"><c r="B2">{f}</c></row>"#))
        );
        // No row: one is made in its place.
        assert_eq!(
            write(
                &sheet(r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="3"/>"#),
                &tables
            ),
            sheet(&format!(
                r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="2"><c r="B2">{f}</c></row><row r="3"/>"#
            ))
        );
        assert_eq!(
            write("<worksheet><sheetData/></worksheet>", &tables),
            sheet(&format!(r#"<row r="2"><c r="B2">{f}</c></row>"#))
        );
        // A formula already in the cell stays.
        let own = sheet(r#"<row r="2"><c r="B2"><f>A1</f><v>2</v></c></row>"#);
        assert_eq!(write(&own, &tables), own);
    }
}
