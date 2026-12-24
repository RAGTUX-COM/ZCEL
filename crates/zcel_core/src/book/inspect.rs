//! What a workbook holds that a reader may not see: what File > Info >
//! Inspect Document looks for. The kinds of thing, what each finds and
//! which can be taken out are those of Excel 365's Document Inspector
//! (seen 2026-12-24); the wording is zcel's. What only the file has is
//! counted by whoever read it, as [`PackageParts`]. The taking out is the
//! application's, since each is an undo step where it can be one.

use super::{Book, Drawing};
use crate::formula::Expr;
use crate::{Axis, SheetId, SheetVisibility};

/// Parts of a workbook's file that a book does not hold, which a save
/// carries over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PackageParts {
    pub custom_xml: usize,
    pub embedded: usize,
    /// VBA projects, form controls and ActiveX controls.
    pub macros: usize,
    pub data_models: usize,
    pub content_add_ins: usize,
    pub task_panes: usize,
    pub sheet_properties: usize,
    pub ink: usize,
}

/// A kind of thing inspected for, in Excel's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InspectItem {
    Comments,
    Properties,
    DataModel,
    ContentAddIns,
    TaskPanes,
    Pivots,
    Embedded,
    Macros,
    Links,
    RealTimeData,
    Scenarios,
    Filters,
    SheetProperties,
    HiddenNames,
    Ink,
    LongReferences,
    CustomXml,
    HeadersFooters,
    HiddenLines,
    HiddenSheets,
    Invisible,
}

/// The longest path of another file Excel does not remark on.
const LONG_PATH: usize = 218;

impl InspectItem {
    pub const ALL: [Self; 21] = [
        Self::Comments,
        Self::Properties,
        Self::DataModel,
        Self::ContentAddIns,
        Self::TaskPanes,
        Self::Pivots,
        Self::Embedded,
        Self::Macros,
        Self::Links,
        Self::RealTimeData,
        Self::Scenarios,
        Self::Filters,
        Self::SheetProperties,
        Self::HiddenNames,
        Self::Ink,
        Self::LongReferences,
        Self::CustomXml,
        Self::HeadersFooters,
        Self::HiddenLines,
        Self::HiddenSheets,
        Self::Invisible,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Comments => "Comments",
            Self::Properties => "Document Properties and Personal Information",
            Self::DataModel => "Data Model",
            Self::ContentAddIns => "Content Add-ins",
            Self::TaskPanes => "Task Pane Add-ins",
            Self::Pivots => "PivotTables, Slicers, and Timelines",
            Self::Embedded => "Embedded Documents",
            Self::Macros => "Macros, Forms, and ActiveX Controls",
            Self::Links => "Links to Other Files",
            Self::RealTimeData => "Real Time Data Functions",
            Self::Scenarios => "Defined Scenarios",
            Self::Filters => "Active Filters",
            Self::SheetProperties => "Custom Worksheet Properties",
            Self::HiddenNames => "Hidden Names",
            Self::Ink => "Ink",
            Self::LongReferences => "Long External References",
            Self::CustomXml => "Custom XML Data",
            Self::HeadersFooters => "Headers and Footers",
            Self::HiddenLines => "Hidden Rows and Columns",
            Self::HiddenSheets => "Hidden Worksheets",
            Self::Invisible => "Invisible Content",
        }
    }

    /// What is looked for, in a sentence.
    pub fn summary(self) -> &'static str {
        match self {
            Self::Comments => "Notes and threaded comments on cells.",
            Self::Properties => "Titles, tags and the like, and the names of people.",
            Self::DataModel => "Data the workbook holds that no sheet shows.",
            Self::ContentAddIns => "Add-ins placed on a sheet.",
            Self::TaskPanes => "Add-ins that open in a pane.",
            Self::Pivots => "These keep a copy of their data, all of which may not be shown.",
            Self::Embedded => "Files of other programs held in the workbook.",
            Self::Macros => "VBA projects and the controls placed on sheets.",
            Self::Links => "Formulas that read other workbooks, whose values are kept.",
            Self::RealTimeData => "RTD formulas, which read data from outside the workbook.",
            Self::Scenarios => "Scenarios of the Scenario Manager.",
            Self::Filters => "Filters that hide rows.",
            Self::SheetProperties => "Properties that add-ins gave the sheets.",
            Self::HiddenNames => "Defined names the Name Manager does not list.",
            Self::Ink => "Drawing done with a pen.",
            Self::LongReferences => "Links to files whose path is longer than 218 characters.",
            Self::CustomXml => "Data that programs stored with the workbook.",
            Self::HeadersFooters => "Text printed above and below the pages.",
            Self::HiddenLines => "Rows and columns that are hidden, by a filter too.",
            Self::HiddenSheets => "Sheets without a tab.",
            Self::Invisible => "Objects that are hidden. Those under other objects do not count.",
        }
    }

    /// Whether zcel can take it out, which is what Excel can.
    pub fn is_removable(self) -> bool {
        matches!(
            self,
            Self::Comments
                | Self::Properties
                | Self::CustomXml
                | Self::HeadersFooters
                | Self::HiddenLines
                | Self::HiddenSheets
                | Self::Invisible
        )
    }
}

/// `n` things, `1 hidden row` or `2 hidden rows`; `None` for none.
fn count(n: usize, one: &str) -> Option<String> {
    (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" }))
}

fn when(there: bool, what: &str) -> Option<String> {
    there.then(|| what.to_owned())
}

/// Whether `expr` calls RTD, or reads another workbook.
fn reads(expr: &Expr, found: &impl Fn(&Expr) -> bool) -> bool {
    found(expr)
        || match expr {
            Expr::Call(_, args) | Expr::Union(args) => args.iter().any(|e| reads(e, found)),
            Expr::Apply(callee, args) => {
                reads(callee, found) || args.iter().any(|e| reads(e, found))
            }
            Expr::Unary(_, e) => reads(e, found),
            Expr::Binary(_, l, r) | Expr::Intersect(l, r) | Expr::RangeOf(l, r) => {
                reads(l, found) || reads(r, found)
            }
            _ => false,
        }
}

impl Drawing {
    /// Whether the file hides the object (Selection Pane, or `Visible` in
    /// VBA). The shape a form control keeps for newer versions is hidden
    /// too, while the control shows; it does not count.
    pub fn is_hidden(&self) -> bool {
        let Some((xml, _)) = &self.source else {
            return false;
        };
        let own = xml
            .split('<')
            .find(|tag| {
                let name = tag.split([' ', '>', '/']).next().unwrap_or_default();
                name.rsplit(':').next() == Some("cNvPr")
            })
            .and_then(|tag| tag.split('>').next())
            .unwrap_or_default();
        (own.contains(" hidden=\"1\"") || own.contains(" hidden=\"true\""))
            && !xml.contains("compatExt")
    }
}

impl Book {
    /// The hidden rows, or columns, of `sheet` that are inspected for:
    /// every hidden row, and the hidden columns up to the last with
    /// something in it, as Excel counts them.
    pub fn inspected_lines(&self, sheet: SheetId, axis: Axis) -> Vec<u32> {
        let end = match axis {
            Axis::Rows => u32::MAX,
            Axis::Cols => match self.used_range(sheet) {
                Some(used) => used.end.col,
                None => return Vec::new(),
            },
        };
        self.hidden_lines(sheet, axis)
            .take_while(|line| *line <= end)
            .collect()
    }

    /// The sheets that are hidden, very hidden ones included.
    pub fn hidden_sheets(&self) -> Vec<SheetId> {
        self.sheet_ids()
            .into_iter()
            .filter(|s| self.sheet_visibility(*s) != SheetVisibility::Visible)
            .collect()
    }

    /// What there is of `item` in the book and in `parts` of its file, a
    /// line for each kind; empty when there is none.
    pub fn inspect(&self, item: InspectItem, parts: &PackageParts) -> Vec<String> {
        let sheets = self.sheet_ids();
        let total = |of: &dyn Fn(SheetId) -> usize| sheets.iter().map(|s| of(*s)).sum::<usize>();
        let properties = self.properties();
        let formula = |found: &dyn Fn(&Expr) -> bool| {
            total(&|s| {
                self.grid(s).map_or(0, |grid| {
                    grid.cells
                        .iter()
                        .filter_map(|(_, cell)| cell.formula())
                        .filter(|f| reads(&f.expr(), &found))
                        .count()
                })
            })
        };
        let found: Vec<Option<String>> = match item {
            InspectItem::Comments => {
                let of = |threaded: bool| {
                    total(&|s| {
                        self.notes(s)
                            .into_iter()
                            .flat_map(|n| n.values())
                            .filter(|n| n.threaded == threaded)
                            .count()
                    })
                };
                vec![
                    count(of(false), "note"),
                    count(of(true), "threaded comment"),
                ]
            }
            InspectItem::Properties => {
                let p = properties;
                let texts = [
                    &p.title,
                    &p.subject,
                    &p.tags,
                    &p.comments,
                    &p.category,
                    &p.status,
                    &p.manager,
                    &p.company,
                    &p.hyperlink_base,
                ];
                let signed = sheets.iter().any(|s| {
                    self.notes(*s)
                        .into_iter()
                        .flat_map(|n| n.values())
                        .any(|n| n.author.as_deref().is_some_and(|a| a != NO_ONE))
                });
                let scenarios = sheets.iter().any(|s| {
                    self.scenarios(*s).is_some_and(|all| {
                        all.list
                            .iter()
                            .any(|s| !s.user.is_empty() || !s.comment.is_empty())
                    })
                });
                vec![
                    when(texts.iter().any(|t| !t.is_empty()), "Document properties"),
                    when(
                        !p.author.is_empty() || !p.last_modified_by.is_empty(),
                        "The author, or who saved the workbook last",
                    ),
                    when(signed, "The names of people on notes and comments"),
                    when(scenarios, "The names and comments of scenarios"),
                ]
            }
            InspectItem::DataModel => vec![count(parts.data_models, "data model")],
            InspectItem::ContentAddIns => vec![count(parts.content_add_ins, "add-in")],
            InspectItem::TaskPanes => vec![count(parts.task_panes, "add-in")],
            InspectItem::Pivots => {
                let slicers = total(&|s| {
                    let of = |d: &&crate::Drawing| match (&d.kind, &d.source) {
                        (crate::DrawingKind::Slicer(_) | crate::DrawingKind::Timeline(_), _) => {
                            true
                        }
                        (_, Some((xml, _))) => {
                            xml.contains("/slicer\"") || xml.contains("/timeslicer\"")
                        }
                        _ => false,
                    };
                    self.drawings(s).filter(of).count()
                });
                vec![
                    count(self.pivot_tables().len(), "PivotTable"),
                    count(slicers, "slicer or timeline"),
                ]
            }
            InspectItem::Embedded => vec![count(parts.embedded, "embedded document")],
            InspectItem::Macros => {
                vec![when(parts.macros > 0, "Macros, forms or ActiveX controls")]
            }
            InspectItem::Links => vec![
                count(self.external_books().len(), "linked workbook"),
                count(
                    formula(&|e| matches!(e, Expr::External(_))),
                    "formula reading them",
                )
                .map(|s| s.replace("formula reading thems", "formulas reading them")),
            ],
            InspectItem::RealTimeData => vec![count(
                formula(&|e| matches!(e, Expr::Call(name, _) if &**name == "RTD")),
                "RTD formula",
            )],
            InspectItem::Scenarios => vec![count(
                total(&|s| self.scenarios(s).map_or(0, |all| all.list.len())),
                "scenario",
            )],
            InspectItem::Filters => {
                let sheet_filters = sheets.iter().filter_map(|s| self.auto_filter(*s));
                let table_filters = self.tables().iter().filter_map(|t| t.filter.as_ref());
                vec![count(
                    sheet_filters
                        .chain(table_filters)
                        .filter(|f| !f.columns.is_empty())
                        .count(),
                    "active filter",
                )]
            }
            InspectItem::SheetProperties => {
                vec![
                    count(parts.sheet_properties, "custom worksheet property")
                        .map(|s| s.replace("propertys", "properties")),
                ]
            }
            InspectItem::HiddenNames => vec![count(
                self.names().iter().filter(|n| n.hidden()).count(),
                "hidden name",
            )],
            InspectItem::Ink => vec![count(parts.ink, "ink drawing")],
            InspectItem::LongReferences => vec![count(
                self.external_books()
                    .iter()
                    .filter(|b| b.name.chars().count() > LONG_PATH)
                    .count(),
                "long reference",
            )],
            InspectItem::CustomXml => vec![
                (!properties.drop_custom_xml)
                    .then(|| count(parts.custom_xml, "part of custom XML data"))
                    .flatten()
                    .map(|s| s.replace("part of custom XML datas", "parts of custom XML data")),
            ],
            InspectItem::HeadersFooters => {
                let any = |of: &dyn Fn(&crate::print::HeaderFooter) -> bool| {
                    sheets
                        .iter()
                        .any(|s| of(&self.page_setup(*s).header_footer))
                };
                vec![
                    when(
                        any(&|h| {
                            !(h.odd_header.is_empty()
                                && h.even_header.is_empty()
                                && h.first_header.is_empty())
                        }),
                        "Headers",
                    ),
                    when(
                        any(&|h| {
                            !(h.odd_footer.is_empty()
                                && h.even_footer.is_empty()
                                && h.first_footer.is_empty())
                        }),
                        "Footers",
                    ),
                ]
            }
            InspectItem::HiddenLines => vec![
                count(
                    total(&|s| self.inspected_lines(s, Axis::Rows).len()),
                    "hidden row",
                ),
                count(
                    total(&|s| self.inspected_lines(s, Axis::Cols).len()),
                    "hidden column",
                ),
            ],
            InspectItem::HiddenSheets => vec![count(self.hidden_sheets().len(), "hidden sheet")],
            InspectItem::Invisible => vec![count(
                total(&|s| self.drawings(s).filter(|d| d.is_hidden()).count()),
                "invisible object",
            )],
        };
        found.into_iter().flatten().collect()
    }
}

/// Who a note is by once the names of people are taken out, as Excel
/// signs it.
pub const NO_ONE: &str = "Author";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CellRef, DocProperties, Note};

    fn at(s: &str) -> CellRef {
        s.parse().unwrap()
    }

    #[test]
    fn a_new_book_has_nothing_to_find() {
        let book = Book::new();
        for item in InspectItem::ALL {
            assert_eq!(
                book.inspect(item, &PackageParts::default()),
                Vec::<String>::new(),
                "{item:?}"
            );
        }
    }

    #[test]
    fn what_is_not_seen_is_found() {
        let mut book = Book::new();
        let s = book.first_sheet();
        let parts = PackageParts {
            custom_xml: 2,
            sheet_properties: 1,
            ..PackageParts::default()
        };
        book.set_input(s, at("C3"), "1").unwrap();
        book.set_note(s, at("A1"), Some(Note::new("n", Some("Ann"))));
        // An empty hidden row counts; a column past the data does not.
        book.set_lines_hidden(s, Axis::Rows, [1, 40], true);
        book.set_lines_hidden(s, Axis::Cols, [1, 8], true);
        let more = book.add_sheet(None, None).unwrap();
        book.set_sheet_visibility(more, SheetVisibility::VeryHidden)
            .unwrap();
        let mut page = book.page_setup(more).clone();
        page.header_footer.first_footer = "&P".into();
        book.set_page_setup(more, page);
        book.set_properties(DocProperties {
            title: "T".into(),
            ..DocProperties::default()
        });
        let found = |book: &Book, item| book.inspect(item, &parts);
        assert_eq!(found(&book, InspectItem::Comments), ["1 note"]);
        assert_eq!(
            found(&book, InspectItem::Properties),
            [
                "Document properties",
                "The names of people on notes and comments"
            ]
        );
        assert_eq!(
            found(&book, InspectItem::HiddenLines),
            ["2 hidden rows", "1 hidden column"]
        );
        assert_eq!(found(&book, InspectItem::HiddenSheets), ["1 hidden sheet"]);
        assert_eq!(found(&book, InspectItem::HeadersFooters), ["Footers"]);
        assert_eq!(
            found(&book, InspectItem::CustomXml),
            ["2 parts of custom XML data"]
        );
        assert_eq!(
            found(&book, InspectItem::SheetProperties),
            ["1 custom worksheet property"]
        );
        book.set_properties(DocProperties {
            drop_custom_xml: true,
            ..DocProperties::default()
        });
        assert!(found(&book, InspectItem::CustomXml).is_empty());
    }
}
