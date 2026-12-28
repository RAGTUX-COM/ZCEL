//! Pivot tables reading one cache. Excel makes one whenever a second
//! table is made from the first's data, and the cache's fields are then
//! every such table's: a field one of them adds (a group made by hand, by
//! dates or in ranges, a calculated field or item) is added to all, and
//! one it takes away is taken from all, so that each table's definition
//! lists a field for each of the cache's. What Excel 365 did is kept in
//! `tools/oracle/windows/make-pivot-shared-cache.ps1`
//! (`pivot-shared-*.xlsx`): the other tables get a new group field on no
//! axis, its items listed, but fields grouping dates go on an axis before
//! the dates where those are on one (the dates staying); numbers grouped
//! in place are grouped in every table; a calculated field is not summed
//! in the others; and where a field taken away was on an axis, the field
//! it grouped takes its place.

use super::Book;
use super::pivot_groups::{FieldGroup, GroupBy};
use super::pivot_items::CalculatedItem;
use super::pivots::{PivotField, PivotTable};

/// What a field is in the cache, which every table reading it shares.
type CacheField<'a> = (
    &'a str,
    &'a [String],
    &'a Option<FieldGroup>,
    &'a Option<String>,
    bool,
    &'a [CalculatedItem],
);

/// The cache's side of `pivot`'s fields.
fn cache_fields(pivot: &PivotTable) -> Vec<CacheField<'_>> {
    pivot
        .fields
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                f.cache_items.as_slice(),
                &f.group,
                &f.formula,
                f.database,
                f.calculated_items.as_slice(),
            )
        })
        .collect()
}

/// `old`, a field of another table, given what `ours` now is in the
/// cache, its own items kept where they still are.
fn merged(old: &PivotField, ours: &PivotField) -> PivotField {
    let mut f = old.clone();
    let named = |c: &[CalculatedItem], i: &str| c.iter().any(|c| c.name == i);
    let gone = |i: &str| named(&old.calculated_items, i) && !named(&ours.calculated_items, i);
    f.items.retain(|i| !gone(i));
    f.hidden.retain(|i| !gone(i));
    f.item_names.retain(|(i, _)| !gone(i));
    if old.group != ours.group || old.cache_items != ours.cache_items {
        if ours.cache_items.is_empty() {
            // Its own values again, listed by the next refresh.
            f.items.clone_from(&ours.items);
            f.hidden.clear();
            f.item_names.retain(|(i, _)| ours.items.contains(i));
        } else {
            let known = |i: &str| {
                ours.cache_items.iter().any(|c| c == i) || named(&ours.calculated_items, i)
            };
            f.items.retain(|i| known(i));
            f.hidden.retain(|i| known(i));
            f.item_names.retain(|(i, _)| known(i));
            for item in ours.items.iter().chain(&ours.cache_items) {
                if !f.items.contains(item) {
                    f.items.push(item.clone());
                }
            }
        }
    }
    for c in &ours.calculated_items {
        if named(&old.calculated_items, &c.name) {
            continue;
        }
        if f.items.is_empty() {
            f.items.clone_from(&ours.items);
        } else if !f.items.contains(&c.name) {
            f.items.push(c.name.clone());
        }
    }
    f.cache_items.clone_from(&ours.cache_items);
    f.group.clone_from(&ours.group);
    f.formula.clone_from(&ours.formula);
    f.database = ours.database;
    f.calculated_items.clone_from(&ours.calculated_items);
    f
}

/// `other`, a table reading the same cache as `ours`, given the cache's
/// fields as `ours` has them.
fn with_fields_of(other: &PivotTable, ours: &PivotTable) -> PivotTable {
    let mut out = other.clone();
    let places = ours.field_places(other);
    let now = |f: usize| places.get(f).copied().flatten();
    // A field taken away gives its place on an axis to the field it
    // grouped, where that is on neither.
    let base_now = |f: usize| {
        other.fields[f]
            .group
            .as_ref()
            .map(|g| g.base)
            .filter(|b| *b != f)
            .and_then(now)
    };
    let shown: Vec<usize> = other
        .rows
        .iter()
        .chain(&other.cols)
        .filter_map(|f| now(*f))
        .collect();
    let mut placed: Vec<usize> = Vec::new();
    for axis in [&mut out.rows, &mut out.cols] {
        let mut new = Vec::new();
        for f in axis.iter() {
            let at = now(*f).or_else(|| base_now(*f).filter(|b| !shown.contains(b)));
            if let Some(at) = at
                && !new.contains(&at)
                && !placed.contains(&at)
            {
                new.push(at);
                placed.push(at);
            }
        }
        *axis = new;
    }
    out.filters = other
        .filters
        .iter()
        .filter_map(|(f, item)| Some((now(*f)?, item.clone())))
        .collect();
    out.data = other
        .data
        .iter()
        .filter_map(|d| {
            let mut d = d.clone();
            d.field = now(d.field)?;
            d.base_field = now(d.base_field)
                .or_else(|| base_now(d.base_field))
                .unwrap_or(0);
            Some(d)
        })
        .collect();
    let mut fields = Vec::with_capacity(ours.fields.len());
    let mut added = Vec::new();
    for (at, f) in ours.fields.iter().enumerate() {
        match places.iter().position(|p| *p == Some(at)) {
            Some(was) => fields.push(merged(&other.fields[was], f)),
            None => {
                added.push(at);
                let items = if f.items.is_empty() {
                    f.cache_items.clone()
                } else {
                    f.items.clone()
                };
                fields.push(PivotField {
                    name: f.name.clone(),
                    items,
                    cache_items: f.cache_items.clone(),
                    group: f.group.clone(),
                    formula: f.formula.clone(),
                    calculated_items: f.calculated_items.clone(),
                    database: f.database,
                    ..PivotField::default()
                });
            }
        }
    }
    out.fields = fields;
    // Fields grouping dates go before the dates on an axis they are on,
    // the coarsest outermost.
    for axis in [&mut out.rows, &mut out.cols] {
        for at in (0..axis.len()).rev() {
            let made: Vec<usize> = added
                .iter()
                .rev()
                .copied()
                .filter(|f| {
                    matches!(
                        &ours.fields[*f].group,
                        Some(FieldGroup { base, by: GroupBy::Dates { .. } }) if *base == axis[at]
                    )
                })
                .collect();
            axis.splice(at..at, made);
        }
    }
    out
}

impl Book {
    /// The other pivot tables reading pivot table `index`'s cache.
    pub fn pivots_sharing_cache(&self, index: usize) -> Vec<usize> {
        let Some(part) = self.pivots.get(index).and_then(|p| p.cache_part.as_ref()) else {
            return Vec::new();
        };
        (0..self.pivots.len())
            .filter(|i| *i != index && self.pivots[*i].cache_part.as_ref() == Some(part))
            .collect()
    }

    /// Gives every other table reading pivot table `index`'s cache the
    /// cache's fields as `index` has them now, where they changed since
    /// `before`: the fields added and taken away, grouped and ungrouped,
    /// as Excel changes them in every table of a cache. Each is marked to
    /// be worked out again.
    pub(super) fn share_pivot_cache(&mut self, index: usize, before: &PivotTable) {
        let others = self.pivots_sharing_cache(index);
        if others.is_empty() || cache_fields(before) == cache_fields(&self.pivots[index]) {
            return;
        }
        let ours = self.pivots[index].clone();
        for other in others {
            let was = self.pivots[other].clone();
            self.pivots[other] = with_fields_of(&was, &ours);
            self.settle_pivot(other, &was);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::pivot_formats::{PivotArea, PivotFormat, PivotFormatKind, PivotReference};
    use crate::book::pivot_groups::{DateUnit, Grouping};
    use crate::book::pivots::{Aggregate, DataField, PivotDim, PivotSource};
    use crate::{CellRange, CellRef, SheetId};

    // The data of Excel's `pivot-shared-*.xlsx`.
    const ROWS: [(&str, &str, f64, f64, &str); 13] = [
        ("North", "Oslo", 120., 10., "1/15/2024"),
        ("North", "Kiel", 80., 7., "2/20/2024"),
        ("South", "Lyon", 95., 9., "4/3/2024"),
        ("South", "Nice", 40., 3., "5/28/2024"),
        ("North", "Riga", 150., 12., "7/4/2024"),
        ("East", "Bern", 60., 5., "8/19/2024"),
        ("East", "Lyon", 70., 6., "10/1/2024"),
        ("South", "Nice", 110., 8., "12/24/2024"),
        ("North", "Oslo", 30., 2., "1/9/2025"),
        ("East", "Bern", 25., 2., "3/14/2025"),
        ("South", "Lyon", 105., 9., "6/30/2025"),
        ("North", "Kiel", 90., 8., "11/11/2025"),
        ("East", "Riga", 45., 4., "12/2/2025"),
    ];
    const CACHE: &str = "xl/pivotCache/pivotCacheDefinition1.xml";

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    /// The data on "Data", and on "Pivot" "Sales" at A3 down `sales` and
    /// "Other" at H3 down `other`, both summing Amount and reading one
    /// cache, as a file Excel made has them.
    fn book(sales: Vec<usize>, other: Vec<usize>) -> (Book, SheetId) {
        let mut book = Book::new();
        let data = book.first_sheet();
        book.rename_sheet(data, "Data").unwrap();
        let sheet = book.add_sheet(Some("Pivot"), None).unwrap();
        let heads = ["Region", "City", "Amount", "Units", "Date"];
        for (col, name) in heads.iter().enumerate() {
            book.set_input(data, CellRef::new(0, col as u32), name)
                .unwrap();
        }
        for (i, (region, city, amount, units, date)) in ROWS.iter().enumerate() {
            let row = i as u32 + 1;
            for (col, text) in [
                (*region).to_owned(),
                (*city).to_owned(),
                amount.to_string(),
                units.to_string(),
                (*date).to_owned(),
            ]
            .iter()
            .enumerate()
            {
                book.set_input(data, CellRef::new(row, col as u32), text)
                    .unwrap();
            }
        }
        let fields: Vec<PivotField> = heads
            .iter()
            .map(|name| PivotField {
                name: (*name).to_owned(),
                ..PivotField::default()
            })
            .collect();
        for (name, rows, place) in [("Sales", sales, "A3"), ("Other", other, "H3")] {
            let index = book.add_pivot_table(PivotTable {
                source: PivotSource {
                    book: None,
                    sheet: Some("Data".to_owned()),
                    range: Some(CellRange::new(at("A1"), at("E14"))),
                    name: None,
                },
                fields: fields.clone(),
                rows,
                data: vec![DataField {
                    field: 2,
                    name: "Sum of Amount".to_owned(),
                    function: Aggregate::Sum,
                    num_fmt: None,
                    ..Default::default()
                }],
                part: Some(format!("xl/pivotTables/{name}.xml")),
                cache_part: Some(CACHE.to_owned()),
                ..PivotTable::new(name, sheet, at(place))
            });
            book.refresh_pivot(index).unwrap();
        }
        (book, sheet)
    }

    fn names(pivot: &PivotTable) -> Vec<&str> {
        pivot.fields.iter().map(|f| f.name.as_str()).collect()
    }

    fn picks(field: usize, items: &[&str]) -> Vec<(usize, String)> {
        items.iter().map(|i| (field, (*i).to_owned())).collect()
    }

    #[test]
    fn a_group_made_by_hand_is_every_table_of_the_cache_s() {
        let (mut book, _) = book(vec![1], vec![0, 1]);
        // Excel's pivot-shared-hand.xlsx: City2 in Other too, on no axis,
        // its items listed.
        book.group_pivot_items(0, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(names(sales), names(other));
        assert_eq!(names(other)[5], "City2");
        assert_eq!((&other.rows, &other.cols), (&vec![0, 1], &vec![]));
        assert_eq!(other.fields[5].group, sales.fields[5].group);
        assert_eq!(other.fields[5].cache_items, sales.fields[5].cache_items);
        assert!(other.fields[5].items.contains(&"Group1".to_owned()));
        assert!(other.rearranged && other.refreshed);
        // Its own layout is its own: Other by Region and City2.
        book.arrange_pivot(1, |p| p.rows = vec![0, 5]);
        book.refresh_pivot(1).unwrap();
        // Excel's pivot-shared-city2-ungrouped.xlsx: Group1 ungrouped in
        // Sales takes City2 from both, City taking its place in Other.
        book.ungroup_pivot_items(0, &picks(5, &["Group1"])).unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(names(sales), ["Region", "City", "Amount", "Units", "Date"]);
        assert_eq!(names(other), names(sales));
        assert_eq!((&sales.rows, &other.rows), (&vec![1], &vec![0, 1]));
    }

    #[test]
    fn dates_grouped_in_one_table_go_before_the_dates_in_another() {
        let (mut book, _) = book(vec![4], vec![4]);
        // Excel's pivot-shared-dates.xlsx.
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(0, 4, &by).unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(names(other), names(sales));
        assert_eq!(names(other)[5..], ["Months (Date)", "Years (Date)"]);
        assert_eq!((&sales.rows, &other.rows), (&vec![6, 5], &vec![6, 5, 4]));
        book.refresh_pivot(1).unwrap();
        // Ungrouped from the other table: both lose them.
        book.ungroup_pivot_field(1, 5).unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(names(sales).len(), 5);
        assert_eq!((&sales.rows, &other.rows), (&vec![4], &vec![4]));
    }

    #[test]
    fn numbers_grouped_in_place_are_grouped_in_every_table() {
        let (mut book, _) = book(vec![1], vec![3]);
        // Excel's pivot-shared-numbers.xlsx: grouped in Other, Sales has
        // Units grouped too.
        let by = Grouping::Numbers {
            start: Some(0.),
            end: None,
            by: 5.,
        };
        book.group_pivot_field(1, 3, &by).unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(sales.fields[3].group, other.fields[3].group);
        assert_eq!(sales.fields[3].items, other.fields[3].cache_items);
        assert_eq!(names(sales), names(other));
        book.ungroup_pivot_field(0, 3).unwrap();
        let other = &book.pivot_tables()[1];
        assert_eq!(other.fields[3].group, None);
        assert!(other.fields[3].items.is_empty());
    }

    #[test]
    fn calculated_fields_and_items_are_the_caches() {
        let (mut book, _) = book(vec![1], vec![0, 1]);
        // Excel's pivot-shared-calc.xlsx: Other has the field, not summed.
        let twice = book.add_calculated_field(0, "Twice", "=Amount*2").unwrap();
        let [sales, other] = book.pivot_tables() else {
            panic!()
        };
        assert_eq!(names(other), names(sales));
        assert_eq!(other.fields[twice].formula.as_deref(), Some("Amount*2"));
        assert_eq!(other.data.len(), 1);
        book.change_calculated_field(0, twice, "=Amount*3").unwrap();
        assert_eq!(
            book.pivot_tables()[1].fields[twice].formula.as_deref(),
            Some("Amount*3")
        );
        book.remove_calculated_field(1, twice).unwrap();
        assert_eq!(book.pivot_tables()[0].fields.len(), 5);
        assert_eq!(book.pivot_tables()[0].data.len(), 1);
        // Excel's pivot-shared-calcitem.xlsx: Other lists the item.
        book.add_calculated_item(0, 1, "Both", "=Lyon+Nice")
            .unwrap();
        let other = &book.pivot_tables()[1];
        assert_eq!(other.fields[1].calculated_items.len(), 1);
        assert_eq!(
            other.fields[1].items.last().map(String::as_str),
            Some("Both")
        );
        let sheet = other.sheet;
        book.refresh_pivot(1).unwrap();
        let shown: Vec<String> = (3..30)
            .filter_map(|r| book.display(sheet, CellRef::new(r, 7)))
            .collect();
        assert!(shown.contains(&"Both".to_owned()), "{shown:?}");
        book.remove_calculated_item(0, 1, "Both").unwrap();
        let other = &book.pivot_tables()[1];
        assert!(other.fields[1].calculated_items.is_empty());
        assert!(!other.fields[1].items.contains(&"Both".to_owned()));
    }

    #[test]
    fn tables_of_other_caches_and_layouts_alone_are_left_be() {
        let (mut book, _) = book(vec![1], vec![0, 1]);
        let other = book.pivot_tables()[1].clone();
        // Moving fields is the table's own.
        book.arrange_pivot(0, |p| p.rows = vec![0]);
        assert_eq!(book.pivot_tables()[1], other);
        // A table of a cache of its own is not reached.
        book.arrange_pivot(1, |p| {
            p.cache_part = Some("xl/pivotCache/other.xml".to_owned())
        });
        let other = book.pivot_tables()[1].clone();
        book.group_pivot_items(0, &picks(1, &["Lyon", "Nice"]))
            .unwrap();
        assert_eq!(book.pivot_tables()[1], other);
        assert!(book.pivots_sharing_cache(0).is_empty());
    }

    #[test]
    fn formats_of_another_table_follow_its_fields() {
        let (mut book, _) = book(vec![4], vec![4]);
        let by = Grouping::Dates {
            units: vec![DateUnit::Months, DateUnit::Years],
            start: None,
            end: None,
            days: 1.,
        };
        book.group_pivot_field(0, 4, &by).unwrap();
        // Region on Other's rows, grouped, its group's label bold.
        book.arrange_pivot(1, |p| p.rows.insert(0, 0));
        book.refresh_pivot(1).unwrap();
        book.group_pivot_items(1, &picks(0, &["North", "South"]))
            .unwrap();
        book.refresh_pivot(1).unwrap();
        let region2 = 7;
        assert_eq!(book.pivot_tables()[1].fields[region2].name, "Region2");
        let format = PivotFormat {
            kind: PivotFormatKind::Chart {
                chart: 0,
                format: 0,
                series: true,
            },
            areas: vec![PivotArea {
                label_only: true,
                references: vec![PivotReference {
                    dim: PivotDim::Field(region2),
                    items: vec!["Group1".to_owned()],
                    subtotal: false,
                }],
                ..PivotArea::default()
            }],
            place: None,
        };
        book.arrange_pivot(1, |p| p.formats = vec![format]);
        // The dates ungrouped in Sales take two fields before Region2
        // away, in both tables: the format names it where it is now.
        book.ungroup_pivot_field(0, 5).unwrap();
        let other = &book.pivot_tables()[1];
        assert_eq!(other.fields[5].name, "Region2");
        assert_eq!(
            other.formats[0].areas[0].references[0].dim,
            PivotDim::Field(5)
        );
    }
}
