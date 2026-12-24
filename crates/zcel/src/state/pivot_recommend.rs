//! Recommended PivotTables: what is offered for a list, what each offer
//! would show, and the one chosen made on a sheet of its own.

use zcel_core::{
    CellRange, CellRef, CellValue, HAlign, NumberFormat, PivotField, PivotSource, PivotTable,
    RecommendedPivot, SheetId, StylePatch, pivot_cell_look,
};

use super::GridState;

/// A cell of a table as an offer draws it.
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewCell {
    pub text: String,
    pub right: bool,
    pub look: StylePatch,
}

/// The top of a table as an offer draws it, row by row.
pub type PivotPreview = Vec<Vec<PreviewCell>>;

/// Rows and columns of a preview at most.
const PREVIEW: (u32, u32) = (16, 6);

impl GridState {
    /// The data Recommended PivotTables proposes: that of the PivotTable
    /// in hand, else the data around the active cell or selected.
    pub fn recommend_source_text(&self) -> String {
        let source = self
            .pivot_in_hand()
            .and_then(|i| self.book.pivot_tables().get(i))
            .map(|p| (p.source.clone(), p.sheet));
        match source {
            Some((PivotSource { name: Some(n), .. }, _)) => n,
            Some((source, on)) => match self.book.pivot_source_cells(&source, on) {
                Some((sheet, range)) => self.written_range(sheet, range),
                None => String::new(),
            },
            None => self.pivot_source_text(),
        }
    }

    /// The list `source` names, with its fields; or why no table can be
    /// made of it.
    fn recommend_list(
        &self,
        source: &str,
    ) -> Result<(PivotSource, Vec<String>, SheetId, CellRange), String> {
        let source = self.source_named(source);
        let names = self.book.pivot_source_fields(&source, self.sheet)?;
        let cells = self.book.pivot_source_cells(&source, self.sheet);
        let (sheet, range) = cells.ok_or("Data source reference is not valid.")?;
        Ok((source, names, sheet, range))
    }

    /// The tables offered for the list `source` names, the best first,
    /// and the rows of the list.
    pub fn recommended_pivots(&self, source: &str) -> Result<(Vec<RecommendedPivot>, u32), String> {
        let (_, _, sheet, range) = self.recommend_list(source)?;
        Ok((self.book.recommended_pivots(sheet, range), range.rows()))
    }

    /// The top of the table `offer` would make of the list `source` names.
    pub fn preview_recommended(&mut self, source: &str, offer: &RecommendedPivot) -> PivotPreview {
        let Ok((source, names, sheet, range)) = self.recommend_list(source) else {
            return PivotPreview::new();
        };
        let mut pivot = PivotTable::new("Preview", self.sheet, CellRef::new(2, 0));
        pivot.source = source;
        pivot.fields = fields_named(names);
        pivot.style.name = Some(self.book.default_pivot_style().to_owned());
        self.book
            .arrange_as_recommended(&mut pivot, offer, sheet, range);
        let Ok(output) = self.book.preview_pivot(pivot.clone()) else {
            return PivotPreview::new();
        };
        let style = pivot.style.name.as_deref();
        let style = style.and_then(|n| self.book.table_style(n));
        let style = style.unwrap_or_default();
        pivot.range = output.range;
        pivot.header_rows = output.header_rows;
        pivot.label_cols = output.label_cols;
        pivot.lines = output.lines;
        pivot.columns = output.columns;
        let start = output.range.start;
        let end = CellRef::new(
            output.range.end.row.min(start.row + PREVIEW.0 - 1),
            output.range.end.col.min(start.col + PREVIEW.1 - 1),
        );
        let system = self.book.date_system();
        let general = NumberFormat::new("General");
        let cell = |at: CellRef| {
            let value = output.cells.iter().find(|(c, _)| *c == at).map(|(_, v)| v);
            let formats = output.value_formats.iter();
            let mut format = formats.filter(|(r, _)| r.contains(at)).map(|(_, f)| f);
            let format = format.next().unwrap_or(&general);
            let look = pivot_cell_look(&pivot, &style, at);
            PreviewCell {
                text: match value {
                    Some(CellValue::Number(n)) => format.format_in(*n, system),
                    Some(value) => value.to_string(),
                    None => String::new(),
                },
                right: matches!(value, Some(CellValue::Number(_)))
                    || look.h_align == Some(HAlign::Right),
                look,
            }
        };
        (start.row..=end.row)
            .map(|row| {
                let cols = start.col..=end.col;
                cols.map(|col| cell(CellRef::new(row, col))).collect()
            })
            .collect()
    }

    /// Makes the table `offer` is of the list `source` names, on a new
    /// sheet before the one shown. One undoable step.
    pub fn create_recommended_pivot(
        &mut self,
        source: &str,
        offer: &RecommendedPivot,
    ) -> Result<(), String> {
        let (_, _, sheet, range) = self.recommend_list(source)?;
        // The new table is laid out by the book before it is put there.
        let mut laid_out = PivotTable::new("", sheet, CellRef::new(0, 0));
        laid_out.fields = fields_named(self.recommend_list(source)?.1);
        self.book
            .arrange_as_recommended(&mut laid_out, offer, sheet, range);
        self.make_pivot_table(source, None, |pivot| {
            pivot.rows = laid_out.rows;
            pivot.cols = laid_out.cols;
            pivot.data = laid_out.data;
        })
    }
}

fn fields_named(names: Vec<String>) -> Vec<PivotField> {
    let field = |name| PivotField {
        name,
        ..PivotField::default()
    };
    names.into_iter().map(field).collect()
}

#[cfg(test)]
mod tests {
    use zcel_core::Book;

    use super::*;

    fn sales() -> GridState {
        let mut s = GridState::new(Book::new());
        for (r, row) in ["Region Total", "North 1", "South 2", "North 4"]
            .iter()
            .enumerate()
        {
            for (c, text) in row.split(' ').enumerate() {
                s.set_cell(CellRef::new(r as u32, c as u32), text).unwrap();
            }
        }
        s.select(CellRef::new(1, 0), false);
        s
    }

    fn texts(preview: &PivotPreview) -> Vec<Vec<&str>> {
        let row = |r: &'_ Vec<PreviewCell>| r.len();
        assert!(preview.iter().all(|r| row(r) == 2));
        preview
            .iter()
            .map(|r| r.iter().map(|c| c.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn an_offer_shows_what_it_makes_and_is_one_step() {
        let mut s = sales();
        let source = s.recommend_source_text();
        let (offers, rows) = s.recommended_pivots(&source).unwrap();
        assert_eq!(rows, 4);
        assert_eq!(offers[0].caption, "Sum of Total by Region");
        let preview = s.preview_recommended(&source, &offers[0]);
        assert_eq!(
            texts(&preview),
            [
                ["Row Labels", "Sum of Total"],
                ["North", "5"],
                ["South", "2"],
                ["Grand Total", "7"],
            ]
        );
        assert!(preview[1][1].right && !preview[1][0].right);
        let sheets = s.book.sheet_ids().len();
        s.create_recommended_pivot(&source, &offers[0]).unwrap();
        assert_eq!(s.active_pivot(), Some(0));
        for (r, row) in preview.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let shown = s
                    .book
                    .display(s.sheet, CellRef::new(2 + r as u32, c as u32));
                assert_eq!(shown.unwrap_or_default(), cell.text);
            }
        }
        // In the table made, its list is proposed again.
        assert_eq!(s.recommend_source_text(), source);
        s.undo();
        assert_eq!(s.book.sheet_ids().len(), sheets);
        assert!(s.book.pivot_tables().is_empty());
    }

    #[test]
    fn a_range_that_is_no_list_says_why() {
        let s = sales();
        assert!(s.recommended_pivots("nothing").is_err());
        assert!(s.recommended_pivots("Sheet1!$A$1:$B$1").is_err());
    }
}
