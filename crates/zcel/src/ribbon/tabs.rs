//! Which tab of the ribbon is selected, and how the contextual tabs
//! come and go with the selection. The rules are Excel's, read from
//! Excel 365 for Windows (`docs/design-ribbon.md`, "Contextual tabs, as
//! built"):
//!
//! - A contextual tab that appears with the selection is offered, not
//!   selected: the selected tab stays.
//! - Something just made (a table, a chart, a PivotTable, a picture, a
//!   sparkline) selects the first tab of its context.
//! - When the selected tab's context goes, the tab that was selected
//!   before a contextual one was chosen is selected again.
//! - When that context comes back and no tab was chosen meanwhile, the
//!   contextual tab is selected again.

use super::content;
use super::model::Context;

/// How many things of each kind the workbook holds, by which something
/// just made is told from something selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Objects {
    pub tables: usize,
    pub pivots: usize,
    pub charts: usize,
    pub pictures: usize,
    pub sparklines: usize,
}

impl Objects {
    fn of(&self, context: Context) -> usize {
        match context {
            Context::Table => self.tables,
            Context::PivotTable => self.pivots,
            Context::Chart => self.charts,
            Context::Picture => self.pictures,
            Context::Sparkline => self.sparklines,
        }
    }
}

const CONTEXTS: [Context; 5] = [
    Context::Table,
    Context::PivotTable,
    Context::Chart,
    Context::Picture,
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

/// The selected tab and what is remembered of the ones before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tabs {
    selected: &'static str,
    /// The main tab to go back to when the selected contextual tab goes.
    before: &'static str,
    /// The contextual tab that was selected when its context went.
    left: Option<&'static str>,
    /// What the workbook held at the last frame.
    objects: Option<Objects>,
}

impl Tabs {
    pub fn new(selected: &'static str) -> Self {
        Self {
            selected,
            before: "home",
            left: None,
            objects: None,
        }
    }

    /// The id of the selected tab.
    pub fn selected(&self) -> &'static str {
        self.selected
    }

    /// The user chose the tab `id`.
    pub fn select(&mut self, id: &'static str) {
        if context_of(id).is_none() {
            self.before = id;
        } else if context_of(self.selected).is_none() {
            self.before = self.selected;
        }
        self.left = None;
        self.selected = id;
    }

    /// Something of `context` was just made, or opened with a double
    /// click: the first tab of the context is selected.
    pub fn activate(&mut self, context: Context) {
        if let Some(id) = first_tab(context) {
            self.select(id);
        }
    }

    /// A frame begins: the selection brings `contexts`, and the workbook
    /// holds `objects`.
    pub fn sync(&mut self, contexts: &[Context], objects: Objects) {
        // More of a kind than a frame ago, and its context here: it was
        // just made.
        if let Some(had) = self.objects.replace(objects) {
            let made = CONTEXTS
                .into_iter()
                .find(|c| objects.of(*c) > had.of(*c) && contexts.contains(c));
            if let Some(context) = made {
                self.activate(context);
                return;
            }
        }
        match context_of(self.selected) {
            Some(context) if !contexts.contains(&context) => {
                self.left = Some(self.selected);
                self.selected = self.before;
            }
            Some(_) => {}
            None => {
                if let Some(left) = self.left
                    && context_of(left).is_some_and(|c| contexts.contains(&c))
                {
                    self.selected = left;
                    self.left = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Objects = Objects {
        tables: 0,
        pivots: 0,
        charts: 0,
        pictures: 0,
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
    fn when_the_context_goes_the_tab_selected_before_comes_back() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], ONE_TABLE);
        tabs.select("data");
        tabs.sync(&[Context::Table], ONE_TABLE);
        tabs.select("table_design");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "data");
        // From one contextual tab to another of the same selection, the
        // tab to go back to is still the main one.
        tabs.sync(&[Context::PivotTable], ONE_TABLE);
        tabs.select("pivot_analyze");
        tabs.select("pivot_design");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "data");
    }

    #[test]
    fn the_contextual_tab_is_selected_again_when_its_context_comes_back() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[Context::Table], ONE_TABLE);
        tabs.select("table_design");
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "home");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        // Not once another tab was chosen in between.
        tabs.sync(&[], ONE_TABLE);
        tabs.select("insert");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "insert");
    }

    #[test]
    fn another_context_takes_the_selected_contextual_tab_back_to_the_main_one() {
        let mut tabs = Tabs::new("home");
        let both = Objects {
            charts: 1,
            ..ONE_TABLE
        };
        tabs.sync(&[Context::Table], both);
        tabs.select("table_design");
        tabs.sync(&[Context::Chart], both);
        assert_eq!(tabs.selected(), "home");
    }

    #[test]
    fn something_just_made_selects_the_first_tab_of_its_context() {
        let mut tabs = Tabs::new("home");
        tabs.sync(&[], NONE);
        tabs.select("insert");
        tabs.sync(&[Context::Table], ONE_TABLE);
        assert_eq!(tabs.selected(), "table_design");
        // Gone from the table, Insert is back.
        tabs.sync(&[], ONE_TABLE);
        assert_eq!(tabs.selected(), "insert");
        let pivot = Objects {
            pivots: 1,
            ..ONE_TABLE
        };
        tabs.sync(&[Context::PivotTable], pivot);
        assert_eq!(tabs.selected(), "pivot_analyze");
        let chart = Objects { charts: 1, ..pivot };
        tabs.sync(&[Context::Chart], chart);
        assert_eq!(tabs.selected(), "chart_design");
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
    fn a_double_click_selects_the_first_tab_of_the_context() {
        let mut tabs = Tabs::new("view");
        tabs.sync(&[Context::Picture], NONE);
        tabs.activate(Context::Picture);
        assert_eq!(tabs.selected(), "picture_format");
        tabs.sync(&[], NONE);
        assert_eq!(tabs.selected(), "view");
    }
}
