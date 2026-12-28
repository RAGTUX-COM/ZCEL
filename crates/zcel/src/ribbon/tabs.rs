//! Which tab of the ribbon is selected, and how the contextual tabs
//! come and go with the selection. The rules are Excel's, tried in
//! Excel 365 for Windows with the mouse and through COM
//! (`docs/design-ribbon.md`, "Contextual tabs, as built"):
//!
//! - A contextual tab that appears with the selection is offered, not
//!   selected: the selected tab stays.
//! - Something just made through the ribbon (a table, a chart, a
//!   PivotTable, a sparkline) selects the first tab of its context, and
//!   so does a double click on a chart or a picture. Something pasted,
//!   or brought back by Undo or Redo, does not: Excel stays on the tab
//!   it was on (tried with a chart pasted, a cut chart's Undo and a
//!   table pasted, from the ribbon's own buttons).
//! - When the selected tab's context goes, Home is selected, whichever
//!   tab was selected before the contextual one.
//! - Coming back to the selection only offers the tab again.
//! - The selected contextual tab stays while its context stays, though
//!   other contexts come or go.

use super::content;
use super::model::Context;

/// How many things of each kind the sheet in view holds, by which
/// something just made is told from something selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Objects {
    /// The sheet the counts are of: charts, pictures and sparklines are
    /// counted on it, so another sheet's are not something made.
    pub sheet: usize,
    pub tables: usize,
    pub pivots: usize,
    pub charts: usize,
    pub pivot_charts: usize,
    pub pictures: usize,
    pub shapes: usize,
    pub diagrams: usize,
    pub slicers: usize,
    pub timelines: usize,
    pub sparklines: usize,
}

impl Objects {
    fn of(&self, context: Context) -> usize {
        match context {
            Context::Table => self.tables,
            Context::PivotTable => self.pivots,
            Context::Chart => self.charts,
            Context::PivotChart => self.pivot_charts,
            Context::Picture => self.pictures,
            Context::Shape => self.shapes,
            Context::Diagram => self.diagrams,
            Context::Slicer => self.slicers,
            Context::Timeline => self.timelines,
            Context::Sparkline => self.sparklines,
            // Nothing of the sheet's: typing in a header brings the tab.
            Context::HeaderFooter | Context::Equation => 0,
        }
    }
}

const CONTEXTS: [Context; 10] = [
    Context::Table,
    Context::PivotTable,
    Context::PivotChart,
    Context::Chart,
    Context::Picture,
    Context::Shape,
    Context::Diagram,
    Context::Slicer,
    Context::Timeline,
    Context::Sparkline,
];

/// The context of the tab `id`, if it is a contextual one.
fn context_of(id: &str) -> Option<Context> {
    content::TABS
        .iter()
        .find(|t| t.id == id)
        .and_then(|t| t.context)
}

/// The first tab of `context`, as the strip orders them.
fn first_tab(context: Context) -> Option<&'static str> {
    content::TABS
        .iter()
        .find(|t| t.context == Some(context))
        .map(|t| t.id)
}

/// The tab Excel goes to when the selected contextual tab goes.
const FALLBACK: &str = "home";

/// The selected tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    selected: &'static str,
    /// What the workbook held at the last frame.
    objects: Option<Objects>,
    /// Something was pasted, undone or redone since the last frame:
    /// what it brought is not something made.
    quiet: bool,
}

impl Tabs {
    pub fn new(selected: &'static str) -> Self {
        Self {
            selected,
            objects: None,
            quiet: false,
        }
    }

    /// The id of the selected tab.
    pub fn selected(&self) -> &'static str {
        self.selected
    }

    /// The user chose the tab `id`.
    pub fn select(&mut self, id: &'static str) {
        self.selected = id;
    }

    /// Something of `context` was just made, or opened with a double
    /// click: the first tab of the context is selected.
    pub fn activate(&mut self, context: Context) {
        if let Some(id) = first_tab(context) {
            self.selected = id;
        }
    }

    /// A paste, Undo or Redo ran: what it brings back is offered, not
    /// selected.
    pub fn restoring(&mut self) {
        self.quiet = true;
    }

    /// A frame begins: the selection brings `contexts`, and the workbook
    /// holds `objects`.
    pub fn sync(&mut self, contexts: &[Context], objects: Objects) {
        // More of a kind than a frame ago on the same sheet, and its
        // context here: it was just made.
        let quiet = std::mem::take(&mut self.quiet);
        if let Some(had) = self.objects.replace(objects)
            && had.sheet == objects.sheet
            && !quiet
        {
            let made = CONTEXTS
                .into_iter()
                .find(|c| objects.of(*c) > had.of(*c) && contexts.contains(c));
            if let Some(context) = made {
                self.activate(context);
                return;
            }
        }
        if context_of(self.selected).is_some_and(|c| !contexts.contains(&c)) {
            self.selected = FALLBACK;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Objects = Objects {
        sheet: 0,
        tables: 0,
        pivots: 0,
        charts: 0,
        pivot_charts: 0,
        pictures: 0,
        shapes: 0,
        diagrams: 0,
        slicers: 0,
        timelines: 0,
        sparklines: 0,
    };
    const ONE_TABLE: Objects = Objects { tables: 1, ..NONE };

    #[test]
    fn a_contextual_tab_that_appears_is_offered_not_selected() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], ONE_TABLE);
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        tabs.select("data");
        tabs.sync(&[Context::Table, Context::Sparkline], ONE_TABLE);
        assert_eq!(tabs.selected(), "data");
    }

    #[test]
    fn when_the_context_goes_home_is_selected_whatever_came_before() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], ONE_TABLE);
        tabs.select("data");
        tabs.sync(&[Context::Table], ONE_TABLE);
        tabs.select("table_design");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        // Back in the table the tab is only offered.
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
    }

    #[test]
    fn a_main_tab_chosen_in_a_context_stays_through_leaving_and_coming_back() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[Context::Table], ONE_TABLE);
        tabs.select("table_design");
        tabs.select("insert");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "insert");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "insert");
    }

    #[test]
    fn the_contextual_tab_stays_while_its_context_stays() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[Context::Table], ONE_TABLE);
        tabs.select("table_design");
        // A sparkline's cell inside the table: both are offered.
        tabs.sync(&[Context::Table, Context::Sparkline], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        // The sparkline alone: Home.
        tabs.sync(&[Context::Sparkline], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        // From one PivotTable to another, PivotTable Design stays.
        tabs.sync(&[Context::PivotTable], ONE_TABLE);
        tabs.select("pivot_design");
        tabs.sync(&[Context::PivotTable], ONE_TABLE);
        assert_eq!(tabs.selected(), "pivot_design");
    }

    #[test]
    fn another_context_takes_the_selected_contextual_tab_to_home() {
        let mut tabs = Tabs::new("home");
        let both = Objects {
            charts: 1,
            ..ONE_TABLE
        };
        tabs.sync(&[Context::Table], both);
        tabs.select("table_design");
        tabs.sync(&[Context::Chart], both);
        assert_eq!(tabs.selected(), "home");
        tabs.sync(&[Context::Table], both);
        assert_eq!(tabs.selected(), "home");
    }

    #[test]
    fn something_just_made_selects_the_first_tab_of_its_context() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], NONE);
        tabs.select("insert");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        let pivot = Objects {
            pivots: 1,
            ..ONE_TABLE
        };
        tabs.sync(&[Context::PivotTable], pivot);
        assert_eq!(tabs.selected(), "pivot_analyze");
        let chart = Objects { charts: 1, ..pivot };
        tabs.sync(&[Context::Chart], chart);
        assert_eq!(tabs.selected(), "chart_design");
        let diagram = Objects {
            diagrams: 1,
            ..chart
        };
        tabs.sync(&[Context::Diagram], diagram);
        assert_eq!(tabs.selected(), "smartart_design");
    }

    #[test]
    fn a_workbook_opened_with_tables_in_it_selects_nothing_by_itself() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        // Nor does a table made while its context is not the selection's.
        tabs.sync(&[], Objects { tables: 2, ..NONE });
        assert_eq!(tabs.selected(), "home");
    }

    #[test]
    fn something_pasted_undone_or_redone_is_offered_not_selected() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], ONE_TABLE);
        let two = Objects {
            charts: 1,
            ..ONE_TABLE
        };
        tabs.restoring();
        tabs.sync(&[Context::Chart], two);
        assert_eq!(tabs.selected(), "home");
        // Only the frame after the paste: a chart made next is made.
        let three = Objects { charts: 2, ..two };
        tabs.sync(&[Context::Chart], three);
        assert_eq!(tabs.selected(), "chart_design");
    }

    #[test]
    fn another_sheet_with_more_of_a_kind_is_not_something_made() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], NONE);
        let other = Objects {
            sheet: 1,
            sparklines: 2,
            ..NONE
        };
        tabs.sync(&[Context::Sparkline], other);
        assert_eq!(tabs.selected(), "home");
    }

    #[test]
    fn a_double_click_selects_the_first_tab_of_the_context() {
        let mut tabs = Tabs::new("view");
        tabs.sync(&[Context::Picture], NONE);
        tabs.activate(Context::Picture);
        assert_eq!(tabs.selected(), "picture_format");
        tabs.sync(&[], NONE);
        assert_eq!(tabs.selected(), "home");
    }
}
